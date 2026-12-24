//! Volume and buttons: the volume stays unknown, as with headphones that
//! have no absolute volume

use bt_api::{Avrcp, VolumeWatch};

use super::missing;
use crate::StackHost;

impl Avrcp for StackHost {
    fn remote_volume(&self) -> Option<u8> {
        None
    }

    fn volume_watch(&self) -> VolumeWatch {
        VolumeWatch::new(self.volume.clone())
    }

    fn request_volume(&self, _volume: u8) {
        missing("headphone volume");
    }

    fn set_restore_volume(&self, _volume: Option<u8>) {}

    fn set_media_keys(&self, _enabled: bool) {}
}
