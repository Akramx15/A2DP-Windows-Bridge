//! Stack starts do not leak file descriptors: BTstack's POSIX run loop made
//! two new pipes at each init and never closed them, and the core inits it at
//! every stack start (build.rs, patched_run_loop_posix). Its own test binary:
//! other tests' files would move the count. Windows: run_loop_handles.rs.

#![cfg(unix)]

use std::sync::mpsc;
use std::time::Duration;

use btstack_sys::{App, HciBackend, Remote, Source, Stack, Upstream};

/// The open file descriptors of this process, plus the one that lists them
fn fd_count() -> usize {
    std::fs::read_dir("/dev/fd").unwrap().count()
}

struct FakeBackend;

impl HciBackend for FakeBackend {
    fn is_async(&self) -> bool {
        false
    }
    fn open(&mut self, _upstream: Upstream) -> Result<(), String> {
        Ok(())
    }
    fn close(&mut self) {}
    fn send(&mut self, _packet_type: u8, _packet: &[u8]) -> bool {
        true
    }
}

struct TestApp(mpsc::Sender<()>);

impl App for TestApp {
    fn on_packet(&mut self, _s: &Stack, _source: Source, _packet_type: u8, _channel: u16, _packet: &[u8]) {}
    fn on_wake(&mut self, _s: &Stack) {
        let _ = self.0.send(());
    }
    fn on_timer(&mut self, _s: &Stack, _id: u32) {}
}

/// One stack start and stop with the run loop running in between
fn one_run() {
    let (tx, rx) = mpsc::channel();
    let (remote_tx, remote_rx) = mpsc::channel::<Remote>();
    let thread = std::thread::spawn(move || {
        btstack_sys::run(move |stack, remote| {
            stack.hci_init(Box::new(FakeBackend));
            stack.set_link_key_store(None);
            stack.power_on().expect("power on");
            remote_tx.send(remote).unwrap();
            Box::new(TestApp(tx))
        })
        .unwrap();
    });
    let remote = remote_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    remote.wake();
    rx.recv_timeout(Duration::from_secs(5)).expect("the run loop woke");
    remote.request_exit();
    thread.join().unwrap();
}

#[test]
fn stack_starts_do_not_leak_file_descriptors() {
    // The first runs make what lives as long as the process
    one_run();
    one_run();
    let before = fd_count();
    const RUNS: usize = 20;
    for _ in 0..RUNS {
        one_run();
    }
    let after = fd_count();
    // Four per run before the fix (80)
    assert!(after <= before + 5, "{before} file descriptors before {RUNS} runs, {after} after");
}
