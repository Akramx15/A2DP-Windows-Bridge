//! Bluetooth LE devices: the calls, and who waits for what comes of them.
//! Advertisers and values are told to the [`crate::Observer`]
//! ([`LeEvent::Report`], [`LeEvent::Value`]).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use bt_engine::le::att::{self, Answer, Operation};
use bt_engine::le::link::ConnectFailure;
use bt_engine::le::{ConnectionParams, Event, LeAddr, ScanTiming};
use bt_engine::smp::{self, Bond, Key};
use bt_engine::{Engine, Time};
use bt_proto::hci::status;

use crate::{Message, Stack};

/// Beyond the engine's own limits for the same: only so that no call can
/// wait for ever
const MARGIN: Duration = Duration::from_secs(10);
const ENCRYPT_TIMEOUT: Duration = Duration::from_secs(40);
/// Two steps of SMP's 30 s
const PAIR_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeError {
    /// HCI status
    Status(u8),
    /// The link went down (HCI reason)
    LinkDown(u8),
}

type Connected = Sender<Result<(u16, u16), ConnectFailure>>;

pub enum Request {
    Scan { active: bool, timing: ScanTiming },
    StopScan,
    Connect { peer: LeAddr, scan: ScanTiming, params: ConnectionParams, within: Duration, reply: Connected },
    CancelConnect,
    Disconnect { handle: u16, reply: Sender<()> },
    Encrypt { handle: u16, key: Key, ediv: u16, rand: [u8; 8], reply: Sender<Result<(), LeError>> },
    Pair { handle: u16, reply: Sender<Result<Bond, smp::Failure>> },
    RefuseSecurity { handle: u16 },
    Update { handle: u16, params: ConnectionParams, reply: Sender<Result<u16, LeError>> },
    Gatt { id: u32, handle: u16, operation: Operation, reply: Sender<Result<Answer, u8>> },
    CrossKeys(bool),
}

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

impl Stack {
    fn post_le(&self, request: Request) {
        let _ = self.messages.send(Message::Le(request));
    }

    /// Tells the observer of advertisers until [`Stack::le_stop_scan`]. A
    /// scan that runs goes on with these settings.
    pub fn le_scan(&self, active: bool, timing: ScanTiming) {
        self.post_le(Request::Scan { active, timing });
    }

    pub fn le_stop_scan(&self) {
        self.post_le(Request::StopScan);
    }

    /// Connects to a device once it is heard: the link's handle and its
    /// interval (1.25 ms). One at a time.
    pub fn le_connect(
        &self,
        peer: LeAddr,
        scan: ScanTiming,
        params: ConnectionParams,
        within: Duration,
    ) -> Result<(u16, u16), ConnectFailure> {
        let (reply, result) = mpsc::channel();
        self.post_le(Request::Connect { peer, scan, params, within, reply });
        // A cancel before this call did not see the request
        if self.cancelled.load(Ordering::Acquire) {
            self.le_cancel_connect();
        }
        result.recv_timeout(within + MARGIN).unwrap_or_else(|e| {
            if e == RecvTimeoutError::Disconnected {
                return Err(ConnectFailure::Cancelled);
            }
            self.le_cancel_connect();
            Err(ConnectFailure::Timeout)
        })
    }

    pub fn le_cancel_connect(&self) {
        self.post_le(Request::CancelConnect);
    }

    /// Whether the link is down, `within` at most
    pub fn le_disconnect(&self, handle: u16, within: Duration) -> bool {
        let (reply, result) = mpsc::channel();
        self.post_le(Request::Disconnect { handle, reply });
        result.recv_timeout(within) != Err(RecvTimeoutError::Timeout)
    }

    /// Encrypts the link with a stored key; `ediv` and `rand` are 0 for one
    /// of LE Secure Connections
    pub fn le_encrypt(&self, handle: u16, key: Key, ediv: u16, rand: [u8; 8]) -> Result<(), LeError> {
        let (reply, result) = mpsc::channel();
        self.post_le(Request::Encrypt { handle, key, ediv, rand, reply });
        result.recv_timeout(ENCRYPT_TIMEOUT).unwrap_or(Err(LeError::Status(status::CONNECTION_TIMEOUT)))
    }

    /// Pairs (Just Works) and gives the keys, on an encrypted link
    pub fn le_pair(&self, handle: u16) -> Result<Bond, smp::Failure> {
        let (reply, result) = mpsc::channel();
        self.post_le(Request::Pair { handle, reply });
        result.recv_timeout(PAIR_TIMEOUT).unwrap_or(Err(smp::Failure::Timeout))
    }

    /// Tells a device that asks for security that there will be none. Not
    /// for one that is being paired.
    pub fn le_refuse_security(&self, handle: u16) {
        self.post_le(Request::RefuseSecurity { handle });
    }

    /// Changes the link's parameters: its interval after that
    pub fn le_update(&self, handle: u16, params: ConnectionParams, within: Duration) -> Result<u16, LeError> {
        let (reply, result) = mpsc::channel();
        self.post_le(Request::Update { handle, params, reply });
        result.recv_timeout(within).unwrap_or(Err(LeError::Status(status::CONNECTION_TIMEOUT)))
    }

    /// Reads, writes, or lists the services of a device; else an ATT error
    /// code
    pub fn le_gatt(&self, handle: u16, operation: Operation, within: Duration) -> Result<Answer, u8> {
        let (reply, result) = mpsc::channel();
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        self.post_le(Request::Gatt { id, handle, operation, reply });
        result.recv_timeout(within).unwrap_or(Err(att::NO_ANSWER))
    }

