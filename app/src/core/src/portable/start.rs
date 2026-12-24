//! The program's modes on other systems than Windows: the command line
//! (`--cli`) only so far. The resident process (tray, the window's start,
//! IPC) goes in here once it exists; the service, the session agent and the
//! input helper are Windows' own.

use std::io::Write as _;

use crate::{cli, logging};

/// The modes of windows/start.rs that a command may ask for by name
const WINDOWS_MODES: &[&str] = &[
    "--quit",
    "--resync",
    "--headless",
    "--agent",
    "--service",
    "--install-service",
    "--uninstall-service",
    "--service-setup",
    "--request",
    "--input-helper",
    "--hid-guard",
];

/// What the program does with its arguments
#[derive(Debug, PartialEq, Eq)]
enum Mode<'a> {
    Cli,
    Help,
    Version,
    /// A mode this system lacks, by its option
    Unavailable(&'a str),
    /// No mode asked for: the resident process on Windows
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
    } else {
        Mode::Resident
    }
}

/// Runs what `args` ask for; the exit code
pub fn run(args: &[String]) -> i32 {
    match mode(args) {
        Mode::Cli => run_cli(args),
        Mode::Help => cli::run(&["--help".to_string()]),
        Mode::Version => {
            let _ = writeln!(std::io::stdout(), "bluecaster-core {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Mode::Unavailable(option) => refuse(&format!("{option} is not available on this system yet.")),
        Mode::Resident => refuse(
            "BlueCaster runs only from the command line on this system so far. Start it with --cli, or use --help to see the options.",
        ),
    }
}

fn refuse(why: &str) -> i32 {
    let _ = writeln!(std::io::stderr(), "{why}");
    2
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
    fn only_the_command_line_runs() {
        assert_eq!(mode(&args("--cli --hci-tcp 127.0.0.1:9510 --test-tone")), Mode::Cli);
        assert_eq!(mode(&args("--cli --help")), Mode::Cli);
        assert_eq!(mode(&args("--help")), Mode::Help);
        assert_eq!(mode(&args("--version")), Mode::Version);
        assert_eq!(mode(&args("--headless --service-data x")), Mode::Unavailable("--headless"));
        assert_eq!(mode(&args("--quit")), Mode::Unavailable("--quit"));
        assert_eq!(mode(&[]), Mode::Resident);
        assert_eq!(mode(&args("--background")), Mode::Resident);
        assert_eq!((run(&args("--quit")), run(&[])), (2, 2));
    }
}
