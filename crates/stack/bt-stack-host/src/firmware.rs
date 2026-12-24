//! Firmware for adapters that start without: which chip loader (bt-chips)
//! runs first, and why the last one failed

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bt_api::{FirmwareFailure, InitFailure};
use bt_chips::bringup::{ChipLoader, LoaderHook};
use bt_chips::{
    atheros, broadcom, driver_facts, driver_files, firmware_pick, intel, mediatek, qualcomm, realtek_btnic,
};
use bt_stack::{LoadFailure, LoaderSetup};

use crate::state::lock;

/// The loader an adapter's chip needs
#[derive(Clone)]
pub enum ChipFirmware {
    Intel,
    MediaTek,
    Qualcomm,
    /// Qualcomm Atheros AR30xx
    Atheros,
    /// A Realtek chip whose firmware is a file of Realtek's Windows driver
    /// (`realtek_btnic::adapter_chip`). The other Realtek chips have no
    /// loader here.
    RealtekDriver {
        chip: &'static str,
        file: &'static str,
    },
    /// The patch of Broadcom's Windows driver; `marks` remembers one that
    /// failed
    Broadcom {
        marks: Option<Arc<dyn broadcom::PatchMarks>>,
    },
}

/// The firmware an adapter gets before it is set up
pub struct Firmware {
    pub chip: ChipFirmware,
    /// The app's firmware folder
    pub dir: PathBuf,
    /// VID:PID of the adapter: its own driver packages' files come first
    pub adapter: Option<(u16, u16)>,
    /// Told of each step
    pub progress: Option<LoaderHook>,
}

static FAILURE: Mutex<Option<FirmwareFailure>> = Mutex::new(None);

/// Why the last loader failed, after [`InitFailure::FirmwareMissing`] or
/// [`InitFailure::FirmwareFailed`]
pub fn firmware_failure() -> Option<FirmwareFailure> {
    lock(&FAILURE).clone()
}

impl Firmware {
    /// The loader, made on the stack's thread
    fn loader(chip: ChipFirmware, dir: PathBuf, adapter: Option<(u16, u16)>) -> Box<dyn ChipLoader> {
        let files = |source| firmware_pick::reader(dir, adapter, source);
        match chip {
            ChipFirmware::Intel => Box::new(
                intel::Loader::new(files(intel::SOURCE))
                    .with_driver(Box::new(move |req| intel::driver::from_windows_driver_for(req, adapter))),
            ),
            ChipFirmware::MediaTek => Box::new(mediatek::Loader::new(files(mediatek::SOURCE))),
            ChipFirmware::Qualcomm => Box::new(qualcomm::Loader::new(files(qualcomm::SOURCE))),
            ChipFirmware::Atheros => Box::new(atheros::Loader::new(files(atheros::SOURCE))),
            ChipFirmware::RealtekDriver { chip, file } => {
                Box::new(realtek_btnic::Loader::new(files(realtek_btnic::SOURCE), chip, file))
            }
            ChipFirmware::Broadcom { marks } => {
                let loader = broadcom::Loader::new(files(broadcom::SOURCE));
                Box::new(match marks {
                    Some(marks) => loader.with_marks(marks, env!("CARGO_PKG_VERSION")),
                    None => loader,
                })
            }
        }
    }
}

/// What the stack is started with. Forgets what an earlier start read.
pub fn setup(firmware: Option<Firmware>) -> Option<LoaderSetup> {
    driver_files::reset_loaded();
    *lock(&FAILURE) = None;
    let Firmware { chip, dir, adapter, progress } = firmware?;
    Some(LoaderSetup { make: Box::new(move || Firmware::loader(chip, dir, adapter)), progress })
}

/// The loader failed (told in the log already)
pub fn failed(f: &LoadFailure, adapter: Option<(u16, u16)>) -> InitFailure {
    let loaded = driver_files::loaded_firmware();
    let (failure, mut why) = bt_config::loader_failure(f.vendor, &f.error, f.missing.clone(), &loaded, f.step);
    // Whether the vendor's driver is there: "install it" or "its version has
    // no firmware for this adapter"
    if let Some(FirmwareFailure::Missing { folder: false, driver_installed, .. }) = &mut why {
        *driver_installed = adapter.and_then(|(vid, pid)| driver_facts::vendor_driver_installed(vid, pid));
    }
    *lock(&FAILURE) = why;
    failure
}
