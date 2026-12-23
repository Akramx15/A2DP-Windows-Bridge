//! The stack's thread

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use bt_engine::avdtp::{Failure, SessionEvent, Step};
use bt_engine::hci::ControllerInfo;
use bt_engine::{Config, Engine, Event, Time};
use bt_hci::capture::HciCapture;
use bt_hci::consts::{HCI_ACL_DATA_PACKET, HCI_COMMAND_DATA_PACKET, HCI_EVENT_PACKET};
use bt_hci::{HciBackend, Upstream};
use bt_proto::BdAddr;
use bt_proto::hci::status;
use media_queue::media::{MediaPacket, RTP_HEADER_SIZE, StreamingFlag};
use media_queue::{LinkStats, media};

use crate::{Answer, Error, Inbox, KeyStore, Message, Reply, Request};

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

/// The stack's end of the media queue
pub struct Media {
    pub queue: rtrb::Consumer<MediaPacket>,
    pub streaming: StreamingFlag,
    /// A message about queued audio is on its way
    pub woken: Arc<AtomicBool>,
    pub stats: Arc<LinkStats>,
    /// Where the audio goes
    pub addr: Option<BdAddr>,
}

struct Waiter {
    addr: BdAddr,
    request: Request,
    reply: Reply,
    deadline: Time,
}

type Ready = Sender<Result<ControllerInfo, String>>;

pub struct Runner {
    engine: Engine,
    backend: Box<dyn HciBackend>,
    capture: HciCapture,
    keys: Box<dyn KeyStore>,
    media: Media,
    events: Sender<Event>,
    /// Until bring-up is over
    ready: Option<Ready>,
    waiters: Vec<Waiter>,
    connected: BTreeSet<[u8; 6]>,
    start: Instant,
    send_failures: u32,
    /// Stop was asked for: until when the connections may take to close
    stopping: Option<Time>,
    ended: Option<String>,
}

impl Runner {
    pub fn new(
        config: Config,
        backend: Box<dyn HciBackend>,
        capture: HciCapture,
        keys: Box<dyn KeyStore>,
        media: Media,
        events: Sender<Event>,
        ready: Ready,
    ) -> Runner {
        Runner {
            engine: Engine::new(config),
            backend,
            capture,
            keys,
            media,
            events,
            ready: Some(ready),
            waiters: Vec::new(),
            connected: BTreeSet::new(),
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
            Err(e) => self.ended = Some(e),
        }
        host.running.store(false, Ordering::Release);
        self.media.streaming.store(false, Ordering::Release);
        self.backend.close();
        let why = self.ended.take().unwrap_or_else(|| "stopped".into());
        tracing::info!(
            "Bluetooth stack: ended ({why}); {} media packets flushed, {} packets not understood",
            self.engine.flushed(),
            self.engine.malformed()
        );
        if let Some(ready) = self.ready.take() {
            let _ = ready.send(Err(why.clone()));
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
            if self.stopping.is_some_and(|t| self.connected.is_empty() || t <= now) {
                return;
            }
            let waiters = self.waiters.iter().map(|w| w.deadline);
            let next = waiters.chain(self.engine.next_timeout()).chain(self.stopping).min();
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
        }
    }

