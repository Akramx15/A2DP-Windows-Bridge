//! The thread against a transport made of a few answers. The way through a
//! whole stream is bt-engine's to test, and bt-stack-host's.

use std::sync::atomic::AtomicU32;
use std::time::Instant;

use bt_hci::{HciBackend, TransportKind, Upstream, UsbNeeds};

use super::*;

const A: BdAddr = BdAddr([0, 0xA2, 0xD0, 0, 0, 2]);

#[derive(Debug, Clone, Default)]
struct Fake {
    refuses_to_open: bool,
    /// The transport has room for one packet at a time and says when
    is_async: bool,
    /// It breaks when the page comes
    breaks: bool,
    /// Nobody answers the page for as long as the test runs
    silent_page: bool,
    /// Packets sent, and those sent without room
    sent: Arc<AtomicU32>,
    overrun: Arc<AtomicU32>,
    closed: Arc<AtomicBool>,
}

struct FakeBackend {
    fake: Fake,
    up: Option<Upstream>,
    busy: Arc<AtomicBool>,
}

impl TransportSource for Fake {
    fn kind(&self) -> TransportKind {
        TransportKind::Tcp
    }

    fn backend(&self, _needs: UsbNeeds) -> Box<dyn HciBackend> {
        Box::new(FakeBackend { fake: self.clone(), up: None, busy: Arc::default() })
    }
}

impl HciBackend for FakeBackend {
    fn is_async(&self) -> bool {
        self.fake.is_async
    }

    fn open(&mut self, upstream: Upstream) -> Result<(), String> {
        self.up = Some(upstream);
        if self.fake.refuses_to_open { Err("no such adapter".into()) } else { Ok(()) }
    }

    fn close(&mut self) {
        self.fake.closed.store(true, Ordering::Release);
    }

    fn can_send(&mut self, _packet_type: u8) -> bool {
        !self.busy.load(Ordering::Acquire)
    }

    fn send(&mut self, packet_type: u8, packet: &[u8]) -> bool {
        assert_eq!(packet_type, 1);
        self.fake.sent.fetch_add(1, Ordering::Relaxed);
        if self.busy.swap(true, Ordering::AcqRel) && self.fake.is_async {
            self.fake.overrun.fetch_add(1, Ordering::Relaxed);
        }
        let up = self.up.clone().unwrap();
        let [a, b] = [packet[0], packet[1]];
        let answers: Vec<Vec<u8>> = match u16::from_le_bytes([a, b]) {
            0x1009 => vec![vec![0x0E, 10, 1, a, b, 0, 1, 2, 3, 4, 5, 6]],
            0x1005 => vec![vec![0x0E, 11, 1, a, b, 0, 0xFD, 3, 0, 8, 0, 0, 0]],
            // The page: nobody there
            0x0405 if self.fake.breaks => {
                up.fail("unplugged");
                vec![]
            }
            // It ends when it is cancelled
            0x0405 if self.fake.silent_page => vec![vec![0x0F, 4, 0, 1, a, b]],
            0x0408 => {
                vec![vec![0x0E, 4, 1, a, b, 0], [&[0x03, 11, 2, 0, 0][..], &packet[3..9], &[1, 0]].concat()]
            }
            0x0405 => vec![vec![0x0F, 4, 0, 1, a, b], [&[0x03, 11, 4, 0, 0][..], &packet[3..9], &[1, 0]].concat()],
            _ => vec![vec![0x0E, 4, 1, a, b, 0]],
        };
        let (busy, is_async) = (self.busy.clone(), self.fake.is_async);
        let answer = move || {
            busy.store(false, Ordering::Release);
            up.packet_sent();
            for p in &answers {
                up.deliver(4, p);
            }
        };
        if is_async {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(2));
                answer();
            });
        } else {
            answer();
        }
        true
    }
}

struct NoKeys;

impl KeyStore for NoKeys {
    fn link_key(&mut self, _addr: BdAddr) -> Option<[u8; 16]> {
        None
    }
    fn store(&mut self, _addr: BdAddr, _key: [u8; 16], _key_type: u8) {}
}

/// What the observer was told, in words
struct Told(Sender<String>);

impl Observer for Told {
    fn event(&mut self, event: &Event) {
        let text = format!("{event:?}");
        let _ = self.0.send(text.split([' ', '(']).next().unwrap_or_default().into());
    }

    fn ended(&mut self, why: &str, asked: bool) {
        let _ = self.0.send(format!("{why} {asked}"));
    }
}

fn start_with(fake: &Fake, capture: HciCapture) -> (Result<Stack, StartError>, Receiver<String>) {
    let config = Config {
        local_name: "PC".into(),
        class_of_device: 0x200428,
        page_timeout: Duration::from_secs(20),
        pair_incoming: false,
        media_flush: None,
        endpoints: vec![],
    };
    let (told, events) = mpsc::channel();
    let setup = Setup {
        config,
        transport: Box::new(fake.clone()),
        capture,
        keys: Box::new(NoKeys),
        stats: Arc::default(),
        observer: Box::new(Told(told)),
        tuning: Tuning::default,
        thread_priority: None,
    };
    (Stack::start(setup), events)
}

