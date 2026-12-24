//! The modules put together: every packet, command and timeout goes to the
//! module it is for, and what comes out of one goes to the next until all
//! are at rest.

use std::collections::VecDeque;
use std::time::Duration;

use bt_proto::BdAddr;
use bt_proto::hci::{AclHeader, Command, Event as HciEvent, Role, status};
use bt_proto::l2cap::psm;

use crate::Time;
use crate::a2dp::{A2dp, A2dpEvent, ConnectFailure, Core};
use crate::acl::{AclRx, AclTx};
use crate::avdtp::{LocalEndpoint, RemoteEndpoint, SessionEvent, StreamConfig};
use crate::hci::{self, ControllerInfo, Fault, Hci, Setup};
use crate::l2cap::{self, Client, L2cap};
use crate::link::{self, Links};
use crate::sdp::{self, SdpClient, SdpServer};

/// Over USB, events and data take different pipes, so data of a link can
/// arrive before the event that announces the link. So much is kept, for so
/// long: the event is a few milliseconds late at most.
const EARLY_PACKETS: usize = 32;
const EARLY_TIMEOUT: Duration = Duration::from_millis(200);
/// Likewise the last data of a link can arrive after the event of its end,
/// and must not be taken for that of the next link with the same handle.
/// Less than a new link takes to come up.
const STALE_TIME: Duration = Duration::from_millis(50);

#[derive(Debug, Clone)]
pub struct Config {
    pub local_name: String,
    pub class_of_device: u32,
    pub page_timeout: Duration,
    /// Devices may pair that were not asked to
    pub pair_incoming: bool,
    /// Audio the controller could not send in this time is dropped; None:
    /// never. Only with a controller that can keep signaling out of it.
    pub media_flush: Option<Duration>,
    /// What this side offers devices that set up the stream themselves
    pub endpoints: Vec<LocalEndpoint>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// The controller is set up
    Ready(ControllerInfo),
    /// It cannot be used, or not any more: nothing else follows
    Failed(Fault),
    /// The controller answered [`Engine::probe`]
    Probed,
    /// A link is up; [`Event::LinkDown`] ends it. What else is told of a
    /// device comes in between.
    LinkUp {
        addr: BdAddr,
        handle: u16,
        by_device: bool,
    },
    /// No link to the device (HCI status)
    PageFailed {
        addr: BdAddr,
        status: u8,
    },
    LinkDown {
        addr: BdAddr,
        handle: u16,
        /// HCI reason
        reason: u8,
        /// Packets the controller sent on it
        completed: u64,
    },
    /// Its encryption is on, with a key of so many bytes (None: the
    /// controller cannot tell)
    Encrypted {
        addr: BdAddr,
        key_size: Option<u8>,
    },
    /// This side's role on the link now
    RoleChanged {
        addr: BdAddr,
        role: Role,
    },
    /// The A2DP signaling channel is open
    Signaling {
        addr: BdAddr,
        handle: u16,
        cid: u16,
    },
    /// [`Engine::link_key_reply`] is awaited
    KeyNeeded {
        addr: BdAddr,
    },
    /// To be stored in place of the device's old one
    KeyCreated {
        addr: BdAddr,
        key: [u8; 16],
        key_type: u8,
    },
    Connected {
        addr: BdAddr,
        by_device: bool,
        endpoints: Vec<RemoteEndpoint>,
    },
    ConnectFailed {
        addr: BdAddr,
        failure: ConnectFailure,
    },
    /// The link and its stream are gone (HCI reason)
    Disconnected {
        addr: BdAddr,
        reason: u8,
    },
    Stream {
        addr: BdAddr,
        event: SessionEvent,
    },
}

