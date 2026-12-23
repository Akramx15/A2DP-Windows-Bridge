//! Hearing aids: never ready, so the core does not look for any

use std::sync::Arc;
use std::time::Duration;

use bt_api::{Asha, AshaLink, HearingAidAdvert, LeAddr, LeDeviceId, LeLinkParams, LeScanResult};

use super::WHY;
use crate::StackHost;

impl Asha for StackHost {
    fn asha_ready(&self) -> bool {
        false
    }

    fn le_find_hearing_aid(
        &self,
        _addr: [u8; 6],
        _advert: Option<HearingAidAdvert>,
        _timeout: Duration,
    ) -> Option<LeScanResult> {
        None
    }

    fn le_connect_hearing_aid(
        &self,
        _addr: LeAddr,
        _name: &str,
        _timeout: Duration,
        _link: LeLinkParams,
    ) -> Result<LeDeviceId, (String, u8)> {
        Err((WHY.into(), 0))
    }

    fn asha_prepare_link(&self, _device: LeDeviceId) -> bool {
        false
    }

    fn asha_link_interval(&self, _device: LeDeviceId) -> Option<u16> {
        None
    }

    fn asha_volume_targets(&self, _targets: Vec<(LeDeviceId, u16)>, _volume: i8) {}

    fn asha_mute(&self, _muted: bool) {}

    fn asha_open(&self, _device: LeDeviceId, _psm: u16, _timeout: Duration) -> Result<Arc<dyn AshaLink>, String> {
        Err(WHY.into())
    }

    fn asha_close(&self, _link: &dyn AshaLink) {}
}