fn start(fake: &Fake) -> (Result<Stack, StartError>, Receiver<String>) {
    start_with(fake, HciCapture::new())
}

#[test]
fn comes_up_and_goes_down_with_either_kind_of_transport() {
    for is_async in [false, true] {
        let fake = Fake { is_async, ..Fake::default() };
        let (stack, events) = start(&fake);
        let stack = stack.unwrap();
        assert_eq!(stack.controller().acl_packets, 8);
        assert_eq!(stack.connect(A), Err(Error::Connect(ConnectFailure::NoAnswer)));
        // Told before the call returned
        assert_eq!(events.try_iter().collect::<Vec<_>>(), ["Ready", "PageFailed", "ConnectFailed"]);
        assert_eq!(stack.disconnect(A), Ok(()));
        assert_eq!(stack.close(A), Ok(()));
        assert_eq!(stack.start_stream(A), Err(Error::Stream(Failure::BadState)));
        assert_eq!(stack.suspend(A), Err(Error::Stream(Failure::BadState)));
        assert!(stack.probe(Duration::from_secs(5)));
        stack.stop(false);
        assert!(fake.closed.load(Ordering::Acquire));
        assert_eq!((fake.sent.load(Ordering::Relaxed), fake.overrun.load(Ordering::Relaxed)), (15, 0));
        assert_eq!(events.try_iter().last().as_deref(), Some("stopped true"));
        assert!(!stack.probe(Duration::from_secs(5)));
        assert!(matches!(stack.connect(A), Err(Error::Stopped(_))));
    }
}

#[test]
fn an_adapter_that_does_not_open_is_told() {
    let fake = Fake { refuses_to_open: true, ..Fake::default() };
    let (stack, events) = start(&fake);
    assert_eq!(stack.unwrap_err(), StartError::Open("no such adapter".into()));
    assert!(fake.closed.load(Ordering::Acquire));
    assert_eq!(events.recv().as_deref(), Ok("no such adapter false"));
}

#[test]
fn an_unplugged_adapter_ends_every_call() {
    let (stack, events) = start(&Fake { breaks: true, ..Fake::default() });
    let stack = stack.unwrap();
    let before = Instant::now();
    assert_eq!(stack.connect(A), Err(Error::Stopped("unplugged".into())));
    assert!(matches!(stack.connect(A), Err(Error::Stopped(_))));
    assert!(before.elapsed() < Duration::from_secs(5));
    assert_eq!(events.try_iter().last().as_deref(), Some("unplugged false"));
}

#[test]
fn a_connect_is_cancelled_and_a_lost_adapter_is_left_alone() {
    let (stack, _events) = start(&Fake { silent_page: true, ..Fake::default() });
    let stack = Arc::new(stack.unwrap());
    let canceller = stack.canceller();
    let connecting = {
        let stack = stack.clone();
        std::thread::spawn(move || stack.connect(A))
    };
    std::thread::sleep(Duration::from_millis(50));
    canceller.cancel();
    assert_eq!(connecting.join().unwrap(), Err(Error::Connect(ConnectFailure::Cancelled)));
    // It holds until it is taken back
    assert_eq!(stack.connect(A), Err(Error::Connect(ConnectFailure::Cancelled)));
    canceller.clear();
    let connecting = {
        let stack = stack.clone();
        std::thread::spawn(move || stack.connect(A))
    };
    std::thread::sleep(Duration::from_millis(50));
    let before = Instant::now();
    stack.stop(true);
    assert!(before.elapsed() < Duration::from_secs(1));
    assert!(matches!(connecting.join().unwrap(), Err(Error::Stopped(_))));
}

#[test]
fn there_is_one_media_sink_and_it_takes_nothing_without_a_stream() {
    let (stack, _events) = start(&Fake::default());
    let stack = stack.unwrap();
    let mut sink = stack.take_media_sink().unwrap();
    assert!(stack.take_media_sink().is_none());
    assert!(!sink.send(&media_queue::MediaPacket::default()));
    stack.return_media_sink(sink);
    assert!(stack.take_media_sink().is_some());
}

#[test]
fn both_directions_are_captured() {
    let path = std::env::temp_dir().join(format!("bt-stack-capture-{}.pklg", std::process::id()));
    let capture = HciCapture::new();
    capture.start(&path).unwrap();
    drop(start_with(&Fake::default(), capture.clone()));
    capture.stop();
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let (mut commands, mut events, mut at) = (0, 0, 0);
    while at + 13 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        match bytes[at + 12] {
            0 => commands += 1,
            1 => events += 1,
            _ => {}
        }
        at += 4 + len;
    }
    assert_eq!((commands, events), (13, 13));
}