/// The host stack. After each call: send what [`Engine::next_command`] and
/// [`Engine::next_acl`] give, read [`Engine::next_event`], and call
/// [`Engine::handle_timeout`] at [`Engine::next_timeout`].
#[derive(Debug)]
pub struct Engine {
    config: Config,
    hci: Hci,
    /// [`Engine::set_max_acl_payload`]
    max_acl_payload: Option<u16>,
    core: Core,
    rx: Vec<(u16, AclRx)>,
    early: VecDeque<(Time, Vec<u8>)>,
    /// Handles of links that just ended, and until when their data is stale
    ended: Vec<(u16, Time)>,
    unclaimed: u64,
    sdp_server: SdpServer,
    a2dp: A2dp,
    flushed: u64,
    malformed: u64,
    events: VecDeque<Event>,
}

impl Engine {
    pub fn new(config: Config) -> Engine {
        let mut l2cap = L2cap::default();
        l2cap.serve(psm::SDP, Client::SdpServer, sdp::CHANNEL);
        l2cap.serve(psm::AVDTP, Client::A2dp, crate::a2dp::CHANNEL);
        let mut sdp_server = SdpServer::default();
        sdp_server.records.push(sdp::a2dp_source_record(0x0001_0000));
        Engine {
            hci: Hci::new(Setup {
                local_name: config.local_name.clone(),
                class_of_device: config.class_of_device,
                page_timeout: config.page_timeout,
            }),
            max_acl_payload: None,
            core: Core {
                links: Links::new(config.page_timeout, config.pair_incoming),
                l2cap,
                tx: AclTx::default(),
                sdp: SdpClient::default(),
            },
            rx: Vec::new(),
            early: VecDeque::new(),
            ended: Vec::new(),
            unclaimed: 0,
            sdp_server,
            a2dp: A2dp::new(config.endpoints.clone()),
            flushed: 0,
            malformed: 0,
            events: VecDeque::new(),
            config,
        }
    }

    // ---- commands ----

    /// Commands this controller lists and answers wrongly (octet and bit of
    /// Read Local Supported Commands), told before [`Engine::start`]
    pub fn set_broken_commands(&mut self, broken: &'static [(usize, u8)]) {
        self.hci.set_broken_commands(broken);
    }

    /// The most data the transport carries in one ACL packet, told before
    /// [`Engine::start`]: packets stay below it, whatever the controller
    /// takes
    pub fn set_max_acl_payload(&mut self, max: Option<u16>) {
        self.max_acl_payload = max;
    }

    /// Sets the controller up; [`Event::Ready`] or [`Event::Failed`] follows
    pub fn start(&mut self) {
        self.hci.start();
    }

    pub fn connect(&mut self, now: Time, addr: BdAddr) {
        self.a2dp.connect(now, &mut self.core, addr);
        self.settle(now);
    }

    pub fn disconnect(&mut self, now: Time, addr: BdAddr) {
        self.a2dp.disconnect(now, &mut self.core, addr);
        self.settle(now);
    }

    pub fn configure(&mut self, now: Time, addr: BdAddr, config: StreamConfig) {
        self.a2dp.configure(now, &mut self.core, addr, config);
        self.settle(now);
    }

    pub fn start_stream(&mut self, now: Time, addr: BdAddr) {
        self.a2dp.start(now, &mut self.core, addr);
        self.settle(now);
    }

    pub fn suspend_stream(&mut self, now: Time, addr: BdAddr) {
        self.a2dp.suspend(now, &mut self.core, addr);
        self.settle(now);
    }

    pub fn close_stream(&mut self, now: Time, addr: BdAddr) {
        self.a2dp.close(now, &mut self.core, addr);
        self.settle(now);
    }

    pub fn link_key_reply(&mut self, now: Time, addr: BdAddr, key: Option<[u8; 16]>) {
        self.core.links.link_key_reply(addr, key);
        self.settle(now);
    }

    /// Asks the controller for a sign of life: [`Event::Probed`], or
    /// nothing
    pub fn probe(&mut self) {
        self.hci.send(Command::ReadBdAddr);
    }

    /// Tells the controller which of the 79 channels may be used (bit n:
    /// channel n); the others are avoided on every link this side leads
    pub fn set_afh_channels(&mut self, map: [u8; 10]) {
        self.hci.send(Command::SetAfhHostChannelClassification { map });
    }

