//! The device functions on macOS, through Core Audio (the `cpal` crate).
//!
//! A device's ID is its Core Audio UID: the string part of `cpal::DeviceId`,
//! without the host prefix its Display form adds. One device can play and
//! record; it is then in both lists, under the same ID.
//!
//! cpal only reads devices. Changing the default device and telling who
//! records return [`CaptureError::Unsupported`]. Nothing here opens a stream.

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{Device, DeviceDescription, DeviceType, Host, InterfaceType};

pub use crate::volume::EndpointVolume;
use crate::{CaptureError, DeviceInfo, EndpointRole, MixFormat};

/// The target of audio-capture's device log lines, which log filters match on
const LOG_TARGET: &str = "audio_capture::devices";

/// Start of the UID cpal gives the private device it records an output
/// through. This process sees that device while such a recording runs, but
/// nobody can choose it.
const CPAL_LOOPBACK_UID: &str = "com.cpal.LoopbackRecordAggregateDevice.";

/// Output devices, in Core Audio's order
pub fn render_devices() -> Result<Vec<DeviceInfo>, CaptureError> {
    let host = cpal::default_host();
    let default_id = host.default_output_device().and_then(|d| device_id(&d));
    let default_input = host.default_input_device().and_then(|d| device_id(&d));
    let mut out = Vec::new();
    for device in host.output_devices().map_err(|e| core_audio("listing the output devices", &e))? {
        let Some(mut info) = listed(&device, default_id.as_deref()) else { continue };
        // Only a loopback driver records what is played to it. The inputs of
        // a headset or an aggregate device are microphones.
        if device.description().is_ok_and(|d| is_loopback(&d)) && device.supports_input() {
            info.capture_name = Some(info.name.clone());
            info.capture_rate = device.default_input_config().ok().map(|c| c.sample_rate());
            info.capture_is_default = default_input.as_deref() == Some(info.id.as_str());
        }
        out.push(info);
    }
    tracing::debug!(target: LOG_TARGET, "audio devices: {} output devices", out.len());
    Ok(out)
}

/// Input devices, in Core Audio's order
pub fn capture_devices() -> Result<Vec<DeviceInfo>, CaptureError> {
    let host = cpal::default_host();
    let default_id = host.default_input_device().and_then(|d| device_id(&d));
    let out: Vec<DeviceInfo> = host
        .input_devices()
        .map_err(|e| core_audio("listing the input devices", &e))?
        .filter_map(|d| listed(&d, default_id.as_deref()))
        .collect();
    tracing::debug!(target: LOG_TARGET, "audio devices: {} input devices", out.len());
    Ok(out)
}

/// ID of the default output device, if there is one
pub fn default_render_device() -> Option<String> {
    device_id(&cpal::default_host().default_output_device()?)
}

/// Make `id` the default output device
pub fn set_default_render_device(id: &str) -> Result<(), CaptureError> {
    find(&cpal::default_host(), id)?;
    Err(CaptureError::Unsupported("switching the default output device"))
}

/// ID of the default input device, if there is one. macOS keeps one for
/// every role.
pub fn default_capture_device(_role: EndpointRole) -> Option<String> {
    device_id(&cpal::default_host().default_input_device()?)
}

/// The input side of the output device `id`: the same device, if it also
/// records
pub fn paired_capture_device(id: &str) -> Option<String> {
    find(&cpal::default_host(), id).ok()?.supports_input().then(|| id.to_owned())
}

/// Make `id` the default input device
pub fn set_default_capture_device(id: &str, _role: EndpointRole) -> Result<(), CaptureError> {
    find(&cpal::default_host(), id)?;
    Err(CaptureError::Unsupported("switching the default input device"))
}

/// Whether an application records from the input side of the output device
/// `id`. `Ok(None)`: the device has no input side
pub fn mic_capture_active(id: &str) -> Result<Option<bool>, CaptureError> {
    if !find(&cpal::default_host(), id)?.supports_input() {
        return Ok(None);
    }
    Err(CaptureError::Unsupported("telling who records"))
}

/// Who records from the input side of `id`, for the log. Always empty: cpal
/// cannot tell
pub fn mic_recorders(_id: &str) -> Vec<String> {
    Vec::new()
}

/// Sample rate of an output device (None = the default one); None if it
/// cannot be read
pub fn mix_rate(device_id: Option<&str>) -> Option<u32> {
    mix_format(device_id).map(|f| f.rate)
}

/// [`MixFormat`] of an output device (None = the default one); None if it
/// cannot be read
pub fn mix_format(device_id: Option<&str>) -> Option<MixFormat> {
    let host = cpal::default_host();
    let device = match device_id {
        Some(id) => find(&host, id).ok()?,
        None => host.default_output_device()?,
    };
    let config = device.default_output_config().ok()?;
    let format = MixFormat {
        rate: config.sample_rate(),
        channels: config.channels(),
        bits: u16::try_from(config.sample_format().bits_per_sample()).ok()?,
    };
    // A device without output streams has an empty format
    (format.rate > 0 && format.channels > 0).then_some(format)
}

/// The device's UID; None once it is gone
fn device_id(device: &Device) -> Option<String> {
    device.id().ok().map(|id| id.id().to_owned())
}

