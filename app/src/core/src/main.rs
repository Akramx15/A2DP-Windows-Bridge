//! bluecaster-core: BlueCaster's core as a program. On Windows
//! (windows/start.rs) it is the resident process (core service, tray, IPC
//! for the UI), and `--cli` runs the command line instead (same core, no tray
//! and no IPC). Other systems have the command line only so far
//! (portable/start.rs).
//!
//! A module declared for Windows alone below is one the resident process
//! needs. Some use nothing of Windows themselves: they wait for the tray,
//! the window's start and the IPC of the other systems.

#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

mod cli;
// The parts for the window's log view wait for the resident process
#[cfg_attr(not(windows), allow(dead_code))]
mod logging;
mod os;
#[cfg_attr(windows, path = "windows/start.rs")]
#[cfg_attr(not(windows), path = "portable/start.rs")]
mod start;
mod stream_requests;

#[cfg(windows)]
mod agent;
#[cfg(windows)]
mod agent_shell;
#[cfg(windows)]
mod bundle;
#[cfg(windows)]
mod classic;
#[cfg(windows)]
mod crashes;
#[cfg(windows)]
mod diagnostics;
#[cfg(windows)]
mod driver;
#[cfg(windows)]
mod gaia;
#[cfg(windows)]
mod gatt;
#[cfg(windows)]
mod handover;
#[cfg(windows)]
mod headless;
#[cfg(windows)]
mod hotkeys;
#[cfg(windows)]
mod idle_listen;
#[cfg(windows)]
mod pairing;
#[cfg(windows)]
mod quit;
#[cfg(windows)]
mod request;
#[cfg(windows)]
mod resident;
#[cfg(windows)]
mod resync;
#[cfg(windows)]
mod rfcomm;
#[cfg(windows)]
mod rules;
#[cfg(windows)]
mod server;
#[cfg(windows)]
mod service_host;
#[cfg(windows)]
mod service_setup;
#[cfg(windows)]
mod settings_backup;
#[cfg(windows)]
mod state;
#[cfg(windows)]
mod tray_image;
#[cfg(windows)]
mod vb_cable;
#[cfg(windows)]
mod zip;

use pipeline::path_thread;

fn main() {
    // What the core and the crates below it take from the system, before
    // anything uses them (every mode of this program)
    os::install();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The two processes for a second adapter run on a thread for audio paths:
    // they may build one, and this thread has whatever stack the linker gave it.
    //
    // The A2DP sink tool on a second adapter (developer mode), started by a
    // core: logs to its stderr, which that core writes into its own log
    if args.first().map(String::as_str) == Some(bluecaster_core::sink_child::CHILD_ARG) {
        logging::init_child();
        std::process::exit(path_thread::run("sink-host", || bluecaster_core::sink_child::run_child(&args[1..])));
    }
    // An Auracast broadcast's assistants on a second adapter (developer
    // mode), started by a core: logs to its stderr, as the sink tool's
    if args.first().map(String::as_str) == Some(bluecaster_core::assist_child::CHILD_ARG) {
        logging::init_child();
        std::process::exit(path_thread::run("assist-host", || bluecaster_core::assist_child::run_child(&args[1..])));
    }
    std::process::exit(start::run(&args));
}

/// The saved devices' names, for the HCI capture to mask wherever they
/// appear (it learns the others from the packets that name a device)
pub(crate) fn know_saved_names(capture: &bt_hci::capture::HciCapture, config: &std::path::Path) {
    let profiles = bluecaster_core::profiles::load(config);
    let devices = bluecaster_core::devices::load(config).into_iter().chain(bluecaster_core::devices::load_le(config));
    let names: Vec<String> = profiles.into_iter().map(|p| p.device_name).chain(devices.map(|d| d.name)).collect();
    capture.know_names(names.iter().map(String::as_str));
}
