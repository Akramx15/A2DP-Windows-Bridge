//! What the stack tells, on its own thread: written into the state, passed on
//! as `HostEvent`s, and logged. The diagnostics and the UI's flow view read
//! many of these lines by their first words (`diag.rs`, `flow.rs`): the
//! wording is bt-host's and must stay.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use bt_api::{CapsObserver, ConnectFailure, HostEvent, addr_str};
use bt_config::media_flush;
use bt_stack::{ConnectFailure as Failed, ControllerInfo, Event, Failure, RemoteEndpoint, SessionEvent, Step, status};
use media_queue::media::RTP_HEADER_SIZE;

use crate::keys::Keys;
use crate::state::{Addr, Link, Shared, remote_seps};

pub struct Watcher {
    shared: Arc<Shared>,
    keys: Keys,
    caps: Arc<dyn CapsObserver>,
}

impl Watcher {
    pub fn new(shared: Arc<Shared>, keys: Keys, caps: Arc<dyn CapsObserver>) -> Watcher {
        Watcher { shared, keys, caps }
    }

    fn on_ready(&self, info: &ControllerInfo) {
        if let Some(local) = info.addr {
            self.keys.open_for_adapter(local.0);
        }
        tracing::info!(
            "controller: company 0x{:04X} ({}), HCI version {}, LMP subversion 0x{:04X}",
            info.manufacturer,
            bt_chips::chips::company_name(info.manufacturer).unwrap_or("unknown"),
            info.hci_version,
            info.lmp_subversion
        );
        tracing::info!(
            "controller: LE Audio isochronous channels {}",
            if info.commands.isochronous_channels() { "supported" } else { "not supported" }
        );
        self.shared.update(|s| s.controller = info.clone());
    }

    /// A link takes the flush time as it comes up, on a controller that has
    /// it: the core's send queue goes by it
    fn note_media_flush(&self) {
        let has = self.shared.update(|s| s.controller.non_flushable_packets());
        media_flush::set_media_flush_applied(if has { media_flush::configured_media_flush_ms() } else { 0 });
    }

    fn on_link_up(&self, addr: Addr, by_device: bool) {
        tracing::info!("HCI ACL connection established to {}", addr_str(&addr));
        self.note_media_flush();
        let link = Link {
            addr,
            since: Instant::now(),
            from_device: by_device,
            by_device,
            // Whoever pages is the central, until the roles are switched
            central: !by_device,
            role_changes: 0,
            key_size: None,
            encrypted: false,
            a2dp_by_device: false,
            endpoints: None,
            wants_central: false,
        };
        let idle = self.shared.update(|s| {
            s.links.retain(|l| l.addr != addr);
            s.links.push(link);
            s.came_up = Some(addr);
            if s.is_target(addr) {
                s.encrypted = false;
            }
            !s.connected && !s.streaming
        });
        self.shared.publish_link();
        if by_device && idle {
            self.shared.send(HostEvent::DeviceConnected(addr));
        }
    }

    fn on_link_down(&self, addr: Addr, handle: u16, reason: u8, completed: u64) {
        tracing::info!(
            "HCI disconnection (handle 0x{handle:04x}, reason 0x{reason:02x}: {}), {completed} packet(s) completed by the controller",
            status::name(reason)
        );
        let lost = self.shared.update(|s| {
            s.links.retain(|l| l.addr != addr);
            if !s.is_target(addr) {
                return false;
            }
            let was_up = s.connected || s.streaming;
            s.end_stream();
            if was_up {
                s.lost_reason = reason;
            }
            let lost = was_up && !s.leaving;
            s.lost |= lost;
            lost
        });
        self.shared.publish_link();
        if lost {
            tracing::warn!("connection lost");
            self.shared.send(HostEvent::ConnectionLost);
        }
    }

    /// The device set A2DP up itself on the link our connect had failed on
    /// (issue #671): told as the device connecting, so that the core
    /// connects again and streams over it
    fn on_signaling(&self, addr: Addr, handle: u16, cid: u16) {
        tracing::info!("signaling connection established (cid 0x{cid:04x}, handle 0x{handle:04x})");
        let after_failure = self.shared.update(|s| {
            let by_device = !s.connecting;
            if let Some(l) = s.link(addr) {
                l.a2dp_by_device = by_device;
            }
            by_device && !s.connected && !s.streaming && s.last_failure.is_some_and(|f| f != ConnectFailure::Cancelled)
        });
        if after_failure {
            tracing::info!("the device opened A2DP itself after the connect failed");
            self.shared.send(HostEvent::DeviceConnected(addr));
        }
    }

    fn on_connected(&self, addr: Addr, endpoints: &[RemoteEndpoint]) {
        // Listed before, when the device connected itself
        let known = self.shared.update(|s| s.link(addr).is_some_and(|l| l.endpoints.as_deref() == Some(endpoints)));
        let seps = remote_seps(endpoints);
        let mut wants_central = false;
        if !known {
            for e in endpoints {
                let in_use = if e.in_use { ", IN USE (codec not queried)" } else { "" };
                tracing::info!("remote SEP {}: sink audio{in_use}", e.seid);
            }
            if seps.audio_sinks_in_use > 0 {
                tracing::info!(
                    "remote SEPs in use by another connection: {} of {} audio sink SEP(s); their codecs stay unavailable \
                     while the device streams to it (e.g. a phone on a dual connection)",
                    seps.audio_sinks_in_use,
                    seps.audio_sinks
                );
            }
            for sep in &seps.seps {
                let hint = self.caps.sep(sep);
                wants_central |= hint.wants_link_clock;
                if let Some(line) = hint.log {
                    tracing::info!("{line}");
                }
            }
            tracing::info!("capability discovery complete ({})", self.caps.summary(&seps));
        }
        self.shared.update(|s| {
            if let Some(l) = s.link(addr) {
                l.endpoints = Some(endpoints.to_vec());
                l.wants_central |= wants_central;
            }
            if s.is_target(addr) && s.connecting {
                s.connected = true;
                s.caps = seps;
            }
        });
    }