/// The device whose UID is `id`
fn find(host: &Host, id: &str) -> Result<Device, CaptureError> {
    host.devices()
        .map_err(|e| core_audio("listing the audio devices", &e))?
        .find(|d| d.id().is_ok_and(|known| known.id() == id))
        .ok_or_else(|| CaptureError::DeviceNotFound(id.to_owned()))
}

/// The list entry of a device, without its recording side. None for a device
/// that is gone and for cpal's own
fn listed(device: &Device, default_id: Option<&str>) -> Option<DeviceInfo> {
    let id = device_id(device).filter(|id| !id.is_empty() && !id.starts_with(CPAL_LOOPBACK_UID))?;
    let description = device.description().ok();
    Some(DeviceInfo {
        is_default: default_id == Some(id.as_str()),
        id,
        name: description.as_ref().map(|d| d.name().to_owned()).unwrap_or_default(),
        short_name: None,
        adapter_name: None,
        is_virtual: description.as_ref().is_some_and(is_virtual),
        is_display: description.as_ref().is_some_and(is_display),
        capture_name: None,
        capture_rate: None,
        capture_is_default: false,
    })
}

/// A device made by software: a loopback driver or an aggregate device
fn is_virtual(d: &DeviceDescription) -> bool {
    is_loopback(d) || d.interface_type() == InterfaceType::Aggregate
}

/// A driver without hardware, which records what is played to it. cpal 0.18
/// does not read the transport type on macOS, so it reports no device as one.
fn is_loopback(d: &DeviceDescription) -> bool {
    d.device_type() == DeviceType::Virtual || d.interface_type() == InterfaceType::Virtual
}

/// A monitor's or TV's audio. cpal 0.18 reports no device as one on macOS,
/// for the same reason as in [`is_loopback`].
fn is_display(d: &DeviceDescription) -> bool {
    matches!(d.interface_type(), InterfaceType::Hdmi | InterfaceType::DisplayPort)
}

fn core_audio(context: &'static str, e: &cpal::Error) -> CaptureError {
    CaptureError::Wasapi { context, message: e.to_string() }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use cpal::DeviceDescriptionBuilder;

    use super::*;

    const UNKNOWN: &str = "no such device";

    fn check_list(devices: &[DeviceInfo], default_id: Option<String>) {
        assert!(devices.iter().all(|d| !d.id.is_empty()));
        let ids: HashSet<&str> = devices.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids.len(), devices.len(), "an ID is listed twice");
        let marked: Vec<&str> = devices.iter().filter(|d| d.is_default).map(|d| d.id.as_str()).collect();
        assert_eq!(marked, default_id.as_deref().into_iter().collect::<Vec<_>>());
    }

    // A machine without audio devices passes these tests with empty lists

    #[test]
    fn output_list_is_consistent() {
        let devices = render_devices().unwrap();
        check_list(&devices, default_render_device());
        for d in &devices {
            assert_eq!(mix_rate(Some(&d.id)), mix_format(Some(&d.id)).map(|f| f.rate));
            assert!(matches!(set_default_render_device(&d.id), Err(CaptureError::Unsupported(_))));
        }
    }

    #[test]
    fn input_list_is_consistent() {
        let devices = capture_devices().unwrap();
        check_list(&devices, default_capture_device(EndpointRole::Console));
        for role in EndpointRole::ALL {
            assert_eq!(default_capture_device(role), default_capture_device(EndpointRole::Console));
        }
        for d in &devices {
            assert_eq!(paired_capture_device(&d.id).as_ref(), Some(&d.id));
            assert!(matches!(mic_capture_active(&d.id), Err(CaptureError::Unsupported(_))));
        }
    }

    #[test]
    fn default_format_is_the_default_devices() {
        let by_id = default_render_device().and_then(|id| mix_format(Some(&id)));
        assert_eq!(mix_format(None), by_id);
        assert_eq!(mix_rate(None), by_id.map(|f| f.rate));
    }

    #[test]
    fn unknown_ids_are_not_found() {
        for id in ["", UNKNOWN] {
            assert_eq!(mix_rate(Some(id)), None);
            assert_eq!(mix_format(Some(id)), None);
            assert_eq!(paired_capture_device(id), None);
            assert!(matches!(set_default_render_device(id), Err(CaptureError::DeviceNotFound(_))));
            assert!(matches!(
                set_default_capture_device(id, EndpointRole::Console),
                Err(CaptureError::DeviceNotFound(_))
            ));
            assert!(matches!(mic_capture_active(id), Err(CaptureError::DeviceNotFound(_))));
        }
    }

    #[test]
    fn kind_comes_from_the_connection_not_the_name() {
        let kind = |name: &str, interface: InterfaceType| {
            let d = DeviceDescriptionBuilder::new(name).interface_type(interface).build();
            (is_virtual(&d), is_loopback(&d), is_display(&d))
        };
        assert_eq!(kind("Speakers", InterfaceType::Virtual), (true, true, false));
        assert_eq!(kind("Speakers", InterfaceType::Aggregate), (true, false, false));
        assert_eq!(kind("Speakers", InterfaceType::Hdmi), (false, false, true));
        assert_eq!(kind("Speakers", InterfaceType::DisplayPort), (false, false, true));
        assert_eq!(kind("Virtual HDMI Cable", InterfaceType::Usb), (false, false, false));
        let by_type = DeviceDescriptionBuilder::new("Speakers").device_type(DeviceType::Virtual).build();
        assert!(is_virtual(&by_type) && is_loopback(&by_type));
    }
}
