//! What a capture backend (the `loopback` module of each system) opens.

/// What to capture from
#[derive(Clone, Debug)]
pub(crate) enum Target {
    /// Loopback of a render endpoint; None = the default one (Console role)
    Device(Option<String>),
    /// Process loopback of this process and its children
    Process(u32),
    /// A capture endpoint (microphone, line in), recorded as it is
    Input(String),
}