    /// [`Config::media_flush`] of the links that come up from now on
    pub fn set_media_flush(&mut self, flush: Option<Duration>) {
        self.config.media_flush = flush;
    }

    /// Packets of the link to a device the controller holds, and those it
    /// has sent since the link came up
    pub fn controller_packets(&self, addr: BdAddr) -> (u16, u64) {
        self.core.links.handle(addr).map_or((0, 0), |h| (self.core.tx.in_controller(h), self.core.tx.completed(h)))
    }

    /// This side's role on the link to a device
    pub fn role(&self, addr: BdAddr) -> Option<Role> {
        self.core.links.role(self.core.links.handle(addr)?)
    }

    /// Asks to become the central of a link the device opened; the device
    /// may refuse
    pub fn request_central(&mut self, now: Time, addr: BdAddr) {
        if let Some(handle) = self.core.links.handle(addr) {
            self.core.links.request_central(handle);
            self.settle(now);
        }
    }

    /// Ends the link to a device at once, for one that takes no packets any
    /// more; [`Event::LinkDown`] follows
    pub fn drop_link(&mut self, now: Time, addr: BdAddr) {
        if let Some(handle) = self.core.links.handle(addr) {
            self.core.links.disconnect(now, handle, status::REMOTE_USER_TERMINATED);
            self.settle(now);
        }
    }

    /// Whether a media packet would go to the controller at once
    pub fn media_ready(&self, addr: BdAddr) -> bool {
        self.a2dp.media_ready(&self.core, addr)
    }

    /// Sends a media packet; false when nothing plays or it is too large.
    /// With `rtp` it gets an RTP header.
    pub fn send_media(
        &mut self,
        now: Time,
        addr: BdAddr,
        timestamp: u32,
        marker: bool,
        rtp: bool,
        payload: &[u8],
    ) -> bool {
        let sent = self.a2dp.send_media(&mut self.core, addr, timestamp, marker, rtp, payload);
        self.settle(now);
        sent
    }

    // ---- packets and time ----

    pub fn handle_event(&mut self, now: Time, packet: &[u8]) {
        let Ok(event) = HciEvent::parse(packet) else {
            self.malformed += 1;
            return;
        };
        match event {
            HciEvent::CommandComplete { credits, opcode, params } => {
                self.hci.on_command_complete(opcode, credits, &params);
            }
            HciEvent::CommandStatus { status, credits, opcode } => {
                self.hci.on_command_status(opcode, credits, status);
            }
            HciEvent::HardwareError { .. } => self.hci.on_hardware_error(),
            HciEvent::NumberOfCompletedPackets { completed } => {
                for (handle, packets) in completed {
                    self.core.tx.on_completed(handle, packets);
                }
            }
            HciEvent::FlushOccurred { .. } => self.flushed += 1,
            event => self.core.links.on_event(now, &event),
        }
        self.settle(now);
    }

    pub fn handle_acl(&mut self, now: Time, packet: &[u8]) {
        let Ok((header, data)) = AclHeader::parse(packet) else {
            self.malformed += 1;
            return;
        };
        let Some((_, rx)) = self.rx.iter_mut().find(|r| r.0 == header.handle) else {
            self.expire_early(now);
            let stale = self.ended.iter().any(|e| e.0 == header.handle);
            if !stale && self.early.len() < EARLY_PACKETS {
                self.early.push_back((now, packet.to_vec()));
            } else {
                self.unclaimed += 1;
            }
            return;
        };
        match rx.push(header.boundary, data) {
            Ok(Some(frame)) => self.core.l2cap.on_frame(now, header.handle, &frame),
            Ok(None) => {}
            Err(_) => self.malformed += 1,
        }
        self.settle(now);
    }

    /// The next command for the controller
    pub fn next_command(&mut self, now: Time) -> Option<Vec<u8>> {
        self.hci.next_command(now)
    }

    /// The next ACL packet for the controller, which has room for it
    pub fn next_acl(&mut self) -> Option<Vec<u8>> {
        self.core.tx.next_packet()
    }