    /// Whether pairing gives keys for both transports
    pub fn set_cross_keys(&self, on: bool) {
        self.post_le(Request::CrossKeys(on));
    }
}

enum Waiter {
    Down(Sender<()>),
    Encrypt(Sender<Result<(), LeError>>),
    Pair(Sender<Result<Bond, smp::Failure>>),
    Update(Sender<Result<u16, LeError>>),
}

/// The callers that wait, on the stack's thread. One that has given up is
/// told all the same, which does nothing.
#[derive(Default)]
pub struct Le {
    connecting: Vec<Connected>,
    waiters: Vec<(u16, Waiter)>,
    gatt: Vec<(u32, Sender<Result<Answer, u8>>)>,
}

impl Le {
    pub fn on_request(&mut self, now: Time, engine: &mut Engine, request: Request) {
        match request {
            Request::Scan { active, timing } => engine.le_scan(now, active, timing),
            Request::StopScan => engine.le_stop_scan(now),
            Request::Connect { peer, scan, params, within, reply } => {
                if self.connecting.is_empty() {
                    self.connecting.push(reply);
                    engine.le_connect(now, peer, scan, params, within);
                } else {
                    let _ = reply.send(Err(ConnectFailure::Busy));
                }
            }
            Request::CancelConnect => engine.le_cancel_connect(now),
            Request::Disconnect { handle, reply } => {
                // Without such a link there is nothing to wait for
                if engine.le_links().contains(&handle) {
                    self.waiters.push((handle, Waiter::Down(reply)));
                    engine.le_disconnect(now, handle);
                }
            }
            Request::Encrypt { handle, key, ediv, rand, reply } => {
                if engine.le_links().contains(&handle) {
                    self.waiters.push((handle, Waiter::Encrypt(reply)));
                    engine.le_encrypt(now, handle, key, ediv, rand);
                } else {
                    let _ = reply.send(Err(LeError::LinkDown(status::UNKNOWN_CONNECTION)));
                }
            }
            Request::Pair { handle, reply } => {
                self.waiters.push((handle, Waiter::Pair(reply)));
                engine.le_pair(now, handle);
            }
            Request::RefuseSecurity { handle } => engine.le_refuse_security(now, handle),
            Request::Update { handle, params, reply } => {
                if engine.le_links().contains(&handle) {
                    self.waiters.push((handle, Waiter::Update(reply)));
                    engine.le_update(now, handle, params);
                } else {
                    let _ = reply.send(Err(LeError::Status(status::UNKNOWN_CONNECTION)));
                }
            }
            Request::Gatt { id, handle, operation, reply } => {
                self.gatt.push((id, reply));
                engine.le_gatt(now, handle, id, operation);
            }
            Request::CrossKeys(on) => engine.set_cross_keys(on),
        }
    }

    /// Those of `handle` that wait for what `which` picks
    fn take(&mut self, handle: u16, which: impl Fn(&Waiter) -> bool) -> Vec<Waiter> {
        let (taken, kept) = std::mem::take(&mut self.waiters).into_iter().partition(|w| w.0 == handle && which(&w.1));
        self.waiters = kept;
        taken.into_iter().map(|w| w.1).collect()
    }

    pub fn on_event(&mut self, event: &Event) {
        match event {
            Event::Connected { handle, interval, .. } => {
                for c in self.connecting.drain(..) {
                    let _ = c.send(Ok((*handle, *interval)));
                }
            }
            Event::ConnectFailed { failure, .. } => {
                for c in self.connecting.drain(..) {
                    let _ = c.send(Err(*failure));
                }
            }
            Event::Encrypted { handle, result } => {
                for w in self.take(*handle, |w| matches!(w, Waiter::Encrypt(_))) {
                    if let Waiter::Encrypt(reply) = w {
                        let _ = reply.send(result.map_err(LeError::Status));
                    }
                }
            }
            Event::Paired { handle, result } => {
                for w in self.take(*handle, |w| matches!(w, Waiter::Pair(_))) {
                    if let Waiter::Pair(reply) = w {
                        let _ = reply.send(result.clone());
                    }
                }
            }
            // The device's own wishes change it too
            Event::Interval { handle, status: s, interval } => {
                for w in self.take(*handle, |w| matches!(w, Waiter::Update(_))) {
                    if let Waiter::Update(reply) = w {
                        let result = if *s == status::SUCCESS { Ok(*interval) } else { Err(LeError::Status(*s)) };
                        let _ = reply.send(result);
                    }
                }
            }
            Event::Gatt { id, result } => {
                if let Some(i) = self.gatt.iter().position(|g| g.0 == *id) {
                    let _ = self.gatt.remove(i).1.send(result.clone());
                }
            }
            Event::Disconnected { handle, reason } => {
                for w in self.take(*handle, |_| true) {
                    let _ = match w {
                        Waiter::Down(reply) => reply.send(()).is_ok(),
                        Waiter::Encrypt(reply) => reply.send(Err(LeError::LinkDown(*reason))).is_ok(),
                        Waiter::Pair(reply) => reply.send(Err(smp::Failure::LinkDown(*reason))).is_ok(),
                        Waiter::Update(reply) => reply.send(Err(LeError::LinkDown(*reason))).is_ok(),
                    };
                }
            }
            Event::Report(_)
            | Event::ScanFailed(_)
            | Event::SecurityAsked { .. }
            | Event::Value { .. }
            | Event::CrossKeys { .. } => {}
        }
    }

    /// Whether a connect is under way
    pub fn is_connecting(&self) -> bool {
        !self.connecting.is_empty()
    }

    /// The stack ends
    pub fn stop(&mut self) {
        *self = Le::default();
    }
}
