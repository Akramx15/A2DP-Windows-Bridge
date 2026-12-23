//! What the device functions tell about a device, on every system.

/// An active render endpoint
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceInfo {
    /// WASAPI endpoint ID (IMMDevice::GetId)
    pub id: String,
    /// Friendly name, e.g. "Speakers (Realtek(R) Audio)"
    pub name: String,
    /// The endpoint's own name without the adapter's, e.g. "Speakers"
    /// (PKEY_Device_DeviceDesc); None when Windows has none
    pub short_name: Option<String>,
    /// The adapter's name, e.g. "VB-Audio Hi-Fi Cable"
    /// (PKEY_DeviceInterface_FriendlyName); None when Windows has none
    pub adapter_name: Option<String>,
    /// The default output device (Console role)
    pub is_default: bool,
    /// Looks like a virtual device (VB-Cable, VoiceMeeter, ...): v1's
    /// heuristic, used to suggest devices for virtual device mode
    pub is_virtual: bool,
    /// A monitor's or TV's audio (HDMI, DisplayPort)
    pub is_display: bool,
    /// The capture endpoint paired with a virtual device ("CABLE Output"
    /// for a cable's "CABLE Input"), by name: where apps record what is
    /// rendered to it. None for other devices
    pub capture_name: Option<String>,
    /// The sample rate Windows runs that recording side at
    pub capture_rate: Option<u32>,
    /// That recording side is Windows' default input (Console role)
    pub capture_is_default: bool,
}

/// A render device's shared-mode format, for the profile editor's "capture
/// device" line and its warning when a profile asks for another rate or bit
/// depth (v1 capture.device_format)
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MixFormat {
    /// The mix rate: what a loopback capture delivers without resampling
    pub rate: u32,
    pub channels: u16,
    /// Valid bits per sample of the format chosen in Windows' Sound
    /// settings (PKEY_AudioEngine_DeviceFormat, as v1 showed), else of the
    /// mix format (32: the engine mixes in float)
    pub bits: u16,
}

/// A role a default device is kept for: the variants of Windows' type
/// (`win_sys::audio_policy::EndpointRole`, re-exported there), so callers
/// are the same on every system
#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndpointRole {
    Console,
    Multimedia,
    /// What call apps (Teams, Discord, ...) use by default
    Communications,
}

#[cfg(not(windows))]
impl EndpointRole {
    pub const ALL: [EndpointRole; 3] = [EndpointRole::Console, EndpointRole::Multimedia, EndpointRole::Communications];
}

/// Whether a device's name says that it is a virtual one: the name patterns
/// of v1's heuristic
pub(crate) fn is_virtual_name(name: &str) -> bool {
    const PATTERNS: [&str; 8] = [
        "cable",         // VB-Cable
        "voicemeeter",   // VoiceMeeter
        "virtual audio", // generic
        "sar",           // Synchronous Audio Router
        "blackhole",     // BlackHole
        "stereo mix",    // Stereo Mix
        "what u hear",   // Creative
        "vbvmvaio",      // VoiceMeeter driver name
    ];
    let lower = name.to_lowercase();
    PATTERNS.iter().any(|p| lower.contains(p))
}

#[cfg(test)]
mod tests {
    use super::is_virtual_name;

    #[test]
    fn virtual_devices_are_known_by_name() {
        assert!(is_virtual_name("BlackHole 2ch"));
        assert!(is_virtual_name("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(!is_virtual_name("MacBook Pro Speakers"));
        assert!(!is_virtual_name("Headphones (WH-1000XM4)"));
    }
}
