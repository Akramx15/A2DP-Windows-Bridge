//! The speaker: an ACX render circuit with one pin apps stream to and one
//! bridge pin that stands for the speaker itself.
//!
//! No volume or mute element yet: without them Windows scales the samples
//! itself (docs/virtual-audio-driver-dev.md, "Bit-perfect audio").

use core::mem::size_of_val;
use core::ptr::null_mut;

use wdk_sys::{GUID, NTSTATUS, STATUS_INSUFFICIENT_RESOURCES, STATUS_NOT_SUPPORTED, UNICODE_STRING, WDFDEVICE};

use crate::acx::{
    _ACX_CIRCUIT_TYPE, _ACX_PIN_COMMUNICATION, _ACX_PIN_TYPE, ACX_PIN_CALLBACKS, ACX_PIN_CONFIG, ACXCIRCUIT,
    ACXDATAFORMAT, ACXOBJECTBAG, ACXPIN, PACXCIRCUIT_INIT, PACXSTREAM_INIT, acx_call, data_format_config, pin_config,
};
use crate::format::{self, KSCATEGORY_AUDIO, KSNODETYPE_SPEAKER};
use crate::stream;
use crate::wdf::{attributes_parent, check, status, utf16};

/// Identifies the circuit among all circuits of all drivers:
/// {5F3C1B0E-7D0A-4B52-9C55-3E1D6A8F2B71}
static COMPONENT_ID: GUID =
    GUID { Data1: 0x5F3C_1B0E, Data2: 0x7D0A, Data3: 0x4B52, Data4: [0x9C, 0x55, 0x3E, 0x1D, 0x6A, 0x8F, 0x2B, 0x71] };

/// "Speaker0", the reference string of the speaker's interfaces in
/// bluecasteraudio.inx
static NAME: [u16; 8] = utf16(b"Speaker0");

/// Creates the circuit; WDF deletes it with the device.
///
/// # Safety
/// `device` is live and initialised for ACX, at PASSIVE_LEVEL.
pub unsafe fn create(device: WDFDEVICE) -> Result<ACXCIRCUIT, NTSTATUS> {
    // SAFETY: guaranteed by the caller.
    let mut init: PACXCIRCUIT_INIT = unsafe { acx_call!(AcxCircuitInitAllocate(device)) };
    if init.is_null() {
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    // SAFETY: init was allocated above and is not used after this.
    let created = unsafe { create_circuit(device, &mut init) };
    if created.is_err() && !init.is_null() {
        // SAFETY: AcxCircuitCreate clears init when it takes it over, so
        // this one is still the driver's.
        unsafe { acx_call!(AcxCircuitInitFree(init)) };
    }
    let circuit = created?;
    // SAFETY: the circuit was just created and is not published yet.
    unsafe { add_pins(device, circuit)? };
    Ok(circuit)
}

/// # Safety
/// As [`create`]; `init` points at a circuit init structure the driver owns.
unsafe fn create_circuit(device: WDFDEVICE, init: &mut PACXCIRCUIT_INIT) -> Result<ACXCIRCUIT, NTSTATUS> {
    let bytes = size_of_val(&NAME) as u16;
    let name = UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: NAME.as_ptr().cast_mut() };
    // SAFETY: init is valid; ACX copies the name and the GUID.
    unsafe {
        acx_call!(AcxCircuitInitSetComponentId(*init, &COMPONENT_ID));
        check(acx_call!(AcxCircuitInitAssignName(*init, &name)))?;
        acx_call!(AcxCircuitInitSetCircuitType(*init, _ACX_CIRCUIT_TYPE::AcxCircuitTypeRender));
        check(acx_call!(AcxCircuitInitAssignAcxCreateStreamCallback(*init, Some(evt_create_stream))))?;
    }
    let mut attributes = attributes_parent(device.cast());
    let mut circuit: ACXCIRCUIT = null_mut();
    // SAFETY: all pointers are valid for the call.
    check(unsafe { acx_call!(AcxCircuitCreate(device, &mut attributes, init, &mut circuit)) })?;
    Ok(circuit)
}

