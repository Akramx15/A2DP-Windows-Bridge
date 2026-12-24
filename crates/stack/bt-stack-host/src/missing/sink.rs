//! The PC as a Bluetooth speaker: does not turn on

use std::sync::Arc;

use bt_api::{SinkSetup, SinkShared, SinkTool};

use super::WHY;
use crate::StackHost;

impl SinkTool for StackHost {
    fn sink_enable(&self, _setup: SinkSetup) -> Option<Arc<SinkShared>> {
        tracing::warn!("the A2DP sink tool: {WHY}");
        None
    }

    fn sink_disable(&self) {}
}
