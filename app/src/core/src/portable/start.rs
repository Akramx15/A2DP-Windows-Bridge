//! The program's modes on other systems than Windows. Without an option (or
//! with `--headless`): the core that keeps running, without a tray
//! (portable/headless.rs). `--cli` is the command line, `--quit` and
//! `--resync` ask the running core as on Windows. The service, the session
//! agent and the input helper are Windows' own.

use std::io::Write as _;

use crate::{cli, headless, logging, quit, resync, settings_backup};

/// The modes and options of windows/start.rs that only Windows has
const WINDOWS_MODES: &[&str] = &[
    "--agent",
    "--service",
    "--service-data",
    "--install-service",
    "--uninstall-service",
    "--service-setup",
    "--request",
    "--input-helper",
    "--hid-guard",
];

/// What the core that keeps running takes. `--background` and `--minimized`
/// ask Windows' core not to open the window.
const RUN_OPTIONS: &[&str] = &["--headless", "--background", "--minimized", settings_backup::RESTARTED_ARG];

/// What the program does with its arguments
#[derive(Debug, PartialEq, Eq)]
enum Mode<'a> {
    Cli,
    Quit,
    Resync,
    Help,
    Version,
    /// A mode this system lacks, by its option
    Unavailable(&'a str),
    /// An option that means nothing without `--cli`
    Unknown(&'a str),
    /// No other mode asked for: the core keeps running
    Resident,
}

fn mode(args: &[String]) -> Mode<'_> {
    let has = |names: &[&str]| args.iter().any(|a| names.contains(&a.as_str()));
    if has(&["--cli"]) {
        return Mode::Cli;
    }
    if let Some(option) = args.iter().find(|a| WINDOWS_MODES.contains(&a.as_str())) {
        return Mode::Unavailable(option);
    }
    if has(&["-h", "--help"]) {
        Mode::Help
    } else if has(&["-V", "--version"]) {
        Mode::Version
    } else if has(&["--quit"]) {
        Mode::Quit
    } else if has(&["--resync"]) {
        Mode::Resync
    } else if let Some(option) = args.iter().find(|a| !RUN_OPTIONS.contains(&a.as_str())) {
        Mode::Unknown(option)
    } else {
        Mode::Resident
    }
}

/// Runs what `args` ask for; the exit code
pub fn run(args: &[String]) -> i32 {
    match mode(args) {
        Mode::Cli => run_cli(args),
        // Neither logs nor the settings: only the running core's
        Mode::Quit => {
            let code = quit::run();
            if code == 2 {
                let _ = writeln!(std::io::stderr(), "BlueCaster is not running.");
            }
            code
        }
        Mode::Resync => resync::run(),
        Mode::Help => cli::run(&["--help".to_string()]),
        Mode::Version => {
            let _ = writeln!(std::io::stdout(), "bluecaster-core {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Mode::Unavailable(option) => refuse(&format!("{option} is not available on this system.")),
        Mode::Unknown(option) => {
            refuse(&format!("{option} does not work without --cli. Use --help to see the options."))
        }
        Mode::Resident => run_resident(args),
    }
}

fn refuse(why: &str) -> i32 {
    let _ = writeln!(std::io::stderr(), "{why}");
    2
}

/// Logs to daily files in the settings folder, as on Windows
fn run_resident(args: &[String]) -> i32 {
    let config = bluecaster_core::paths::config_dir();
    // Dropped on return, before main's process::exit skips destructors: the
    // log is flushed
    let _log = logging::init(&logging::LogOptions {
        dir: Some(bluecaster_core::paths::log_dir(&config)),
        crash_dir: Some(bluecaster_core::paths::crash_dir(&config)),
        // Developer mode's logging from the first line
        dev: bluecaster_core::settings::Settings::load(&config).log(),
        ..Default::default()
    });
    headless::run(args)
}

fn run_cli(args: &[String]) -> i32 {
    let config = bluecaster_core::paths::config_dir();
    // Dropped on return, before main's process::exit skips destructors
    let _log = logging::init(&logging::LogOptions {
        console: true,
        crash_dir: Some(bluecaster_core::paths::crash_dir(&config)),
        ..Default::default()
    });
    cli::run(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn each_option_has_its_mode() {
        assert_eq!(mode(&args("--cli --hci-tcp 127.0.0.1:9510 --test-tone")), Mode::Cli);
        assert_eq!(mode(&args("--cli --help")), Mode::Cli);
        assert_eq!(mode(&args("--help")), Mode::Help);
        assert_eq!(mode(&args("--version")), Mode::Version);
        assert_eq!(mode(&args("--quit")), Mode::Quit);
        assert_eq!(mode(&args("--resync")), Mode::Resync);
        assert_eq!(mode(&[]), Mode::Resident);
        assert_eq!(mode(&args("--headless")), Mode::Resident);
        assert_eq!(mode(&args("--background --restarted")), Mode::Resident);
    }

    /// Neither starts a core that would keep running
    #[test]
    fn other_options_are_refused() {
        assert_eq!(mode(&args("--headless --service-data x")), Mode::Unavailable("--service-data"));
        assert_eq!(mode(&args("--agent")), Mode::Unavailable("--agent"));
        assert_eq!(mode(&args("-d 00:A2:D0:00:00:02")), Mode::Unknown("-d"));
        assert_eq!((run(&args("--agent")), run(&args("--test-tone"))), (2, 2));
    }
}
