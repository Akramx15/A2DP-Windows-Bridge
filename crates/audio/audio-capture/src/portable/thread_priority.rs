//! The priority of the threads that carry audio. MMCSS is
//! Windows' own, so this does nothing.

/// Nothing to hold; the audio threads keep their normal priority
pub fn register_mmcss() -> Option<()> {
    None
}
