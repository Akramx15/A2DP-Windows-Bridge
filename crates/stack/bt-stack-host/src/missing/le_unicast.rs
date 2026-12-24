//! LE Audio streams: none can be started

use std::time::Duration;

use bt_api::{LeDeviceId, LeStreamRequest, LeStreamStarted, LeStreamStats, LeUnicast};
use le_audio::plan::StreamPlan;
use le_audio::sdu_queue::SduSet;

use super::WHY;
use crate::StackHost;

impl LeUnicast for StackHost {
    /// The controller's. The core looks for a device's LE Audio side only
    /// with them.
    fn le_iso_buffers(&self) -> (u16, u8) {
        let le = self.stack.controller().le.as_ref().filter(|_| self.le_audio);
        le.map_or((0, 0), |le| (le.iso_len, le.iso_packets))
    }

    fn le_start_stream(
        &self,
        _devices: Vec<LeDeviceId>,
        _request: LeStreamRequest,
        _silence: &dyn Fn(&StreamPlan) -> SduSet,
    ) -> Result<LeStreamStarted, String> {
        Err(WHY.into())
    }

    fn le_stop_stream(&self) {}

    fn le_stream_lost(&self) -> bool {
        false
    }

    fn le_duplex_failed(&self) -> bool {
        false
    }

    fn le_split_failed(&self) -> bool {
        false
    }

    fn le_short_frames_failed(&self) -> bool {
        false
    }

    fn le_stream_dropped(&self) -> Vec<LeDeviceId> {
        Vec::new()
    }

    fn le_set_members_missing(&self) -> u32 {
        0
    }

    fn le_set_member_wait(&self, _wait: Option<Duration>) {}

    fn le_supported_presets(&self) -> (Vec<String>, Vec<String>) {
        (Vec::new(), Vec::new())
    }

    fn le_stream_stats(&self) -> LeStreamStats {
        LeStreamStats::default()
    }

    fn le_set_low_latency(&self, _on: bool) {}
}
