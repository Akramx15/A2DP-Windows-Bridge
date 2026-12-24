//! Broadcasts: refused with a reason

use bt_api::{Auracast, LeReconfigureError, LeStreamStarted};
use le_audio::broadcast::{BroadcastConfig, BroadcastGroup};
use le_audio::plan::StreamPlan;
use le_audio::sdu_queue::SduSet;

use super::WHY;
use crate::StackHost;

impl Auracast for StackHost {
    fn le_start_broadcast(
        &self,
        _config: BroadcastConfig,
        _silence: &dyn Fn(&StreamPlan) -> SduSet,
    ) -> Result<LeStreamStarted, String> {
        Err(WHY.into())
    }

    fn le_reconfigure_broadcast(
        &self,
        _config: BroadcastConfig,
        _silence: &dyn Fn(&StreamPlan) -> SduSet,
    ) -> Result<LeStreamStarted, LeReconfigureError> {
        Err(LeReconfigureError::Refused(WHY.into()))
    }

    fn le_stop_broadcast(&self) {}

    fn le_broadcast_groups(&self) -> Vec<BroadcastGroup> {
        Vec::new()
    }

    fn le_broadcast_streaming(&self) -> bool {
        false
    }

    fn le_player_command(&self, _from: [u8; 6], _op: u8) -> bool {
        false
    }

    fn le_resume_receiver(&self, _from: [u8; 6]) -> bool {
        false
    }
}
