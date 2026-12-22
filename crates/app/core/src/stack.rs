//! The Bluetooth stack the core runs: the one place that names it. The rest
//! of the core keeps the stack as `Arc<dyn Host>` and calls bt-api's roles,
//! so another stack takes this one's place here (and in what
//! [`HostConfig`] is filled with: the adapter, its firmware and its keys).

use std::sync::Arc;

use bt_api::{Host, InitFailure};
use bt_chips::probe::ProbeReport;
use bt_chips::script::Script;
use bt_host::{BtHost, HostConfig};
use media_queue::LinkStats;

/// Starts the stack and waits until HCI works
pub fn start(config: HostConfig, stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    Ok(Arc::new(BtHost::start(config, stats)?))
}

/// The chip probe in place of a start ([`BtHost::probe`])
pub fn probe(config: HostConfig) -> Result<ProbeReport, InitFailure> {
    BtHost::probe(config)
}

/// A chip script in place of a start ([`BtHost::run_script`])
pub fn run_script(config: HostConfig, script: Script) -> Result<ProbeReport, InitFailure> {
    BtHost::run_script(config, script)
}
