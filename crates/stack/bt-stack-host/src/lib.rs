//! BlueCaster's own Bluetooth stack as the core sees it: [`StackHost`] has
//! every role of `bt_api`, so it is a `bt_api::Host`.
//!
//! bt-stack runs the protocols and tells what happened. What to do about it
//! is decided here: how often to connect, when a link key is dropped and
//! when it comes back, what counts as a lost connection. The rules are
//! bt-host's, and so is the wording of the log lines the diagnostics read.
//!
//! The stack plays A2DP. Each role it has yet to learn is a file of its own
//! under [`missing`], with the answer the core takes as "not available":
//! such a file is replaced as a whole when the role is written.
//!
//! | File | What |
//! |:--|:--|
//! | `config.rs` | [`HostConfig`], what a stack is started from |
//! | `state.rs` | what is known of the links and the stream |
//! | `watcher.rs` | the stack's events: state, `HostEvent`s, log lines |
//! | `policy.rs` | connecting, trying again, reconnecting |
//! | `stream.rs` | role `A2dpSource` |
//! | `adapter.rs`, `links.rs`, `pairing.rs` | the roles of these names |
//! | `keys.rs` | the link keys, for the stack and for `Pairing` |
//! | `afh.rs` | the channels Bluetooth leaves to Wi-Fi |

#![forbid(unsafe_code)]

mod adapter;
mod afh;
mod config;
mod keys;
mod links;
mod missing;
mod pairing;
mod policy;
mod state;
mod stream;
#[cfg(test)]
mod tests;
mod watcher;

use std::sync::atomic::AtomicI32;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bt_api::{HostEvent, InitFailure};
use bt_hci::TransportSource;
use bt_stack::{Canceller, Fault, LocalEndpoint, Setup, Stack, StartError, Tuning};
use hid_types::HidCounters;
use media_queue::LinkStats;

pub use afh::{ChannelChoice, ChannelChooser};
pub use config::HostConfig;

use keys::Keys;
use state::{LastStream, Shared, lock};
use watcher::Watcher;

/// Audio (major 0x04), Hi-Fi audio device (minor 0x28), audio service
const CLASS_OF_DEVICE: u32 = 0x20_0428;
const PAGE_TIMEOUT: Duration = Duration::from_millis(20_480);

/// A running stack and everything the core asks of it
pub struct StackHost {
    stack: Arc<Stack>,
    canceller: Canceller,
    shared: Arc<Shared>,
    keys: Keys,
    a2dp: bt_api::A2dpSetup,
    stats: Arc<LinkStats>,
    events: Mutex<Option<Receiver<HostEvent>>>,
    /// What [`bt_api::A2dpSource::reconnect`] sets up again
    last: Mutex<Option<LastStream>>,
    afh: Option<afh::Worker>,
    /// The headphones' volume: unknown (-1) without AVRCP
    volume: Arc<AtomicI32>,
    hid_counters: Arc<HidCounters>,
}

fn tuning() -> Tuning {
    use bt_api::media_tuning as m;
    Tuning {
        controller_media_max: m::controller_media_max(),
        packet_dump: m::packet_dump(),
        media_flush_off: m::media_flush_off(),
    }
}

/// How long the controller keeps audio it could not send: 100 ms, or the
/// environment variable BLUECASTER_MEDIA_FLUSH_MS (up to 1279; 0: for ever)
fn media_flush() -> Option<Duration> {
    let set = std::env::var("BLUECASTER_MEDIA_FLUSH_MS").ok().and_then(|v| v.trim().parse::<u16>().ok());
    Some(set.map_or(100, |ms| ms.min(1279))).filter(|&ms| ms > 0).map(|ms| Duration::from_millis(ms.into()))
}

fn init_failure(e: &StartError) -> InitFailure {
    match e {
        StartError::Open(why) => {
            tracing::error!("could not open the Bluetooth adapter: {why}");
            InitFailure::Failed
        }
        StartError::Controller(Fault::NoAnswer) => {
            tracing::error!("HCI initialization failed: {e}");
            InitFailure::NoAnswer
        }
        StartError::Controller(Fault::StoppedAnswering) => {
            tracing::error!("HCI initialization timed out: {e}");
            InitFailure::Timeout
        }
        _ => {
            tracing::error!("HCI initialization failed: {e}");
            InitFailure::Failed
        }
    }
}

impl StackHost {
    /// Starts the stack on `transport` and waits until its controller is set
    /// up. `stats` is kept up to date from then on.
    pub fn start(
        config: HostConfig,
        transport: Box<dyn TransportSource>,
        stats: Arc<LinkStats>,
    ) -> Result<StackHost, InitFailure> {
        let started = Instant::now();
        tracing::info!("hci_init done, powering on");
        let HostConfig { local_name, link_key_file, media_payload_limit, capture, a2dp, channels } = config;
        let (events, events_out) = mpsc::channel();
        let shared = Arc::new(Shared::new(events, stats.clone()));
        let keys = Keys::new(link_key_file);
        let setup = Setup {
            config: bt_stack::Config {
                local_name,
                class_of_device: CLASS_OF_DEVICE,
                page_timeout: PAGE_TIMEOUT,
                pair_incoming: false,
                media_flush: media_flush(),
                endpoints: a2dp
                    .source
                    .iter()
                    .map(|e| LocalEndpoint { codec_type: e.codec_type, info: e.caps.clone() })
                    .collect(),
            },
            transport,
            capture,
            keys: Box::new(keys.clone()),
            stats: stats.clone(),
            observer: Box::new(Watcher::new(shared.clone(), keys.clone(), a2dp.observer.clone())),
            tuning,
        };
        let stack = Arc::new(Stack::start(setup).map_err(|e| init_failure(&e))?);
        shared.update(|s| s.ready = true);
        tracing::info!("HCI ready (took {} ms)", started.elapsed().as_millis());
        let host = StackHost {
            canceller: stack.canceller(),
            afh: channels.map(|c| afh::Worker::start(c, stack.clone(), stats.clone())),
            stack,
            shared,
            keys,
            a2dp,
            stats,
            events: Mutex::new(Some(events_out)),
            last: Mutex::new(None),
            volume: Arc::new(AtomicI32::new(-1)),
            hid_counters: Arc::default(),
        };
        bt_api::A2dpSource::set_media_payload_limit(&host, media_payload_limit);
        Ok(host)
    }

    fn stop(&self, lost: bool) {
        // Links that go down from here on were not lost
        self.shared.update(|s| s.leaving = true);
        if let Some(afh) = &self.afh {
            afh.stop();
        }
        self.stack.stop(lost);
        self.shared.update(|s| s.end_stream());
        *lock(&self.last) = None;
    }
}

impl Drop for StackHost {
    fn drop(&mut self) {
        self.stop(false);
    }
}