    fn on_message(&mut self, message: Message) {
        let now = self.now();
        match message {
            Message::Packet(packet_type, packet) => {
                self.capture.log_packet(packet_type, true, &packet);
                match packet_type {
                    HCI_EVENT_PACKET => self.engine.handle_event(now, &packet),
                    HCI_ACL_DATA_PACKET => self.engine.handle_acl(now, &packet),
                    _ => {}
                }
            }
            Message::Sent => {}
            Message::TransportFailed(why) => self.fail(why),
            Message::Media => {
                // Before looking into the queue: what comes after wakes again
                self.media.woken.store(false, Ordering::Release);
                media::drop_stale(&mut self.media.queue, &self.media.stats, Instant::now());
            }
            Message::Request(addr, request, reply) => {
                self.waiters.push(Waiter { addr, request: request.clone(), reply, deadline: now + limit(&request) });
                self.on_request(now, addr, request);
            }
            Message::Stop => {
                self.stopping = Some(now + STOP_TIMEOUT);
                for a in self.connected.clone() {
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
            Request::Disconnect => {
                self.flush_media(now, addr);
                self.engine.disconnect(now, addr);
                // Nothing to end but perhaps a connect, which is told by
                // its own event
                if !self.connected.contains(&addr.0) {
                    self.answer(addr, |r| *r == Request::Disconnect, || Ok(Answer::default()));
                }
            }
        }
    }

    /// The stream is about to stop: takes no more audio, and hands the
    /// engine all there is, which sends it before it stops the stream
    fn flush_media(&mut self, now: Time, addr: BdAddr) {
        if self.media.addr == Some(addr) && self.media.streaming.swap(false, Ordering::AcqRel) {
            while let Ok(p) = self.media.queue.pop() {
                self.engine.send_media(now, addr, p.timestamp, p.marker, p.rtp, p.payload());
            }
            self.media.stats.queue_depth.store(0, Ordering::Relaxed);
        }
    }

    fn fail(&mut self, why: String) {
        if self.ended.is_none() {
            tracing::warn!("Bluetooth stack: {why}");
            self.ended = Some(why);
        }
    }

    /// Everything that can be done now: events, audio, packets
    fn advance(&mut self) {
        loop {
            while let Some(e) = self.engine.next_event() {
                self.on_event(e);
            }
            self.feed_media();
            if self.ended.is_some() || !self.send_one() {
                return;
            }
        }
    }

    /// The next audio packet, once the controller has room for it. Until
    /// then it stays in the queue, whose depth shows how the link does.
    fn feed_media(&mut self) {
        let Some(addr) = self.media.addr else { return };
        if self.media.streaming.load(Ordering::Acquire)
            && self.engine.media_ready(addr)
            && let Ok(p) = self.media.queue.pop()
        {
            let now = self.now();
            self.media.stats.queue_depth.store(self.media.queue.slots() as u32, Ordering::Relaxed);
            if !self.engine.send_media(now, addr, p.timestamp, p.marker, p.rtp, p.payload()) {
                tracing::debug!("media packet of {} bytes not sent", p.len);
            }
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
            tracing::warn!("Bluetooth stack: the transport did not take a packet (type {packet_type})");
            if self.send_failures >= MAX_SEND_FAILURES {
                self.fail("the transport takes no packets any more".into());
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

    fn expire_waiters(&mut self, now: Time) {
        while let Some(i) = self.waiters.iter().position(|w| w.deadline <= now) {
            let w = self.waiters.remove(i);
            tracing::warn!("Bluetooth stack: no result in time");
            let _ = w.reply.send(Err(Error::Timeout));
            if w.request == Request::Connect {
                self.engine.disconnect(now, w.addr);
            }
        }
    }

    fn on_event(&mut self, event: Event) {
        let now = self.now();
        match &event {
            Event::Ready(info) => {
                tracing::info!(
                    "Bluetooth controller: HCI version {}, manufacturer {}, LMP subversion 0x{:04X}, ACL {} x {} bytes",
                    info.hci_version,
                    info.manufacturer,
                    info.lmp_subversion,
                    info.acl_packets,
                    info.acl_len
                );
                if let Some(ready) = self.ready.take() {
                    let _ = ready.send(Ok(info.clone()));
                }
            }
            Event::Failed(why) => self.fail((*why).into()),
            // Keys go no further
            Event::KeyNeeded { addr } => {
                let key = self.keys.link_key(*addr);
                tracing::info!("Link key asked for: {}", if key.is_some() { "known" } else { "none" });
                self.engine.link_key_reply(now, *addr, key);
                return;
            }
            Event::KeyCreated { addr, key, key_type } => {
                tracing::info!("New link key (type {key_type})");
                self.keys.store(*addr, *key, *key_type);
                return;
            }
            Event::Connected { addr, by_device, endpoints } => {
                let who = if *by_device { " by the device" } else { "" };
                tracing::info!("Connected{who}: {} audio sinks", endpoints.len());
                self.connected.insert(addr.0);
                let answer = || Ok(Answer { endpoints: endpoints.clone(), payload: 0 });
                self.answer(*addr, |r| *r == Request::Connect, answer);
            }
            Event::ConnectFailed { addr, failure } => {
                tracing::info!("Connecting failed: {failure:?}");
                self.answer(*addr, |r| *r == Request::Connect, || Err(Error::Connect(*failure)));
            }
            Event::Disconnected { addr, reason } => {
                tracing::info!("Disconnected: 0x{reason:02X} ({})", status::name(*reason));
                self.connected.remove(&addr.0);
                self.stream_stopped(*addr);
                if self.media.addr == Some(*addr) {
                    self.media.addr = None;
                }
                self.answer(*addr, |r| *r == Request::Disconnect, || Ok(Answer::default()));
                // A connect goes on: its own event ends it
                self.answer(*addr, |r| *r != Request::Connect, || Err(Error::Disconnected));
            }
            Event::Stream { addr, event } => self.on_stream(*addr, event),
        }
        let _ = self.events.send(event);
    }

    fn stream_stopped(&mut self, addr: BdAddr) {
        if self.media.addr == Some(addr) {
            self.media.streaming.store(false, Ordering::Release);
            self.media.stats.set_sink_delay(None);
        }
    }

    fn on_stream(&mut self, addr: BdAddr, event: &SessionEvent) {
        let done = || Ok(Answer::default());
        match event {
            SessionEvent::Discovered(_) => {}
            SessionEvent::Opened { config, mtu, by_device } => {
                let payload = usize::from(*mtu).saturating_sub(RTP_HEADER_SIZE);
                tracing::info!(
                    "Stream opened{}: codec type 0x{:02X}, {} endpoints, media payload up to {payload} bytes",
                    if *by_device { " by the device" } else { "" },
                    config.codec_type,
                    format_args!("{} -> {}", config.local_seid, config.remote_seid),
                );
                let answer = || Ok(Answer { endpoints: Vec::new(), payload });
                self.answer(addr, |r| matches!(r, Request::Configure(_)), answer);
            }
            SessionEvent::Started { .. } => {
                tracing::info!("Stream started");
                // What is left of an earlier stream is too old
                while self.media.queue.pop().is_ok() {}
                self.media.addr = Some(addr);
                self.media.streaming.store(true, Ordering::Release);
                self.answer(addr, |r| *r == Request::Start, done);
            }
            SessionEvent::Suspended { .. } => {
                tracing::info!("Stream suspended");
                self.stream_stopped(addr);
                self.answer(addr, |r| *r == Request::Suspend, done);
            }
            SessionEvent::Closed { .. } => {
                tracing::info!("Stream closed");
                self.stream_stopped(addr);
                self.answer(addr, |r| matches!(r, Request::Close | Request::Suspend), done);
                // The device ended what was being set up
                let ended = || Err(Error::Stream(Failure::BadState));
                self.answer(addr, |r| matches!(r, Request::Start | Request::Configure(_)), ended);
            }
            SessionEvent::Failed(step, failure) => {
                tracing::warn!("Stream: {step:?} failed: {failure:?}");
                let about = |r: &Request| {
                    matches!(
                        (r, step),
                        (Request::Configure(_), Step::Configure)
                            | (Request::Start, Step::Start)
                            | (Request::Suspend, Step::Suspend)
                    )
                };
                self.answer(addr, about, || Err(Error::Stream(*failure)));
                // Still playing: the audio goes on
                if *step == Step::Suspend && self.media.addr == Some(addr) && *failure != Failure::BadState {
                    self.media.streaming.store(true, Ordering::Release);
                }
            }
            SessionEvent::Delay(delay) => {
                self.media.stats.set_sink_delay(Some(*delay));
            }
        }
    }
}