/// # Safety
/// `circuit` belongs to `device` and has no pins yet, at PASSIVE_LEVEL.
unsafe fn add_pins(device: WDFDEVICE, circuit: ACXCIRCUIT) -> Result<(), NTSTATUS> {
    let mut callbacks =
        ACX_PIN_CALLBACKS { EvtAcxPinSetDataFormat: Some(evt_set_data_format), ..ACX_PIN_CALLBACKS::init() };
    let mut host =
        pin_config(_ACX_PIN_TYPE::AcxPinTypeSink, _ACX_PIN_COMMUNICATION::AcxPinCommunicationSink, &KSCATEGORY_AUDIO);
    host.PinCallbacks = &mut callbacks;
    let mut bridge = pin_config(
        _ACX_PIN_TYPE::AcxPinTypeSource,
        _ACX_PIN_COMMUNICATION::AcxPinCommunicationNone,
        &KSNODETYPE_SPEAKER,
    );

    // SAFETY: the circuit is live; ACX copies the configurations.
    let mut pins = unsafe { [create_pin(circuit, &mut host)?, create_pin(circuit, &mut bridge)?] };
    // SAFETY: the host pin was created above.
    unsafe { add_formats(device, circuit, pins[0])? };
    // SAFETY: both pins belong to this circuit.
    check(unsafe { acx_call!(AcxCircuitAddPins(circuit, pins.as_mut_ptr(), pins.len() as u32)) })
}

/// # Safety
/// `circuit` is live, at PASSIVE_LEVEL.
unsafe fn create_pin(circuit: ACXCIRCUIT, config: &mut ACX_PIN_CONFIG) -> Result<ACXPIN, NTSTATUS> {
    let mut attributes = attributes_parent(circuit.cast());
    let mut pin: ACXPIN = null_mut();
    // SAFETY: all pointers are valid for the call.
    check(unsafe { acx_call!(AcxPinCreate(circuit, &mut attributes, config, &mut pin)) })?;
    Ok(pin)
}

/// Offers the speaker's formats in raw mode only: with no other mode, there
/// is nothing Windows could attach an effect to.
///
/// # Safety
/// `pin` belongs to `circuit`, which belongs to `device`, at PASSIVE_LEVEL.
unsafe fn add_formats(device: WDFDEVICE, circuit: ACXCIRCUIT, pin: ACXPIN) -> Result<(), NTSTATUS> {
    // SAFETY: the pin is live; ACX creates the raw list with it.
    let list = unsafe { acx_call!(AcxPinGetRawDataFormatList(pin)) };
    if list.is_null() {
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    for (i, format) in format::SPEAKER.iter().enumerate() {
        let mut config = data_format_config(format);
        let mut attributes = attributes_parent(circuit.cast());
        let mut data_format: ACXDATAFORMAT = null_mut();
        // SAFETY: all pointers are valid for the calls, and both objects are
        // live. Assigning the default adds it to the list.
        unsafe {
            check(acx_call!(AcxDataFormatCreate(device, &mut attributes, &mut config, &mut data_format)))?;
            check(if i == 0 {
                acx_call!(AcxDataFormatListAssignDefaultDataFormat(list, data_format))
            } else {
                acx_call!(AcxDataFormatListAddDataFormat(list, data_format))
            })?;
        }
    }
    Ok(())
}

/// Every stream brings its own format, so there is nothing to switch
unsafe extern "C" fn evt_set_data_format(_pin: ACXPIN, _format: ACXDATAFORMAT) -> NTSTATUS {
    STATUS_NOT_SUPPORTED
}

unsafe extern "C" fn evt_create_stream(
    device: WDFDEVICE,
    circuit: ACXCIRCUIT,
    _pin: ACXPIN,
    init: PACXSTREAM_INIT,
    format: ACXDATAFORMAT,
    _mode: *const GUID,
    _arguments: ACXOBJECTBAG,
) -> NTSTATUS {
    // SAFETY: ACX calls this at PASSIVE_LEVEL with live objects. Only the
    // host pin takes streams, and only in the format it offers.
    status(unsafe { stream::create(device, circuit, init, format) })
}
