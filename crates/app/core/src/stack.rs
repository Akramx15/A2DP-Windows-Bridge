//! The Bluetooth stack the core runs: the one place that names it. The rest
//! of the core keeps the stack as `Arc<dyn Host>` and calls bt-api's roles,
//! so another stack takes this one's place here (and in what
//! [`HostConfig`] is filled with: the adapter, its firmware and its keys).
//! The transport is given to the stack here too: the stack knows it only as
//! bt-hci's `TransportSource`, which another stack takes as well.

use std::sync::Arc;

use bt_api::{Host, InitFailure};
use bt_chips::probe::ProbeReport;
use bt_chips::script::Script;
use bt_host::{BtHost, HostConfig};
use hci_transport::Transport;
use media_queue::LinkStats;

/// A stack to start and the transport it runs on
pub struct StackConfig {
    pub host: HostConfig,
    pub transport: Transport,
}

/// Starts the stack and waits until HCI works
pub fn start(config: StackConfig, stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    Ok(Arc::new(BtHost::start(config.host, Box::new(config.transport), stats)?))
}

/// The chip probe in place of a start ([`BtHost::probe`])
pub fn probe(config: StackConfig) -> Result<ProbeReport, InitFailure> {
    BtHost::probe(config.host, Box::new(config.transport))
}

/// A chip script in place of a start ([`BtHost::run_script`])
pub fn run_script(config: StackConfig, script: Script) -> Result<ProbeReport, InitFailure> {
    BtHost::run_script(config.host, Box::new(config.transport), script)
}
