use win_sys::process::{RealtimePriority, priority_class};

#[test]
fn realtime_priority_preserves_and_restores_the_process_class() {
    let initial_class = priority_class();
    assert!(matches!(initial_class, "RealTime" | "High" | "AboveNormal" | "Normal" | "BelowNormal" | "Idle"));

    let mut priority = RealtimePriority::default();
    assert!(!priority.enabled());
    priority.set(false).unwrap();
    priority.set(false).unwrap();
    assert!(!priority.enabled());
    assert_eq!(priority_class(), initial_class);

    let enable = priority.set(true);
    let enabled = priority.enabled();
    let selected_class = priority_class();
    let enable_again = priority.set(true);
    let repeated_class = priority_class();
    let disable = priority.set(false);
    let disabled = !priority.enabled();
    let restored_class = priority_class();
    let disable_again = priority.set(false);
    let final_class = priority_class();

    println!("Process priority class: initial {initial_class}, selected {selected_class}, restored {restored_class}");
    enable.unwrap();
    assert!(enabled);
    assert!(matches!(selected_class, "RealTime" | "High" | "AboveNormal") || selected_class == initial_class);
    enable_again.unwrap();
    assert_eq!(repeated_class, selected_class);
    disable.unwrap();
    assert!(disabled);
    assert_eq!(restored_class, initial_class);
    disable_again.unwrap();
    assert_eq!(final_class, initial_class);
}
