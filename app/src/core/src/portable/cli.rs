//! The command line on other systems than Windows: the options that need
//! Windows are refused before anything starts ([`unavailable`]), so what
//! belongs to them here is never reached. The IPC of these systems goes in
//! here once there is one ([`serve_ipc`], [`pass_to_clients`]).

use std::sync::{Arc, Mutex};

use bluecaster_core::{Service, ServiceEvent};

use super::Args;

/// The transport's names in the output
pub const USB_TRANSPORT: &str = "USB";
pub const USB_DRIVER: &str = "USB";

/// What `--help` says about options this system lacks
pub const USAGE_NOTE: &str = "
Not available on this system yet: -l, --session-agent, --ipc, --hid-inject and
--hid-helper-record. Use -d to choose the device to stream to. --scan lists nearby devices.
";

/// The option of `a` this system cannot do
pub fn unavailable(a: &Args) -> Option<&'static str> {
    [
        (a.list, "-l"),
        (a.session_agent, "--session-agent"),
        (a.ipc, "--ipc"),
        (a.hid.helper_record, "--hid-helper-record"),
        (a.hci_socket.is_some() && !cfg!(target_os = "linux"), "--hci-socket"),
        // Over --hci-tcp the input is only counted, as on Windows
        (a.hid.inject && a.hci_tcp.is_none(), "--hid-inject"),
    ]
    .into_iter()
    .find_map(|(asked, option)| asked.then_some(option))
}

/// -l is refused before this
pub fn list_paired() -> i32 {
    2
}

/// Without -d: the system's paired devices are not read here
pub fn first_paired() -> Option<([u8; 6], String)> {
    eoutln!(
        "No device was given.\n\
         Use -d XX:XX:XX:XX:XX:XX to specify the device address.\n\
         Use --scan to list nearby devices."
    );
    None
}

pub fn use_session_agent() -> Result<(), String> {
    Err("--session-agent is not available on this system yet".into())
}

pub fn serve_ipc(_service: Arc<Service>, _sampler: bool) {}

/// Nobody listens: there is no IPC
pub fn pass_to_clients(_event: ServiceEvent) {}

pub fn record_input_helper(_service: &Service) -> Result<Arc<Mutex<Vec<String>>>, i32> {
    Err(2)
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::unavailable;

    fn refused(line: &str) -> Option<&'static str> {
        let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        unavailable(&parse(&args).unwrap())
    }

    #[test]
    fn options_that_need_windows_are_refused() {
        assert_eq!(refused("--cli -l"), Some("-l"));
        assert_eq!(refused("--cli -d 00:A2:D0:00:00:02 --ipc"), Some("--ipc"));
        assert_eq!(refused("--cli --test-tone --session-agent"), Some("--session-agent"));
        let inject = "--cli --hid-test 5 --hid-device 00:A2:D0:00:00:03 --hid-inject";
        assert_eq!(refused(inject), Some("--hid-inject"));
        assert_eq!(refused(&format!("{inject} --hci-tcp 127.0.0.1:9510")), None);
        assert_eq!(refused("--cli -d 00:A2:D0:00:00:02 --test-tone"), None);
        let linux_only = refused("--cli -d 00:A2:D0:00:00:02 --test-tone --hci-socket hci0");
        assert_eq!(linux_only, (!cfg!(target_os = "linux")).then_some("--hci-socket"));
    }
}
