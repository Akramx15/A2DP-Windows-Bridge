//! Where decoded input goes: the HID engine (bt-host) hands every batch of
//! Windows inputs to one [`InputSink`], chosen by the core when the stack
//! starts:
//!
//! - [`LocalSink`]: `SendInput` in this process, with the guard's copy of
//!   the held keys (win_sys::hid_guard). The resident app and the command
//!   line.
//! - [`DryRunSink`]: counted only (the emulator test).
//! - the input helper's sink (crate input-helper): queued for a helper
//!   process that passes the input to Windows on every desktop (a headless
//!   core, later the service).
//!
//! A sink never blocks the BTstack thread for longer than a short lock.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use hid_types::{
    Delivery, DeliveryLog, DryRunSink, HidCounters, InputSink, SELF_TEST_INPUT, SelfTest, SelfTestFailure,
};
use win_sys::hid_guard::{HeldSection, HeldSet};
use win_sys::input_inject::Inject;

/// What [`LocalSink`] calls in Windows: a seam, so that tests never call
/// `SendInput`
pub trait LocalInjector: Send + Sync {
    /// Ok(all inserted) or Err((inserted, why))
    fn send(&self, batch: &[Inject]) -> Result<usize, (usize, String)>;
    fn lock_keys(&self) -> u8;
    /// The tick count now; None: Windows' last input is not checked
    fn tick(&self) -> Option<u32>;
    /// Whether Windows registered input at or after `tick`
    fn input_since(&self, tick: u32) -> Option<bool>;
}

/// The real one: `SendInput`, `GetKeyState`, `GetLastInputInfo`
pub struct WindowsInjector;

impl LocalInjector for WindowsInjector {
    fn send(&self, batch: &[Inject]) -> Result<usize, (usize, String)> {
        win_sys::input_inject::send(batch).map_err(|e| {
            let why = e.to_string();
            let win_sys::input_inject::InjectError::Partial { inserted, .. } = e;
            (inserted, why)
        })
    }

    fn lock_keys(&self) -> u8 {
        win_sys::input_inject::lock_keys()
    }

    fn tick(&self) -> Option<u32> {
        Some(win_sys::input_inject::tick_now())
    }

    fn input_since(&self, tick: u32) -> Option<bool> {
        win_sys::input_inject::input_since(tick)
    }
}

/// How long the self-test waits before it asks Windows for its last input
const SELF_TEST_SETTLE: Duration = Duration::from_millis(100);

/// `SendInput` in this process; the keys held are written to the guard's
/// section ([`HeldSection`]) when one is given
pub struct LocalSink {
    held: Option<Arc<HeldSection>>,
    held_set: Mutex<HeldSet>,
    injector: Box<dyn LocalInjector>,
    log: DeliveryLog,
}

impl std::fmt::Debug for LocalSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalSink").field("guarded", &self.held.is_some()).finish_non_exhaustive()
    }
}

impl LocalSink {
    pub fn new(held: Option<Arc<HeldSection>>) -> LocalSink {
        LocalSink::with_injector(held, Box::new(WindowsInjector))
    }

    pub fn with_injector(held: Option<Arc<HeldSection>>, injector: Box<dyn LocalInjector>) -> LocalSink {
        LocalSink { held, held_set: Mutex::default(), injector, log: DeliveryLog::default() }
    }

    /// Follows what Windows took; the guard's copy is written when it changed
    fn track_held(&self, injected: &[Inject]) {
        let Some(section) = &self.held else { return };
        let mut set = self.held_set.lock().unwrap_or_else(|e| e.into_inner());
        if set.apply(injected) {
            section.store(&set);
        }
    }
}

impl InputSink for LocalSink {
    fn pass(&self, from: Option<[u8; 6]>, injects: &[Inject], c: &Arc<HidCounters>) {
        if injects.is_empty() {
            return;
        }
        let tick = from.and_then(|_| self.injector.tick());
        let taken = match self.injector.send(injects) {
            Ok(n) => n,
            Err((inserted, why)) => {
                // Not per event: a held key repeats this many times a second
                if c.blocked.load(Ordering::Relaxed) == 0 {
                    tracing::warn!("hid: Windows refused input ({why}); further refusals are only counted");
                }
                inserted
            }
        };
        let taken = taken.min(injects.len());
        // The first `taken` went in, in order
        self.track_held(&injects[..taken]);
        c.injected.fetch_add(taken as u64, Ordering::Relaxed);
        c.blocked.fetch_add((injects.len() - taken) as u64, Ordering::Relaxed);
        if let Some(device) = from.filter(|_| taken == injects.len()) {
            self.log.record(device, tick, tick.map(|_| false));
        }
    }

