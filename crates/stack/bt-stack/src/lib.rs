//! BlueCaster's own Bluetooth host stack, running: one thread owns the
//! engine (bt-engine) and the transport, and every call comes to it as a
//! message.
//!
//! [`Stack`]'s calls wait for their answer, each for a limited time, so
//! they are not for the thread that encodes audio: that one has the
//! [`MediaSink`], which never waits. The [`Observer`] is told of everything
//! that happens, asked for or not.
//!
//! What to do about a failure (try again, drop a key, connect to somebody
//! else) is not decided here: that is bt-stack-host's part.

#![forbid(unsafe_code)]

mod loader;
mod media;
mod run;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use bt_hci::capture::HciCapture;
use bt_hci::{HostSink, TransportSource, UsbNeeds};
use media_queue::{LinkStats, MediaSink};

pub use bt_engine::a2dp::ConnectFailure;
pub use bt_engine::avdtp::{Failure, LocalEndpoint, RemoteEndpoint, SessionEvent, Step, StreamConfig};
pub use bt_engine::hci::{ControllerInfo, Fault};
pub use bt_engine::{Config, Event, Role};
pub use bt_proto::BdAddr;
pub use bt_proto::hci::status;
pub use loader::{LoadFailure, LoaderSetup};

/// Longer than the engine's own bring-up takes to give up
const INIT_TIMEOUT: Duration = Duration::from_secs(30);
/// Closing the connections and the transport
const STOP_TIMEOUT: Duration = Duration::from_secs(10);
/// The same for an adapter that is not there any more
const LOST_STOP_TIMEOUT: Duration = Duration::from_secs(1);

/// Where link keys are kept. Called on the stack's thread.
pub trait KeyStore: Send {
    fn link_key(&mut self, addr: BdAddr) -> Option<[u8; 16]>;
    /// In place of the device's old one
    fn store(&mut self, addr: BdAddr, key: [u8; 16], key_type: u8);
}

/// Told of what happens, on the stack's thread: it must not wait, and must
/// not call the [`Stack`]. A call returns after its result was told here.
pub trait Observer: Send {
    /// Keys are not told ([`KeyStore`])
    fn event(&mut self, event: &Event);
    /// The stack has ended, `asked` to or not. Nothing follows.
    fn ended(&mut self, why: &str, asked: bool);
}

/// Switches read while a stream runs
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tuning {
    /// ACL packets the controller may hold before it is given more audio;
    /// 0: as many as it takes
    pub controller_media_max: u8,
    /// Log the start of the first media packets
    pub packet_dump: bool,
    /// The controller keeps audio it could not send in time, on links that
    /// come up from now on ([`Config::media_flush`])
    pub media_flush_off: bool,
}

/// What a stack is started from
pub struct Setup {
    pub config: Config,
    pub transport: Box<dyn TransportSource>,
    /// What a USB transport is told
    pub usb: UsbNeeds,
    /// Downloads the adapter's firmware first, for one that starts without
    pub loader: Option<LoaderSetup>,
    pub capture: HciCapture,
    pub keys: Box<dyn KeyStore>,
    pub stats: Arc<LinkStats>,
    pub observer: Box<dyn Observer>,
    pub tuning: fn() -> Tuning,
    /// Called on the stack's thread as it starts, to raise its priority:
    /// every media packet passes through it. What it returns is dropped when
    /// the thread ends.
    pub thread_priority: Option<ThreadPriority>,
}

/// See [`Setup::thread_priority`]
pub type ThreadPriority = fn() -> Box<dyn std::any::Any>;

/// Why the stack did not start
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// The transport did not open
    Open(String),
    /// Its firmware could not be loaded
    Firmware(LoadFailure),
    /// The controller cannot be used
    Controller(Fault),
    /// The adapter went away meanwhile, or nothing came of it in time
    Failed(String),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::Open(why) | StartError::Failed(why) => f.write_str(why),
            StartError::Firmware(why) => why.error.fmt(f),
            StartError::Controller(fault) => fault.fmt(f),
        }
    }
}

impl std::error::Error for StartError {}

/// Why a call failed
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Connect(ConnectFailure),
    /// The device or the stream's state did not allow it
    Stream(Failure),
    /// The connection ended meanwhile
    Disconnected,
    /// [`Canceller::cancel`]
    Cancelled,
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
            Error::Cancelled => write!(f, "cancelled"),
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
    Cancel,
    Probe(Sender<()>),
    AfhChannels([u8; 10]),
    Central(BdAddr),
    /// End; `lost`: without a word to the adapter, which is not there
    Stop {
        lost: bool,
    },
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

/// Ends the calls that wait, from any thread
#[derive(Clone)]
pub struct Canceller {
    messages: Sender<Message>,
    cancelled: Arc<AtomicBool>,
}

impl Canceller {
    /// A connect under way is given up. Configuring and starting a stream
    /// return [`Error::Cancelled`] and leave their work to go on; suspending
    /// and closing are not cut short. The same goes for the calls that
    /// follow, until [`clear`](Self::clear).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.messages.send(Message::Cancel);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn clear(&self) {
        self.cancelled.store(false, Ordering::Release);
    }
}