    pub fn next_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    pub fn next_timeout(&self) -> Option<Time> {
        let c = &self.core;
        let all = [
            self.hci.next_timeout(),
            c.links.next_timeout(),
            c.l2cap.next_timeout(),
            c.sdp.next_timeout(),
            self.a2dp.next_timeout(),
            self.early.front().map(|e| e.0 + EARLY_TIMEOUT),
        ];
        all.into_iter().flatten().min()
    }

    pub fn handle_timeout(&mut self, now: Time) {
        self.expire_early(now);
        self.hci.on_timeout(now);
        self.core.links.on_timeout(now);
        self.core.l2cap.on_timeout(now);
        self.core.sdp.on_timeout(now, &mut self.core.l2cap);
        self.a2dp.on_timeout(now, &mut self.core);
        self.settle(now);
    }

    /// Media packets the controller dropped after the flush timeout
    pub fn flushed(&self) -> u64 {
        self.flushed
    }

    /// Data packets dropped because no link they belong to was announced in
    /// time, or it had ended
    pub fn unclaimed(&self) -> u64 {
        self.unclaimed
    }

    /// Whether a packet of this kind waits, which [`Engine::next_command`]
    /// or [`Engine::next_acl`] would give
    pub fn has_command(&self) -> bool {
        self.hci.has_command()
    }

    pub fn has_acl(&self) -> bool {
        self.core.tx.has_packet()
    }

    /// Packets nobody could read
    pub fn malformed(&self) -> u64 {
        self.malformed
    }

    // ---- from module to module ----

    fn settle(&mut self, now: Time) {
        loop {
            if let Some(o) = self.hci.next_output() {
                self.on_hci(now, o);
            } else if let Some(o) = self.core.links.next_output() {
                self.on_link(now, o);
            } else if let Some(o) = self.core.l2cap.next_output() {
                self.on_l2cap(now, o);
            } else if let Some(answer) = self.core.sdp.next_answer() {
                match answer.asker {
                    Client::A2dp => self.a2dp.on_sdp(now, &mut self.core, answer),
                    Client::SdpClient | Client::SdpServer => {}
                }
            } else if let Some(e) = self.a2dp.next_event() {
                self.events.push_back(match e {
                    A2dpEvent::Signaling { addr, handle, cid } => Event::Signaling { addr, handle, cid },
                    A2dpEvent::Connected { addr, by_device, endpoints } => {
                        Event::Connected { addr, by_device, endpoints }
                    }
                    A2dpEvent::ConnectFailed { addr, failure } => Event::ConnectFailed { addr, failure },
                    A2dpEvent::Disconnected { addr, reason } => Event::Disconnected { addr, reason },
                    A2dpEvent::Stream { addr, event } => Event::Stream { addr, event },
                });
            } else {
                self.a2dp.check_media(now, &mut self.core);
                if self.core.l2cap.is_idle() && self.core.links.is_idle() && self.a2dp.is_idle() {
                    return;
                }
            }
        }
    }

    fn on_hci(&mut self, now: Time, output: hci::Output) {
        match output {
            hci::Output::Ready => {
                let mut info = self.hci.info().clone();
                info.acl_len = info.acl_len.min(self.max_acl_payload.unwrap_or(u16::MAX));
                self.core.links.set_key_sizes(info.commands.read_encryption_key_size());
                self.core.tx.set_buffers(info.acl_len, info.acl_packets, info.non_flushable_packets());
                self.events.push_back(Event::Ready(info));
            }
            hci::Output::Failed(why) => self.events.push_back(Event::Failed(why)),
            hci::Output::Answered(Command::ReadBdAddr, _) => self.events.push_back(Event::Probed),
            hci::Output::Answered(command, params) => self.core.links.on_answered(now, &command, &params),
            hci::Output::Refused(command, status) => self.core.links.on_refused(now, &command, status),
        }
    }

