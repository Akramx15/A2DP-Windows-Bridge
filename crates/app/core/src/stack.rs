//! The Bluetooth stack the core runs: the one place that names it. The rest
//! of the core keeps the stack as `Arc<dyn Host>` and calls bt-api's roles,
//! so another stack takes this one's place here (and in what
//! [`HostConfig`] is filled with: the adapter, its firmware and its keys).
//! The transport is given to the stack here too: the stack knows it only as
//! bt-hci's `TransportSource`, which another stack takes as well.
//!
//! BTstack runs on Windows only. Elsewhere there is no stack yet, so every
//! start fails here ([`no_stack`]) and the rest of the core sees an adapter
//! that did not start.

use std::sync::Arc;

use bt_api::{Host, InitFailure};
use bt_chips::probe::ProbeReport;
use bt_chips::script::Script;
#[cfg(windows)]
use bt_host::BtHost;
use bt_host::HostConfig;
use hci_transport::Transport;
use media_queue::LinkStats;

/// A stack to start and the transport it runs on
pub struct StackConfig {
    #[cfg_attr(not(windows), expect(dead_code, reason = "no stack takes it yet"))]
    pub host: HostConfig,
    pub transport: Transport,
}

/// What a start gives where no stack exists yet. bt-api has no failure of its
/// own for it, so the log says why.
#[cfg(not(windows))]
fn no_stack<T>() -> Result<T, InitFailure> {
    tracing::error!("no Bluetooth stack on this system yet ({})", std::env::consts::OS);
    Err(InitFailure::Failed)
}

/// Starts the stack and waits until HCI works
#[cfg(windows)]
pub fn start(config: StackConfig, stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    Ok(Arc::new(BtHost::start(config.host, Box::new(config.transport), stats)?))
}

#[cfg(not(windows))]
pub fn start(_config: StackConfig, _stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    no_stack()
}

/// The chip probe in place of a start (`BtHost::probe`)
#[cfg(windows)]
pub fn probe(config: StackConfig) -> Result<ProbeReport, InitFailure> {
    BtHost::probe(config.host, Box::new(config.transport))
}

#[cfg(not(windows))]
pub fn probe(_config: StackConfig) -> Result<ProbeReport, InitFailure> {
    no_stack()
}

/// A chip script in place of a start (`BtHost::run_script`)
#[cfg(windows)]
pub fn run_script(config: StackConfig, script: Script) -> Result<ProbeReport, InitFailure> {
    BtHost::run_script(config.host, Box::new(config.transport), script)
}

#[cfg(not(windows))]
pub fn run_script(_config: StackConfig, _script: Script) -> Result<ProbeReport, InitFailure> {
    no_stack()
}
