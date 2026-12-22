//! LE Audio (experimental): BAP unicast client (audio source to sink ASEs)
//! on the same BTstack session as A2DP, ported from v1's app/src/le_audio
//! (branch feat/le-audio, commit b819893; docs/le-audio-dev.md).
//!
//! Off unless [`crate::HostConfig::le_audio`] is Some: then none of this
//! runs and HCI init is that of a build without LE.
//!
//! Threads (v1's one rule): everything that touches BTstack, an
//! [`core::LeDevice`], the GATT client queue or the GATT server runs on the
//! BTstack thread, inside the LE core ([`core::LeCtx`]). The worker API is
//! the second `impl BtHost` in [`api`] (blocking calls with timeouts, for
//! core's LE session and the CLI). Module hooks run on the BTstack thread
//! ([`module::LeModule`]) except the worker / any-thread ones of
//! [`module::LeGroupHooks`].
//!
//! Files:
//! - [`api`]: the worker API on [`crate::BtHost`]
//! - [`module`]: the profile module traits
//! - [`core`]: the LE core on the BTstack thread: LE scan, connect, SM,
//!   RPA / identity merge, GATT cache, PACS / ASCS, stream start / stop,
//!   module dispatch (v1 le_audio_core.cpp)
//! - [`gatt_client`]: the per-connection GATT client queue
//! - [`gatt_server`]: the PC's GATT server (GAP, GATT with Service Changed
//!   and Database Hash, the modules' services)
//! - [`bap`]: PACS / ASCS client and the BAP unicast state machine
//! - [`broadcast`]: the broadcast source (Auracast, developer mode):
//!   advertising and the BIG
//! - [`iso_send`]: ISO SDU sending on HCI_EVENT_CIS/BIS_CAN_SEND_NOW
//! - [`iso_recv`]: ISO data of source ASEs (the headset microphone) into
//!   a lock-free ring for the decode thread
//! - [`modules`]: CSIP, VCP, MCP, CCP, TMAP / GMAP (registered in that
//!   order)

pub mod api;
pub mod bap;
pub mod broadcast;
pub mod core;
pub mod gatt_cache;
pub mod gatt_client;
pub mod gatt_server;
pub mod iso_recv;
pub mod iso_send;
pub mod module;
pub mod modules;

use std::path::PathBuf;

use le_audio::mcp_model::MediaBackend;

// The device types are bt-api's: what code above the stack programs against
pub use bt_api::le::{HearingAidAdvert, LeAddr, LeAdvertType, LeDeviceId, LeDeviceInfo, LeScanResult};

/// Turns LE Audio on for a BtHost ([`crate::HostConfig::le_audio`]): SM (LE
/// Secure Connections, Just Works, bonding), the GATT client, the PC's GATT
/// server and the profile modules are set up with the stack. Nothing is
/// advertised.
#[derive(Default)]
pub struct LeConfig {
    /// The LE bonds and GATT server CCC values, le_audio_bonds.tlv (None: a
    /// file in the temp folder)
    pub bonds_file: Option<PathBuf>,
    /// LE keys taken from Windows that wait for LE ([`crate::le_import`]),
    /// added once the bonds file is open
    pub imported_bonds_file: Option<PathBuf>,
    /// Folder of le_audio_csip.txt (CSIP sets); None: in memory only
    pub bond_dir: Option<PathBuf>,
    /// MCP: the Windows side of the media control server (core, win-sys).
    /// None: dry run (`--mcp-dry-run`, implied by `--hci-tcp`): a simulated
    /// player, commands only logged
    pub media: Option<Box<dyn MediaBackend>>,
    /// CCP: `--ccp-sim "<t>:<cmd>;..."` script
    pub ccp_sim: Option<String>,
    /// CCP: `--ccp-console`, simulation commands from stdin (CLI)
    pub ccp_console: bool,
}

/// What core's session wants of an LE Audio stream (core's
/// `StreamRequest::le`; `StreamRequest::device` is the first device)
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LeRequest {
    /// More devices of the group (`--le-device`, repeatable), addresses as
    /// [`crate::parse_addr`] returns them
    pub extra_devices: Vec<[u8; 6]>,
    /// Try only this preset (`--le-preset`, e.g. "48_2_2"); None: the
    /// default order
    pub preset: Option<String>,
    /// The profile's preset (the LC3 manual card): tried first, then the
    /// usual order; None: the usual order
    pub preferred_preset: Option<String>,
    /// The profile's preset of the headphones while the microphone runs:
    /// tried first, then the usual order; None: they follow the microphone
    pub preferred_call_preset: Option<String>,
    /// Request Game playback alongside the manually configured microphone.
    pub call_game: bool,
    /// The profile's microphone preset: tried first, then the usual order
    pub preferred_mic_preset: Option<String>,
    /// GMAP low-latency presets for a gaming headset (setting
    /// le_audio_low_latency, `--le-low-latency`)
    pub low_latency: bool,
    /// Broadcast instead (Auracast source, developer mode): no device;
    /// `preset` is a broadcast preset (`le_audio::broadcast::presets`)
    pub broadcast: Option<LeBroadcast>,
    /// Headset microphone: the conversational configuration (a source ASE
    /// sends the microphone; `--headset-mic`). With [`HeadsetMic::Auto`]
    /// the session starts without it and sets the stream up again with it
    /// while an app records (issue #86).
    ///
    /// [`HeadsetMic::Auto`]: crate::HeadsetMic::Auto
    pub headset_mic: crate::HeadsetMic,
    /// Where the microphone goes (the profile's `mic_device_id`,
    /// `--mic-output`): a path ending in ".wav" (a WAV file), else a render
    /// device's id or part of its name; None: the default output
    pub mic_output: Option<String>,
    /// The microphone's sampling rate chosen (Hz, `--mic-rate`); None:
    /// Auto. One the headphones do not allow falls back to Auto's.
    pub mic_rate: Option<u32>,
    /// The earbud whose microphone is used (the profile's `le_mic_side`)
    pub mic_side: le_audio::plan::MicSide,
}

pub use le_audio::broadcast::{BroadcastLatency, BroadcastLayout, SingleMode};

/// What a broadcast was asked for (`stream.start_broadcast`, `--auracast`)
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LeBroadcast {
    /// Broadcast Name
    pub name: String,
    /// Broadcast Code as typed; None or empty: open
    pub code: Option<String>,
    /// One mono BIS instead of left and right
    pub mono: bool,
    /// The channels and broadcasts (Mono when `mono`)
    pub layout: le_audio::broadcast::BroadcastLayout,
    /// A matrix layout's rear at another preset (same frame duration);
    /// None: the request's
    pub rear_preset: Option<String>,
    /// Presentation delay, transport latency and retransmissions
    pub latency: BroadcastLatency,
}

// The streams' types are bt-api's
pub use bt_api::broadcast::LeReconfigureError;
pub use bt_api::le_stream::{LeStreamRequest, LeStreamStarted, LeStreamStats, LeStreamStatus};
pub use media_queue::LeSduSink;