/// A running stack. Dropping it closes the connections and the transport.
pub struct Stack {
    messages: Sender<Message>,
    /// The thread, and the channel that closes when it ends
    thread: Mutex<Option<(JoinHandle<()>, Receiver<()>)>>,
    controller: ControllerInfo,
    media: Mutex<Option<MediaSink>>,
    cancelled: Arc<AtomicBool>,
}

impl fmt::Debug for Stack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stack").finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Stack {
    /// Starts the stack and waits until the controller is set up
    pub fn start(setup: Setup) -> Result<Stack, StartError> {
        let (messages, inbox) = mpsc::channel();
        let (ready, ready_out) = mpsc::channel();
        let (ending, ended) = mpsc::channel();
        // One message for however many packets, until the thread looks
        let woken = Arc::new(AtomicBool::new(false));
        let wake = {
            let (messages, woken) = (messages.clone(), woken.clone());
            move || {
                if !woken.swap(true, Ordering::AcqRel) {
                    let _ = messages.send(Message::Media);
                }
            }
        };
        let (sink, queue, streaming) = media_queue::media::queue(setup.stats.clone(), Arc::new(wake));
        let host = Arc::new(Inbox { messages: messages.clone(), running: AtomicBool::new(true) });
        tracing::debug!("starting on {:?}", setup.transport);
        let loading = if setup.loader.is_some() { loader::LOADER_TIMEOUT } else { Duration::ZERO };
        let thread = std::thread::Builder::new()
            .name("bt-stack".into())
            .spawn(move || {
                let _ending = ending;
                let _priority = setup.thread_priority.map(|raise| raise());
                let media = media::Media::new(queue, streaming, woken, setup.stats.clone());
                run::Runner::new(setup, media, ready).run(&host, &inbox);
            })
            .map_err(|e| StartError::Failed(e.to_string()))?;
        let mut stack = Stack {
            messages,
            thread: Mutex::new(Some((thread, ended))),
            controller: ControllerInfo::default(),
            media: Mutex::new(Some(sink)),
            cancelled: Arc::default(),
        };
        let nothing = |_| StartError::Failed("the adapter was not set up in time".into());
        stack.controller = ready_out.recv_timeout(INIT_TIMEOUT + loading).map_err(nothing)??;
        Ok(stack)
    }

    pub fn controller(&self) -> &ControllerInfo {
        &self.controller
    }

    /// The end of the media queue for the encode thread; there is one
    pub fn take_media_sink(&self) -> Option<MediaSink> {
        lock(&self.media).take()
    }

    pub fn return_media_sink(&self, sink: MediaSink) {
        *lock(&self.media) = Some(sink);
    }

    pub fn canceller(&self) -> Canceller {
        Canceller { messages: self.messages.clone(), cancelled: self.cancelled.clone() }
    }

    fn ask(&self, addr: BdAddr, request: Request) -> Result<Answer, Error> {
        let (reply, answer) = mpsc::channel();
        let gone = || Error::Stopped("it has ended".into());
        self.messages.send(Message::Request(addr, request, reply)).map_err(|_| gone())?;
        // A cancel before this call did not see the request
        if self.cancelled.load(Ordering::Acquire) {
            let _ = self.messages.send(Message::Cancel);
        }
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

    /// Closes the stream and drops the link, whoever opened it; also ends a
    /// [`connect`](Self::connect) under way. Returns once the link is down.
    pub fn disconnect(&self, addr: BdAddr) -> Result<(), Error> {
        self.ask(addr, Request::Disconnect).map(drop)
    }

    /// Whether the controller answers a command within `timeout`
    pub fn probe(&self, timeout: Duration) -> bool {
        let (reply, answer) = mpsc::channel();
        self.messages.send(Message::Probe(reply)).is_ok() && answer.recv_timeout(timeout).is_ok()
    }

    /// Which of the 79 channels the controller may use (bit n: channel n)
    pub fn set_afh_channels(&self, map: [u8; 10]) {
        let _ = self.messages.send(Message::AfhChannels(map));
    }

    /// Asks to become the central of the link; the device may refuse
    pub fn request_central(&self, addr: BdAddr) {
        let _ = self.messages.send(Message::Central(addr));
    }

    /// Closes the connections and the transport, and ends the thread. With
    /// `lost` the adapter is known to be gone: nothing is closed one by one.
    pub fn stop(&self, lost: bool) {
        let Some((thread, ended)) = lock(&self.thread).take() else { return };
        let _ = self.messages.send(Message::Stop { lost });
        let timeout = if lost { LOST_STOP_TIMEOUT } else { STOP_TIMEOUT };
        match ended.recv_timeout(timeout) {
            // A driver may hold up the close of a device that is gone
            Err(RecvTimeoutError::Timeout) if lost => tracing::debug!("the adapter is still being closed"),
            Err(RecvTimeoutError::Timeout) => tracing::error!("the adapter could not be closed in time"),
            _ => {
                let _ = thread.join();
            }
        }
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        self.stop(false);
    }
}
