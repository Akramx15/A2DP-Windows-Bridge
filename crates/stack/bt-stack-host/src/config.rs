//! What a stack is started from

use std::path::PathBuf;

use bt_api::A2dpSetup;
use bt_hci::capture::HciCapture;
use bt_stack::ThreadPriority;

use crate::ChannelChooser;

/// What [`crate::StackHost::start`] takes beside the transport. Names no
/// other stack; where each field of `bt_config::HostConfig` goes (the core's
/// stack.rs does it):
///
/// | bt-config | here |
/// |:--|:--|
/// | `local_name`, `link_key_file`, `media_payload_limit`, `capture`, `a2dp` | the same |
/// | `afh` (`AfhSource`) | `channels`: a closure over its `classify`, with an empty controller history (this stack does not read the controller's map) |
/// | `battery`, `voice`, `le_audio`, `le_keys`, `asha`, `hid` | none: these roles answer "not available" |
/// | `realtek_*`, `intel_loader`, `mediatek_loader`, `qualcomm_loader`, `atheros_loader`, `broadcom_*`, `firmware_dir`, `firmware_adapter`, `on_loader` | none: this stack downloads no firmware. An adapter one of these is set for must stay with bt-host. |
pub struct HostConfig {
    /// The adapter's Bluetooth name, as headphones show it
    pub local_name: String,
    /// The link keys of all adapters; each adapter's own go into a file
    /// beside it. None: kept in memory only.
    pub link_key_file: Option<PathBuf>,
    /// Upper limit of the media payload (clamped)
    pub media_payload_limit: u16,
    pub capture: HciCapture,
    /// The A2DP endpoints, and what is told of a device's
    pub a2dp: A2dpSetup,
    /// Which channels Bluetooth leaves to Wi-Fi. None: the controller
    /// decides alone.
    pub channels: Option<Box<dyn ChannelChooser>>,
    /// Raises the priority of the stack's thread
    pub thread_priority: Option<ThreadPriority>,
}

impl HostConfig {
    pub fn new(a2dp: A2dpSetup) -> HostConfig {
        HostConfig {
            local_name: "BlueCaster".into(),
            link_key_file: None,
            media_payload_limit: media_queue::media::MEDIA_PAYLOAD_LIMIT_DEFAULT,
            capture: HciCapture::new(),
            a2dp,
            channels: None,
            thread_priority: None,
        }
    }
}
