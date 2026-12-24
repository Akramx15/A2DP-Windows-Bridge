//! The headset microphone, as far as it goes without headphones that have
//! one: bt-engine's tests and the emulator have those

use bt_api::voice::{NO_SCO_PATH, VoiceRx, VoiceTx};
use bt_api::{HostError, Voice};

use super::*;

struct Silence;

impl VoiceTx for Silence {
    fn fill(&mut self, out: &mut [u8]) {
        out.fill(0);
    }
}

impl VoiceRx for Silence {
    fn packet(&mut self, _: &[u8], _: u8) {}
}

fn start_voice(voice: bool, sco: bool) -> (Fake, StackHost) {
    let fake = Fake::new(Behaviour { sco, ..paired() });
    let host = try_start(&fake, HostConfig { voice, ..config() }).unwrap();
    (fake, host)
}

#[test]
fn every_call_says_why_there_is_no_voice_link() {
    for (voice, sco, why) in [
        (false, true, HostError::NotEnabled),
        (true, false, HostError::Refused(NO_SCO_PATH)),
        (true, true, HostError::NotConnected),
    ] {
        let (_fake, host) = start_voice(voice, sco);
        host.voice_codec(Some(2));
        assert_eq!((host.voice_enabled(), host.voice_check()), (voice, Err(why)));
        assert_eq!(host.voice_start(Box::new(Silence), Box::new(Silence)), Err(why));
        let none_open = if voice { HostError::NotConnected } else { why };
        assert_eq!(host.voice_attach(Box::new(Silence), Box::new(Silence)), Err(none_open));
        assert_eq!(host.voice_stop(), if voice { Ok(()) } else { Err(why) });
    }
}
