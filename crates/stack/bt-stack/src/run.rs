//! The stack's thread

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use bt_engine::avdtp::{Failure, SessionEvent, Step};
use bt_engine::hci::{ControllerInfo, Fault};
use bt_engine::{Engine, Event, Time};
use bt_hci::capture::HciCapture;
use bt_hci::consts::{HCI_ACL_DATA_PACKET, HCI_COMMAND_DATA_PACKET, HCI_EVENT_PACKET};
use bt_hci::{HciBackend, Upstream, UsbNeeds};
use bt_proto::BdAddr;
use media_queue::media::RTP_HEADER_SIZE;

use crate::media::Media;
use crate::{Answer, Error, Inbox, KeyStore, Message, Observer, Reply, Request, Setup, StartError, Tuning};

/// Beyond every limit of the engine's own for the same: only so that no
/// call can wait for ever
fn limit(request: &Request) -> Duration {
    Duration::from_secs(match request {
        // Page, crossed page, pairing and discovery
        Request::Connect => 120,
        Request::Configure(_) => 40,
        Request::Start => 15,
        Request::Suspend | Request::Close => 15,
        Request::Disconnect => 40,
    })
}

/// Closing the connections when the stack stops
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Without a timer to wait for
const IDLE_WAIT: Duration = Duration::from_secs(60);
/// Packets in a row the transport did not take: it is gone
const MAX_SEND_FAILURES: u32 = 3;

struct Waiter {
    addr: BdAddr,
    request: Request,
    reply: Reply,
    deadline: Time,
}

/// Why the thread ends
#[derive(Debug)]
enum End {
    /// [`crate::Stack::stop`]
    Asked,
    Open(String),
    Controller(Fault),
    Transport(String),
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            End::Asked => f.write_str("stopped"),
            End::Open(why) | End::Transport(why) => f.write_str(why),
            End::Controller(fault) => fault.fmt(f),
        }
    }
}

type Ready = Sender<Result<ControllerInfo, StartError>>;

pub struct Runner {
    engine: Engine,
    backend: Box<dyn HciBackend>,
    capture: HciCapture,
    keys: Box<dyn KeyStore>,
    media: Media,
    observer: Box<dyn Observer>,
    tuning: fn() -> Tuning,
    /// [`crate::Config::media_flush`], unless switched off
    media_flush: Option<Duration>,
    /// Until bring-up is over
    ready: Option<Ready>,
    waiters: Vec<Waiter>,
    probes: Vec<Sender<()>>,
    /// Devices with a link
    links: BTreeSet<[u8; 6]>,
    start: Instant,
    send_failures: u32,
    /// Stop was asked for: until when the links may take to close
    stopping: Option<Time>,
    ended: Option<End>,
}

impl Runner {
    pub fn new(setup: Setup, media: Media, ready: Ready) -> Runner {
        Runner {
            media_flush: setup.config.media_flush,
            engine: Engine::new(setup.config),
            backend: setup.transport.backend(UsbNeeds::default()),
            capture: setup.capture,
            keys: setup.keys,
            media,
            observer: setup.observer,
            tuning: setup.tuning,
            ready: Some(ready),
            waiters: Vec::new(),
            probes: Vec::new(),
            links: BTreeSet::new(),
            start: Instant::now(),
            send_failures: 0,
            stopping: None,
            ended: None,
        }
    }

    fn now(&self) -> Time {
        self.start.elapsed()
    }

    pub fn run(mut self, host: &Arc<Inbox>, inbox: &Receiver<Message>) {
        self.capture.reset_tracking();
        match self.backend.open(Upstream::new(host.clone())) {
            Ok(()) => {
                self.engine.start();
                self.serve(inbox);
            }
            Err(e) => self.ended = Some(End::Open(e)),
        }
        host.running.store(false, Ordering::Release);
        self.media.end();
        self.backend.close();
        let end = self.ended.take().unwrap_or(End::Asked);
        let why = end.to_string();
        tracing::debug!(
            "ended ({why}): {} media packets flushed, {} packets not understood",
            self.engine.flushed(),
            self.engine.malformed()
        );
        self.observer.ended(&why, matches!(end, End::Asked));
        if let Some(ready) = self.ready.take() {
            let _ = ready.send(Err(match end {
                End::Open(why) => StartError::Open(why),
                End::Controller(fault) => StartError::Controller(fault),
                End::Transport(_) | End::Asked => StartError::Failed(why.clone()),
            }));
        }
        for w in self.waiters.drain(..) {
            let _ = w.reply.send(Err(Error::Stopped(why.clone())));
        }
    }

