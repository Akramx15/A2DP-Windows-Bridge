//! A2DP stream endpoints as raw codec information: what the stack hands up
//! from a device's capability discovery, and what it takes from above to
//! register its own endpoints and to configure a stream.
//!
//! The stack knows no codec. The code above (the core, with the codec
//! crates) defines the local endpoints ([`EndpointDef`]), reads the
//! device's endpoints ([`RawSep`], [`RemoteSeps`]) and builds the
//! SET_CONFIGURATION ([`SetConfiguration`]). The bytes are the A2DP media
//! codec information elements (A2DP 4.x: SBC 4 bytes, AAC 6, vendor
//! codecs their vendor and codec ID first). A stack that parses some
//! codecs itself rebuilds these bytes before it hands them up.
//!
//! [`CapsObserver`] is told of each endpoint as it is discovered, so the
//! log and early link requests keep their place in the discovery.

/// A local stream endpoint to register: one per codec family (SBC XQ
/// streams on SBC's), in the order given
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointDef {
    /// The caller's own name for the endpoint, which [`SetConfiguration`]
    /// and a sink's configuration refer to
    pub tag: u16,
    /// What the endpoint is called in the log
    pub label: &'static str,
    /// AVDTP media codec type (0x00 SBC, 0x02 AAC, 0xFF vendor)
    pub codec_type: u8,
    /// The capabilities offered
    pub caps: Vec<u8>,
    /// The endpoint's initial configuration (the real one comes with
    /// SET_CONFIGURATION); empty for a sink endpoint, which takes the
    /// source's
    pub config: Vec<u8>,
}

/// One codec capability of a device's audio sink endpoint, as discovered
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSep {
    pub seid: u8,
    /// AVDTP media codec type
    pub codec_type: u8,
    /// The media codec information as the stack has it. A stack may cut
    /// it short: BTstack keeps at most 30 bytes.
    pub info: Vec<u8>,
}

/// What a device's capability discovery found
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteSeps {
    /// The codec capabilities, in the order they arrived
    pub seps: Vec<RawSep>,
    /// Audio sink endpoints found, and how many of them were in use (their
    /// codecs are missing from `seps`)
    pub audio_sinks: u8,
    pub audio_sinks_in_use: u8,
}

/// A SET_CONFIGURATION from one of the local endpoints
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetConfiguration {
    /// The local endpoint ([`EndpointDef::tag`])
    pub tag: u16,
    /// What the stream is called in the log (the codec's name)
    pub label: &'static str,
    pub remote_seid: u8,
    /// AVDTP media codec type
    pub codec_type: u8,
    /// The media codec information to configure
    pub info: Vec<u8>,
}

/// What the code above makes of one discovered endpoint
/// ([`CapsObserver::sep`])
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SepHint {
    /// The stream may need the piconet clock: read it before the stream is
    /// set up
    pub wants_link_clock: bool,
    /// An info line for the log, written where the endpoint arrived
    pub log: Option<String>,
}

/// Told of the stream's capability discovery while it runs. Called on the
/// stack's thread: keep it short, and never wait in it.
pub trait CapsObserver: Send + Sync {
    /// A device's endpoint just arrived
    fn sep(&self, sep: &RawSep) -> SepHint;
    /// The discovery is complete: what the log line lists of it
    fn summary(&self, seps: &RemoteSeps) -> String;
    /// A further headphone's discovery is complete: what its log line says
    fn output_summary(&self, seps: &RemoteSeps) -> String;
}

/// A [`CapsObserver`] that makes nothing of the endpoints
#[derive(Debug, Clone, Copy, Default)]
pub struct NoObserver;

impl CapsObserver for NoObserver {
    fn sep(&self, _sep: &RawSep) -> SepHint {
        SepHint::default()
    }

    fn summary(&self, _seps: &RemoteSeps) -> String {
        String::new()
    }

    fn output_summary(&self, _seps: &RemoteSeps) -> String {
        String::new()
    }
}

/// What the stack's A2DP side takes from above when it starts
#[derive(Clone)]
pub struct A2dpSetup {
    /// The source endpoints, in slot order (at most 12)
    pub source: Vec<EndpointDef>,
    /// The A2DP sink tool's endpoints (developer mode), in slot order
    pub sink: Vec<EndpointDef>,
    pub observer: std::sync::Arc<dyn CapsObserver>,
}

impl Default for A2dpSetup {
    /// No endpoints: the stack offers no A2DP stream
    fn default() -> A2dpSetup {
        A2dpSetup { source: Vec::new(), sink: Vec::new(), observer: std::sync::Arc::new(NoObserver) }
    }
}

impl std::fmt::Debug for A2dpSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("A2dpSetup").field("source", &self.source).field("sink", &self.sink).finish_non_exhaustive()
    }
}
