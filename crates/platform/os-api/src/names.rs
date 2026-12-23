//! The computer's name and the user's languages

/// How this PC and its user's languages are called
pub trait Names: Send + Sync {
    /// The computer's name as Settings shows it under "Device name", in its
    /// own case; None if Windows gives none
    fn computer_name(&self) -> Option<String>;
    /// The language chosen in the installer ("ja", "zh-TW"); None without one
    fn setup_language(&self) -> Option<String>;
    /// The user's preferred display languages, first choice first, as BCP 47
    /// names ("ja-JP", "zh-Hant-TW"); empty if Windows gives none
    fn preferred_ui_languages(&self) -> Vec<String>;
}
