//! The priority of the threads that carry audio. MMCSS is
//! Windows' own, so this does nothing. On macOS a device's audio comes on
//! Core Audio's thread, which is a real-time thread already.

/// Nothing to hold; the audio threads keep their normal priority
pub(crate) fn register_mmcss() -> Option<()> {
    None
}
