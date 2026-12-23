//! The headset microphone: as a stack started without it

use bt_api::{HostError, Voice, VoiceRx, VoiceTx};

use crate::StackHost;

impl Voice for StackHost {
    fn voice_start(&self, _tx: Box<dyn VoiceTx>, _rx: Box<dyn VoiceRx>) -> Result<(), HostError> {
        Err(HostError::NotEnabled)
    }

    fn voice_codec(&self, _max: Option<u8>) {}

    fn voice_enabled(&self) -> bool {
        false
    }

    fn voice_check(&self) -> Result<(), HostError> {
        Err(HostError::NotEnabled)
    }

    fn voice_attach(&self, _tx: Box<dyn VoiceTx>, _rx: Box<dyn VoiceRx>) -> Result<(), HostError> {
        Err(HostError::NotEnabled)
    }

    fn voice_stop(&self) -> Result<(), HostError> {
        Err(HostError::NotEnabled)
    }
}
