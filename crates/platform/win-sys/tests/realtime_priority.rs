use win_sys::process::RealtimePriority;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetPriorityClass, HIGH_PRIORITY_CLASS, PROCESS_CREATION_FLAGS, REALTIME_PRIORITY_CLASS,
    SetPriorityClass,
};

#[test]
fn disabling_realtime_priority_when_disabled_is_a_noop() {
    let mut priority = RealtimePriority::default();
    assert!(!priority.enabled());
    priority.set(false).unwrap();
    priority.set(false).unwrap();
    assert!(!priority.enabled());
}

#[test]
fn realtime_priority_restores_previous_class() {
    // SAFETY: the current process pseudo-handle needs no cleanup.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: the pseudo-handle refers to this live process.
    let previous = unsafe { GetPriorityClass(process) };
    assert_ne!(previous, 0, "could not read the initial priority class");

    let mut priority = RealtimePriority::default();
    let enable = priority.set(true);
    let enabled = priority.enabled();
    // SAFETY: the pseudo-handle refers to this live process.
    let first_class = unsafe { GetPriorityClass(process) };
    let enable_again = priority.set(true);
    // SAFETY: the pseudo-handle refers to this live process.
    let second_class = unsafe { GetPriorityClass(process) };
    let disable = priority.set(false);
    let disabled = !priority.enabled();
    // SAFETY: the pseudo-handle refers to this live process.
    let restored_class = unsafe { GetPriorityClass(process) };
    let disable_again = priority.set(false);
    // SAFETY: the pseudo-handle refers to this live process.
    let final_class = unsafe { GetPriorityClass(process) };

    // Restore the original class directly if the code under test could not.
    if final_class != previous {
        // SAFETY: the handle is live and the class was read from this process.
        let restored = unsafe { SetPriorityClass(process, PROCESS_CREATION_FLAGS(previous)) }.is_ok();
        // SAFETY: the pseudo-handle refers to this live process.
        if !restored || unsafe { GetPriorityClass(process) } != previous {
            std::process::exit(1);
        }
    }

    enable.unwrap();
    assert!(enabled);
    assert!(matches!(PROCESS_CREATION_FLAGS(first_class), REALTIME_PRIORITY_CLASS | HIGH_PRIORITY_CLASS));
    let selected = if first_class == REALTIME_PRIORITY_CLASS.0 { "RealTime" } else { "High" };
    println!("Selected process priority class: {selected}");
    enable_again.unwrap();
    assert_eq!(second_class, first_class);
    disable.unwrap();
    assert!(disabled);
    assert_eq!(restored_class, previous);
    disable_again.unwrap();
    assert_eq!(final_class, previous);
}
