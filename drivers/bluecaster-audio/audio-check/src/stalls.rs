//! How often the PC itself stands still, without any audio: a program that
//! comes late loses audio with every driver, so this tells a late test
//! program from a fault of the cable.

use std::thread;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentThread, INFINITE, SetThreadAffinityMask,
    SetThreadPriority, SetWaitableTimer, THREAD_PRIORITY_TIME_CRITICAL, TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows::core::PCWSTR;

use crate::Outcome;
use crate::wasapi::now;

/// Gaps from this length on count, in ms: half an ordinary period
const LONG: f64 = 5.0;

struct Timer(HANDLE);

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: created by watch(), closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Wakes up every millisecond on one processor. Returns the gaps between
/// wake-ups that were too long, in ms.
fn watch(processor: usize, until: u64) -> windows::core::Result<Vec<f64>> {
    // SAFETY: the calls concern this thread and a timer it closes itself.
    let timer = unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL)?;
        if SetThreadAffinityMask(GetCurrentThread(), 1 << processor) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let flags = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
        Timer(CreateWaitableTimerExW(None, PCWSTR::null(), flags, TIMER_ALL_ACCESS.0)?)
    };
    let (mut last, mut long) = (now(), Vec::new());
    while last < until {
        // SAFETY: the timer is open; a negative time is relative.
        unsafe {
            SetWaitableTimer(timer.0, &-10_000, 0, None, None, false)?;
            WaitForSingleObject(timer.0, INFINITE);
        }
        let time = now();
        let gap = (time - last) as f64 / 1e4;
        if gap >= LONG {
            long.push(gap);
        }
        last = time;
    }
    Ok(long)
}

pub fn stalls(seconds: u64) -> Outcome {
    let until = now() + seconds * 10_000_000;
    let processors = thread::available_parallelism().map_or(1, |n| n.get().min(usize::BITS as usize));
    let threads: Vec<_> = (0..processors).map(|p| thread::spawn(move || watch(p, until))).collect();
    for (processor, thread) in threads.into_iter().enumerate() {
        let long =
            thread.join().map_err(|_| "a thread panicked")?.map_err(|e| format!("processor {processor}: {e}"))?;
        let over = |ms: f64| long.iter().filter(|gap| **gap >= ms).count();
        let longest = long.iter().copied().fold(0.0, f64::max);
        println!(
            "processor {processor}: held up {} times for {LONG} ms or more, {} for 10, {} for 20; longest {longest:.1} ms",
            over(LONG),
            over(10.0),
            over(20.0)
        );
    }
    Ok(())
}