    fn on_link(&mut self, now: Time, output: link::Output) {
        match output {
            link::Output::Command(c) => self.hci.send(c),
            link::Output::Up { handle, addr, incoming, reused } => {
                if !reused {
                    self.events.push_back(Event::LinkUp { addr, handle, by_device: incoming });
                    self.core.tx.link_up(handle);
                    self.core.l2cap.on_link_up(handle);
                    self.rx.push((handle, AclRx::default()));
                    self.ended.retain(|e| e.0 != handle);
                    if let Some(t) = self.config.media_flush.filter(|_| self.hci.info().non_flushable_packets()) {
                        // 11 bits, in slots
                        let slots = (t.as_micros() / 625).clamp(1, 0x07FF) as u16;
                        self.hci.send(Command::WriteAutomaticFlushTimeout { handle, slots });
                    }
                }
                self.a2dp.on_link_up(now, &mut self.core, handle, addr);
                if !reused {
                    self.replay_early(now, handle);
                }
            }
            link::Output::PageFailed { addr, status } => {
                self.events.push_back(Event::PageFailed { addr, status });
                self.a2dp.on_page_failed(now, &mut self.core, addr, status);
            }
            link::Output::Down { handle, addr, reason } => {
                let completed = self.core.tx.completed(handle);
                self.events.push_back(Event::LinkDown { addr, handle, reason, completed });
                self.rx.retain(|r| r.0 != handle);
                self.ended.retain(|e| e.0 != handle);
                self.ended.push((handle, now + STALE_TIME));
                self.core.tx.link_down(handle);
                self.a2dp.on_link_down(now, &mut self.core, handle, reason);
                self.core.l2cap.on_link_down(handle);
            }
            link::Output::Security { handle, result } => {
                self.core.l2cap.on_security(now, handle, result.is_ok());
                self.a2dp.on_security(now, &mut self.core, handle, result);
            }
            link::Output::Encrypted { handle, key_size } => {
                if let Some(addr) = self.core.links.addr(handle) {
                    self.events.push_back(Event::Encrypted { addr, key_size });
                }
            }
            link::Output::RoleChanged { addr, role } => self.events.push_back(Event::RoleChanged { addr, role }),
            link::Output::KeyNeeded { addr } => self.events.push_back(Event::KeyNeeded { addr }),
            link::Output::KeyCreated { addr, key, key_type } => {
                self.events.push_back(Event::KeyCreated { addr, key, key_type });
            }
        }
    }

    /// Drops the data whose link nothing announced in time
    fn expire_early(&mut self, now: Time) {
        self.ended.retain(|e| e.1 > now);
        while self.early.front().is_some_and(|e| e.0 + EARLY_TIMEOUT <= now) {
            self.early.pop_front();
            self.unclaimed += 1;
        }
    }

    fn replay_early(&mut self, now: Time, handle: u16) {
        self.expire_early(now);
        let early = std::mem::take(&mut self.early);
        for (at, packet) in early {
            let Ok((header, data)) = AclHeader::parse(&packet) else { continue };
            if header.handle != handle {
                self.early.push_back((at, packet));
            } else if let Some((_, rx)) = self.rx.iter_mut().find(|r| r.0 == handle)
                && let Ok(Some(frame)) = rx.push(header.boundary, data)
            {
                self.core.l2cap.on_frame(now, handle, &frame);
            }
        }
    }

    fn on_l2cap(&mut self, now: Time, output: l2cap::Output) {
        match output {
            l2cap::Output::Frame { handle, frame, class } => {
                self.core.tx.queue(handle, frame, class);
            }
            l2cap::Output::Secure { handle } => self.core.links.secure(now, handle),
            l2cap::Output::Event(client, event) => match client {
                Client::SdpClient => self.core.sdp.on_channel(now, &mut self.core.l2cap, event),
                Client::SdpServer => self.sdp_server.on_channel(now, &mut self.core.l2cap, event),
                Client::A2dp => self.a2dp.on_channel(now, &mut self.core, event),
            },
        }
    }
}

#[cfg(test)]
mod tests;