    fn lock_keys(&self) -> Option<u8> {
        Some(self.injector.lock_keys())
    }

    fn delivered(&self, device: &[u8; 6]) -> Option<Delivery> {
        self.log.get(device, &|tick| self.injector.input_since(tick))
    }

    fn note_delivery(&self, device: [u8; 6]) {
        let tick = self.injector.tick();
        self.log.record(device, tick, tick.map(|_| false));
    }

    fn self_test(&self, _wait: Duration) -> SelfTest {
        let tick = self.injector.tick();
        match self.injector.send(&[SELF_TEST_INPUT]) {
            Ok(1) => {
                let windows_saw = tick.and_then(|t| {
                    std::thread::sleep(SELF_TEST_SETTLE);
                    self.injector.input_since(t)
                });
                SelfTest::Passed { windows_saw }
            }
            _ => SelfTest::Failed(SelfTestFailure::Refused),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: [u8; 6] = [0, 0x11, 0x22, 0x33, 0x44, 0x55];
    const B: [u8; 6] = [0, 0x11, 0x22, 0x33, 0x44, 0x66];

    fn key() -> Inject {
        Inject::Key { scan: 0x1E, extended: false, up: false }
    }

    /// A fake Windows: takes `take` inputs of each batch (None: all) and
    /// records every call; never calls SendInput
    #[derive(Default)]
    struct Fake {
        take: Mutex<Option<usize>>,
        sent: Mutex<Vec<Inject>>,
        last_input: Mutex<u32>,
        now: Mutex<u32>,
    }

    struct FakeRef(Arc<Fake>);

    impl LocalInjector for FakeRef {
        fn send(&self, batch: &[Inject]) -> Result<usize, (usize, String)> {
            self.0.sent.lock().unwrap().extend_from_slice(batch);
            match *self.0.take.lock().unwrap() {
                Some(n) if n < batch.len() => Err((n, "refused".into())),
                _ => Ok(batch.len()),
            }
        }
        fn lock_keys(&self) -> u8 {
            5
        }
        fn tick(&self) -> Option<u32> {
            Some(*self.0.now.lock().unwrap())
        }
        fn input_since(&self, tick: u32) -> Option<bool> {
            Some(win_sys::input_inject::tick_not_older(*self.0.last_input.lock().unwrap(), tick))
        }
    }

    #[test]
    fn local_delivery_needs_every_input_taken_and_follows_windows() {
        let fake = Arc::new(Fake::default());
        *fake.now.lock().unwrap() = 1000;
        let sink = LocalSink::with_injector(None, Box::new(FakeRef(fake.clone())));
        let c = Arc::new(HidCounters::default());
        // An empty batch never reaches Windows
        sink.pass(Some(A), &[], &c);
        assert!(fake.sent.lock().unwrap().is_empty());
        // Refused in part: counted, not delivered
        *fake.take.lock().unwrap() = Some(1);
        sink.pass(Some(A), &[key(), key()], &c);
        assert_eq!((c.injected.load(Ordering::Relaxed), c.blocked.load(Ordering::Relaxed)), (1, 1));
        assert_eq!(sink.delivered(&A), None);
        // Taken: delivered; Windows' last input is older at first, then not
        *fake.take.lock().unwrap() = None;
        *fake.last_input.lock().unwrap() = 900;
        sink.pass(Some(A), &[key()], &c);
        assert_eq!(sink.delivered(&A).unwrap().windows_saw, Some(false));
        *fake.last_input.lock().unwrap() = 1010;
        assert_eq!(sink.delivered(&A).unwrap().windows_saw, Some(true));
        // A release is nobody's delivery
        sink.pass(None, &[key()], &c);
        assert_eq!(sink.delivered(&B), None);
        assert_eq!(sink.lock_keys(), Some(5));
    }

    #[test]
    fn local_self_test_injects_a_zero_move() {
        let fake = Arc::new(Fake::default());
        *fake.now.lock().unwrap() = 50;
        *fake.last_input.lock().unwrap() = 50;
        let sink = LocalSink::with_injector(None, Box::new(FakeRef(fake.clone())));
        assert_eq!(sink.self_test(Duration::ZERO), SelfTest::Passed { windows_saw: Some(true) });
        assert_eq!(*fake.sent.lock().unwrap(), [SELF_TEST_INPUT]);
        *fake.take.lock().unwrap() = Some(0);
        assert_eq!(sink.self_test(Duration::ZERO), SelfTest::Failed(SelfTestFailure::Refused));
        // The test input is nobody's delivery
        assert_eq!(sink.delivered(&A), None);
    }
}
