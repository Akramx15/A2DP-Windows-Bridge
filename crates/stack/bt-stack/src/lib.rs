//! BlueCaster's own Bluetooth host stack, running: one thread owns the
//! engine (bt-engine) and the transport, and every call comes to it as a
//! message.
//!
//! [`Stack`]'s calls wait for their answer, each for a limited time, so
//! they are not for the thread that encodes audio: that one has the
//! [`MediaSink`], which never waits. What happens without being asked for
//! comes over the [`Event`] channel.

#![forbid(unsafe_code)]

mod run;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use bt_hci::capture::HciCapture;
use bt_hci::{HostSink, TransportSource, UsbNeeds};
use media_queue::{LinkStats, MediaSink};

pub use bt_engine::a2dp::ConnectFailure;
pub use bt_engine::avdtp::{Failure, LocalEndpoint, RemoteEndpoint, SessionEvent, Step, StreamConfig};
pub use bt_engine::hci::ControllerInfo;
pub use bt_engine::{Config, Event};
pub use bt_proto::BdAddr;

/// Longer than the engine's own bring-up takes to give up
const INIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Where link keys are kept. Called on the stack's thread.
pub trait KeyStore: Send {
    fn link_key(&mut self, addr: BdAddr) -> Option<[u8; 16]>;
    /// In place of the device's old one
    fn store(&mut self, addr: BdAddr, key: [u8; 16], key_type: u8);
}

/// Why a call failed
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Connect(ConnectFailure),
    /// The device or the stream's state did not allow it
    Stream(Failure),
    /// The connection ended meanwhile
    Disconnected,
    /// No result in time
    Timeout,
    /// The stack does not run (any more)
    Stopped(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Connect(e) => write!(f, "connecting failed: {e:?}"),
            Error::Stream(e) => write!(f, "the stream failed: {e:?}"),
            Error::Disconnected => write!(f, "the connection ended"),
            Error::Timeout => write!(f, "no result in time"),
            Error::Stopped(why) => write!(f, "the stack stopped: {why}"),
        }
    }
}

impl std::error::Error for Error {}

/// What a call asks for
#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    Connect,
    Configure(StreamConfig),
    Start,
    Suspend,
    Close,
    Disconnect,
}

#[derive(Debug, Default)]
struct Answer {
    endpoints: Vec<RemoteEndpoint>,
    payload: usize,
}

type Reply = Sender<Result<Answer, Error>>;

enum Message {
    /// From the controller (H4 packet type)
    Packet(u8, Vec<u8>),
    /// The transport has room again
    Sent,
    /// The transport is gone
    TransportFailed(String),
    /// Audio is in the queue
    Media,
    Request(BdAddr, Request, Reply),
    Stop,
}

/// The transport's I/O threads: they only put into the queue
struct Inbox {
    messages: Sender<Message>,
    running: AtomicBool,
}

impl HostSink for Inbox {
    fn current(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    fn deliver(&self, packet_type: u8, packet: &[u8]) {
        if self.current() {
            let _ = self.messages.send(Message::Packet(packet_type, packet.to_vec()));
        }
    }

    fn packet_sent(&self) {
        if self.current() {
            let _ = self.messages.send(Message::Sent);
        }
    }

    fn fail(&self, why: &str) {
        if self.current() {
            let _ = self.messages.send(Message::TransportFailed(why.into()));
        }
    }
}

/// A running stack. Dropping it closes the connections and the transport.
pub struct Stack {
    messages: Sender<Message>,
    thread: Option<JoinHandle<()>>,
    controller: ControllerInfo,
    media: Mutex<Option<MediaSink>>,
}

impl fmt::Debug for Stack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stack").finish_non_exhaustive()
    }
}

impl Stack {
    /// Starts the stack and waits until the controller is set up
    pub fn start(
        config: Config,
        transport: Box<dyn TransportSource>,
        capture: HciCapture,
        keys: Box<dyn KeyStore>,
        stats: Arc<LinkStats>,
    ) -> Result<(Stack, Receiver<Event>), Error> {
        let (messages, inbox) = mpsc::channel();
        let (events, events_out) = mpsc::channel();
        let (ready, ready_out) = mpsc::channel();
        // One message for however many packets, until the thread looks
        let woken = Arc::new(AtomicBool::new(false));
        let wake = {
            let (messages, woken) = (Mutex::new(messages.clone()), woken.clone());
            move || {
                if !woken.swap(true, Ordering::AcqRel) {
                    let messages = messages.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = messages.send(Message::Media);
                }
            }
        };
        let (sink, media, streaming) = media_queue::media::queue(stats.clone(), Arc::new(wake));
        let host = Arc::new(Inbox { messages: messages.clone(), running: AtomicBool::new(true) });
        tracing::info!("Bluetooth stack: starting on {transport:?}");
        let thread = std::thread::Builder::new()
            .name("bt-stack".into())
            .spawn(move || {
                let backend = transport.backend(UsbNeeds::default());
                let media = run::Media { queue: media, streaming, woken, stats, addr: None };
                run::Runner::new(config, backend, capture, keys, media, events, ready).run(&host, &inbox);
            })
            .map_err(|e| Error::Stopped(e.to_string()))?;
        let mut stack = Stack {
            messages,
            thread: Some(thread),
            controller: ControllerInfo::default(),
            media: Mutex::new(Some(sink)),
        };
        stack.controller = ready_out.recv_timeout(INIT_TIMEOUT).map_err(|_| Error::Timeout)?.map_err(Error::Stopped)?;
        Ok((stack, events_out))
    }

    pub fn controller(&self) -> &ControllerInfo {
        &self.controller
    }

    /// The end of the media queue for the encode thread; there is one
    pub fn take_media_sink(&self) -> Option<MediaSink> {
        self.media.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    pub fn return_media_sink(&self, sink: MediaSink) {
        *self.media.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink);
    }

    fn ask(&self, addr: BdAddr, request: Request) -> Result<Answer, Error> {
        let (reply, answer) = mpsc::channel();
        let gone = || Error::Stopped("it has ended".into());
        self.messages.send(Message::Request(addr, request, reply)).map_err(|_| gone())?;
        // The thread answers every request in time, or ends
        answer.recv().map_err(|_| gone())?
    }

    /// Connects and lists the device's audio sinks. One try: whether to
    /// make another is the caller's to say.
    pub fn connect(&self, addr: BdAddr) -> Result<Vec<RemoteEndpoint>, Error> {
        self.ask(addr, Request::Connect).map(|a| a.endpoints)
    }

    /// Configures and opens a stream, in place of one there is. Gives the
    /// largest media payload it takes, the RTP header not counted.
    pub fn configure(&self, addr: BdAddr, config: StreamConfig) -> Result<usize, Error> {
        self.ask(addr, Request::Configure(config)).map(|a| a.payload)
    }

    /// Starts the stream: what the [`MediaSink`] is given from now on is
    /// sent
    pub fn start_stream(&self, addr: BdAddr) -> Result<(), Error> {
        self.ask(addr, Request::Start).map(drop)
    }

    /// Pauses the stream after the audio already queued
    pub fn suspend(&self, addr: BdAddr) -> Result<(), Error> {
        self.ask(addr, Request::Suspend).map(drop)
    }

    /// Closes the stream, likewise; the connection stays
    pub fn close(&self, addr: BdAddr) -> Result<(), Error> {
        self.ask(addr, Request::Close).map(drop)
    }

    /// Closes the stream and the connection; also ends a
    /// [`connect`](Self::connect) under way
    pub fn disconnect(&self, addr: BdAddr) -> Result<(), Error> {
        self.ask(addr, Request::Disconnect).map(drop)
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