    fn on_stream(&self, addr: Addr, event: &SessionEvent) {
        let ours = |f: fn(&mut crate::state::State)| {
            self.shared.update(|s| {
                if s.is_target(addr) {
                    f(s);
                }
            });
        };
        match event {
            SessionEvent::Discovered(_) => {}
            SessionEvent::Opened { config, mtu, .. } => {
                let (local, remote) = (config.local_seid, config.remote_seid);
                let payload = usize::from(*mtu).saturating_sub(RTP_HEADER_SIZE);
                let limit = self.shared.payload_limit.load(Ordering::Acquire);
                tracing::info!("codec configured (local {local}, remote {remote})");
                tracing::info!(
                    "stream established (local {local}, remote {remote}, mtu {payload}, used {}, limit {limit})",
                    payload.min(limit.into())
                );
            }
            SessionEvent::Started { .. } => {
                tracing::info!("streaming started");
                ours(|s| s.streaming = s.connected);
            }
            SessionEvent::Suspended { .. } => {
                tracing::info!("stream suspended");
                ours(|s| s.streaming = false);
            }
            SessionEvent::Closed { .. } => {
                tracing::info!("stream released");
                ours(|s| s.streaming = false);
            }
            SessionEvent::Failed(step, failure) => {
                if *step == Step::Configure {
                    match failure {
                        Failure::Rejected(code) => tracing::warn!("stream establishment failed (0x{code:02x})"),
                        other => tracing::warn!("stream establishment failed ({other:?})"),
                    }
                } else {
                    tracing::debug!("{step:?} failed: {failure:?}");
                }
            }
            SessionEvent::Delay(delay) => {
                tracing::info!("device delay report: {:.1} ms", f64::from(*delay) / 10.0);
            }
        }
    }
}

fn log_failure(failure: Failed) {
    let status = match failure {
        Failed::NoAnswer => status::PAGE_TIMEOUT,
        Failed::Crossed => status::CONNECTION_ALREADY_EXISTS,
        Failed::Security(s) | Failed::Link(s) => s,
        Failed::Refused => {
            return tracing::warn!("signaling connection failed (the device refused it)");
        }
        Failed::NotASink => {
            return tracing::warn!("signaling connection failed (the device lists no audio sink)");
        }
        Failed::Stalled => {
            return tracing::warn!(
                "connection timed out: the device accepted it and then said nothing more, dropping the link to start over"
            );
        }
        Failed::Cancelled => return tracing::warn!("connection cancelled"),
    };
    tracing::warn!("signaling connection failed (0x{status:02x})");
}

impl bt_stack::Observer for Watcher {
    fn event(&mut self, event: &Event) {
        match event {
            Event::Ready(info) => self.on_ready(info),
            // Told by its end
            Event::Failed(fault) => tracing::debug!("controller fault: {fault:?}"),
            Event::Probed => tracing::debug!("controller probe: answered"),
            Event::LinkUp { addr, by_device, .. } => self.on_link_up(addr.0, *by_device),
            Event::PageFailed { addr, status: s } => {
                tracing::warn!("HCI connection to {} failed: 0x{s:02X} ({})", addr_str(&addr.0), status::name(*s));
            }
            Event::LinkDown { addr, handle, reason, completed } => {
                self.on_link_down(addr.0, *handle, *reason, *completed);
            }
            Event::Encrypted { addr, key_size } => {
                tracing::debug!("link encrypted, key of {key_size:?} bytes");
                self.shared.update(|s| {
                    if let Some(l) = s.link(addr.0) {
                        l.key_size = *key_size;
                        l.encrypted = true;
                    }
                    s.encrypted |= s.is_target(addr.0);
                });
                self.shared.publish_link();
            }
            Event::RoleChanged { addr, role } => {
                tracing::info!("role change: this PC is the {role:?} of the link");
                self.shared.update(|s| {
                    if let Some(l) = s.link(addr.0) {
                        l.central = *role == bt_stack::Role::Central;
                        l.role_changes += 1;
                    }
                });
                self.shared.publish_link();
            }
            Event::Signaling { addr, handle, cid } => self.on_signaling(addr.0, *handle, *cid),
            Event::Connected { addr, endpoints, .. } => self.on_connected(addr.0, endpoints),
            Event::ConnectFailed { failure, .. } => log_failure(*failure),
            Event::Stream { addr, event } => self.on_stream(addr.0, event),
            // Keys are not told, and the link's end was
            Event::KeyNeeded { .. } | Event::KeyCreated { .. } | Event::Disconnected { .. } => {}
        }
    }

    fn ended(&mut self, why: &str, asked: bool) {
        let failed = self.shared.update(|s| {
            s.links.clear();
            s.end_stream();
            s.stalled = !asked;
            s.ready && !asked
        });
        if failed {
            tracing::error!("Bluetooth stack stalled: {why}");
            self.shared.send(HostEvent::TransportFailed);
        }
    }
}