    fn serve(&mut self, inbox: &Receiver<Message>) {
        loop {
            self.advance();
            if self.ended.is_some() {
                return;
            }
            let now = self.now();
            let closed = self.links.is_empty() && !self.connecting(|_| true);
            if self.stopping.is_some_and(|t| closed || t <= now) {
                return;
            }
            let waiters = self.waiters.iter().map(|w| w.deadline);
            let others = [self.engine.next_timeout(), self.stopping, self.media.next_tick()];
            let next = waiters.chain(others.into_iter().flatten()).min();
            let wait = next.map_or(IDLE_WAIT, |t| t.saturating_sub(now));
            match inbox.recv_timeout(wait) {
                Ok(m) => self.on_message(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = self.now();
            if self.engine.next_timeout().is_some_and(|t| t <= now) {
                self.engine.handle_timeout(now);
            }
            self.expire_waiters(now);
            self.watch_stream(now);
        }
    }

    fn on_message(&mut self, message: Message) {
        let now = self.now();
        match message {
            Message::Packet(packet_type, packet) => {
                self.capture.log_packet(packet_type, true, &packet);
                match packet_type {
                    HCI_EVENT_PACKET => {
                        self.update_flush();
                        self.engine.handle_event(now, &packet);
                        self.media.on_flushed(self.engine.flushed());
                        self.look_at_controller();
                    }
                    HCI_ACL_DATA_PACKET => self.engine.handle_acl(now, &packet),
                    _ => {}
                }
            }
            Message::Sent => {}
            Message::TransportFailed(why) => self.fail(End::Transport(why)),
            Message::Media => self.media.on_queued(),
            Message::Request(addr, request, reply) => {
                self.waiters.push(Waiter { addr, request: request.clone(), reply, deadline: now + limit(&request) });
                self.on_request(now, addr, request);
            }
            Message::Cancel => self.cancel(now),
            Message::Probe(reply) => {
                self.probes.push(reply);
                self.engine.probe();
            }
            Message::AfhChannels(map) => self.engine.set_afh_channels(map),
            Message::Central(addr) => self.engine.request_central(now, addr),
            Message::Stop { lost: true } => self.ended = Some(End::Asked),
            Message::Stop { lost: false } => {
                self.stopping = Some(now + STOP_TIMEOUT);
                let connecting = self.waiters.iter().filter(|w| w.request == Request::Connect).map(|w| w.addr.0);
                for a in self.links.iter().copied().chain(connecting).collect::<BTreeSet<_>>() {
                    self.flush_media(now, BdAddr(a));
                    self.engine.disconnect(now, BdAddr(a));
                }
            }
        }
    }

    fn on_request(&mut self, now: Time, addr: BdAddr, request: Request) {
        match request {
            Request::Connect => self.engine.connect(now, addr),
            Request::Configure(config) => {
                self.flush_media(now, addr);
                self.engine.configure(now, addr, config);
            }
            Request::Start => self.engine.start_stream(now, addr),
            Request::Suspend => {
                self.flush_media(now, addr);
                self.engine.suspend_stream(now, addr);
            }
            Request::Close => {
                self.flush_media(now, addr);
                self.engine.close_stream(now, addr);
            }
            // Answered once the link is down ([`Runner::settle_disconnects`])
            Request::Disconnect => {
                self.flush_media(now, addr);
                self.engine.disconnect(now, addr);
            }
        }
    }

    fn cancel(&mut self, now: Time) {
        let connects: Vec<BdAddr> =
            self.waiters.iter().filter(|w| w.request == Request::Connect).map(|w| w.addr).collect();
        // Told by their own event, once nothing is left of them
        for addr in connects {
            self.engine.disconnect(now, addr);
        }
        self.waiters.retain(|w| {
            let ends = matches!(w.request, Request::Configure(_) | Request::Start);
            if ends {
                let _ = w.reply.send(Err(Error::Cancelled));
            }
            !ends
        });
    }

    /// The stream is about to stop: takes no more audio, and hands the
    /// engine all there is, which sends it before it stops the stream
    fn flush_media(&mut self, now: Time, addr: BdAddr) {
        if self.media.pause(addr) {
            while let Some(p) = self.media.pop() {
                let taken = self.engine.send_media(now, addr, p.timestamp, p.marker, p.rtp, p.payload());
                self.media.on_sent(&p, taken);
            }
        }
    }

    /// The switch applies to the links that come up next
    fn update_flush(&mut self) {
        let off = (self.tuning)().media_flush_off;
        self.engine.set_media_flush(self.media_flush.filter(|_| !off));
    }

    fn fail(&mut self, why: End) {
        if self.ended.is_none() {
            self.ended = Some(why);
        }
    }

    /// Everything that can be done now: events, audio, packets
    fn advance(&mut self) {
        loop {
            while let Some(e) = self.engine.next_event() {
                self.on_event(&e);
            }
            self.settle_disconnects();
            self.feed_media();
            if self.ended.is_some() || !self.send_one() {
                self.look_at_controller();
                return;
            }
        }
    }

    /// The next audio packet, once the controller has room for it. Until
    /// then it stays in the queue, whose depth shows how the link does.
    fn feed_media(&mut self) {
        let Some(addr) = self.media.playing() else { return };
        let tuning = (self.tuning)();
        let max = u16::from(tuning.controller_media_max);
        let room = self.engine.media_ready(addr) && (max == 0 || self.engine.controller_packets(addr).0 < max);
        let Some(p) = self.media.next(room) else { return };
        if tuning.packet_dump {
            self.media.dump(&p);
        }
        let now = self.now();
        let taken = self.engine.send_media(now, addr, p.timestamp, p.marker, p.rtp, p.payload());
        self.media.on_sent(&p, taken);
    }

    fn look_at_controller(&mut self) {
        if let Some(addr) = self.media.playing() {
            let (waiting, completed) = self.engine.controller_packets(addr);
            self.media.on_controller(waiting, completed);
        }
    }

    /// A link that takes no packets any more is dropped. Nothing else could
    /// be sent over it either, not even the end of the stream.
    fn watch_stream(&mut self, now: Time) {
        let Some(addr) = self.media.playing() else { return };
        let (waiting, completed) = self.engine.controller_packets(addr);
        if let Some((took, waiting)) = self.media.on_tick(now, waiting, completed) {
            tracing::warn!(
                "stream: no packet completed for {} s with {waiting} waiting in the controller; dropping the link to connect again",
                took.as_secs()
            );
            self.engine.drop_link(now, addr);
        }
    }

    fn can_send(&mut self, packet_type: u8) -> bool {
        !self.backend.is_async() || self.backend.can_send(packet_type)
    }

    fn send_one(&mut self) -> bool {
        let now = self.now();
        if self.can_send(HCI_COMMAND_DATA_PACKET)
            && let Some(p) = self.engine.next_command(now)
        {
            self.send(HCI_COMMAND_DATA_PACKET, &p);
            return true;
        }
        if self.can_send(HCI_ACL_DATA_PACKET)
            && let Some(p) = self.engine.next_acl()
        {
            self.send(HCI_ACL_DATA_PACKET, &p);
            return true;
        }
        false
    }

    fn send(&mut self, packet_type: u8, packet: &[u8]) {
        self.capture.log_packet(packet_type, false, packet);
        if self.backend.send(packet_type, packet) {
            self.send_failures = 0;
        } else {
            self.send_failures += 1;
            tracing::warn!("the adapter did not take a packet (type {packet_type})");
            if self.send_failures >= MAX_SEND_FAILURES {
                self.fail(End::Transport("the adapter takes no packets any more".into()));
            }
        }
    }

    /// Answers the calls for `addr` this is the result of
    fn answer(&mut self, addr: BdAddr, what: impl Fn(&Request) -> bool, result: impl Fn() -> Result<Answer, Error>) {
        self.waiters.retain(|w| {
            let ends = w.addr == addr && what(&w.request);
            if ends {
                let _ = w.reply.send(result());
            }
            !ends
        });
    }

    /// Whether a connect to such a device waits for its result
    fn connecting(&self, addr: impl Fn(BdAddr) -> bool) -> bool {
        self.waiters.iter().any(|w| w.request == Request::Connect && addr(w.addr))
    }

    /// Answers each disconnect of which nothing is left to wait for
    fn settle_disconnects(&mut self) {
        let asked = self.waiters.iter().filter(|w| w.request == Request::Disconnect).map(|w| w.addr);
        for addr in asked.collect::<Vec<_>>() {
            if !self.links.contains(&addr.0) && !self.connecting(|a| a == addr) {
                self.answer(addr, |r| *r == Request::Disconnect, || Ok(Answer::default()));
            }
        }
    }

    fn expire_waiters(&mut self, now: Time) {
        while let Some(i) = self.waiters.iter().position(|w| w.deadline <= now) {
            let w = self.waiters.remove(i);
            tracing::warn!("no result in time");
            let _ = w.reply.send(Err(Error::Timeout));
            if w.request == Request::Connect {
                self.engine.disconnect(now, w.addr);
            }
        }
    }

    fn on_event(&mut self, event: &Event) {
        let now = self.now();
        // Keys go no further
        match event {
            Event::KeyNeeded { addr } => {
                let key = self.keys.link_key(*addr);
                tracing::debug!("link key asked for: {}", if key.is_some() { "known" } else { "none" });
                return self.engine.link_key_reply(now, *addr, key);
            }
            Event::KeyCreated { addr, key, key_type } => {
                tracing::debug!("new link key (type {key_type})");
                return self.keys.store(*addr, *key, *key_type);
            }
            _ => {}
        }
        // A stream one device starts while another one's plays is not fed
        let ignored = matches!(event, Event::Stream { addr, event: SessionEvent::Started { by_device: true } }
            if self.media.playing().is_some_and(|a| a != *addr));
        self.observer.event(event);
        match event {
            Event::Ready(info) => {
                self.media.set_acl_len(info.acl_len);
                if let Some(ready) = self.ready.take() {
                    let _ = ready.send(Ok(info.clone()));
                }
            }
            Event::Failed(fault) => self.fail(End::Controller(*fault)),
            Event::Probed => {
                for p in self.probes.drain(..) {
                    let _ = p.send(());
                }
            }
            Event::LinkUp { addr, .. } => {
                self.links.insert(addr.0);
            }
            Event::LinkDown { addr, .. } => {
                self.links.remove(&addr.0);
                self.media.closed(*addr);
            }
            Event::Connected { addr, endpoints, .. } => {
                let answer = || Ok(Answer { endpoints: endpoints.clone(), payload: 0 });
                self.answer(*addr, |r| *r == Request::Connect, answer);
            }
            Event::ConnectFailed { addr, failure } => {
                self.answer(*addr, |r| *r == Request::Connect, || Err(Error::Connect(*failure)));
            }
            // A connect goes on: its own event ends it
            Event::Disconnected { addr, .. } => {
                let ends = |r: &Request| !matches!(r, Request::Connect | Request::Disconnect);
                self.answer(*addr, ends, || Err(Error::Disconnected));
            }
            Event::Stream { addr, event } if !ignored => self.on_stream(*addr, event),
            _ => {}
        }
    }

    fn on_stream(&mut self, addr: BdAddr, event: &SessionEvent) {
        let done = || Ok(Answer::default());
        match event {
            SessionEvent::Discovered(_) => {}
            SessionEvent::Opened { mtu, .. } => {
                let payload = usize::from(*mtu).saturating_sub(RTP_HEADER_SIZE);
                let answer = || Ok(Answer { endpoints: Vec::new(), payload });
                self.answer(addr, |r| matches!(r, Request::Configure(_)), answer);
            }
            SessionEvent::Started { .. } => {
                let (now, completed) = (self.now(), self.engine.controller_packets(addr).1);
                let stale = self.media.start(addr, now, completed);
                if stale > 0 {
                    tracing::debug!("dropped {stale} media packet(s) queued before the stream started");
                }
                self.answer(addr, |r| *r == Request::Start, done);
            }
            SessionEvent::Suspended { .. } => {
                self.media.suspended(addr);
                self.answer(addr, |r| *r == Request::Suspend, done);
            }
            SessionEvent::Closed { .. } => {
                self.media.closed(addr);
                self.answer(addr, |r| matches!(r, Request::Close | Request::Suspend), done);
                // The device ended what was being set up
                let ended = || Err(Error::Stream(Failure::BadState));
                self.answer(addr, |r| matches!(r, Request::Start | Request::Configure(_)), ended);
            }
            SessionEvent::Failed(step, failure) => {
                let about = |r: &Request| {
                    matches!(
                        (r, step),
                        (Request::Configure(_), Step::Configure)
                            | (Request::Start, Step::Start)
                            | (Request::Suspend, Step::Suspend)
                    )
                };
                // Still playing: the audio goes on
                if *step == Step::Suspend && *failure != Failure::BadState {
                    self.media.resume(addr);
                }
                self.answer(addr, about, || Err(Error::Stream(*failure)));
            }
            SessionEvent::Delay(delay) => self.media.set_sink_delay(addr, *delay),
        }
    }
}
