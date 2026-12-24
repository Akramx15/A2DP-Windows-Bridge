//! The driver's private device: the handshake, and a thread that keeps reads
//! pending the way the app will.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use audio_driver_proto::{INTERFACE_GUID, MAX_READ, PacketHeader, VersionInfo, ioctl};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::core::{GUID, HRESULT, PCWSTR, Result};

use crate::wasapi::now;

const ERROR_IO_PENDING: HRESULT = HRESULT::from_win32(997);

/// A completed read
pub struct Packet {
    pub header: PacketHeader,
    pub audio: Vec<u8>,
    /// When the reading thread got it (100 ns units)
    pub arrived: u64,
}

pub struct Device(HANDLE);

// SAFETY: a file handle may be used from any thread.
unsafe impl Send for Device {}
// SAFETY: as above.
unsafe impl Sync for Device {}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: opened by open(), closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn path() -> std::result::Result<Vec<u16>, String> {
    let (a, b, c, d) = INTERFACE_GUID;
    let guid = GUID::from_values(a, b, c, d);
    let mut length = 0;
    // SAFETY: the GUID and the length are valid for the call.
    let answer = unsafe {
        CM_Get_Device_Interface_List_SizeW(&mut length, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT)
    };
    let mut list = vec![0; length as usize];
    // SAFETY: the list has the length Windows asked for.
    let answer = if answer == CR_SUCCESS {
        unsafe { CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut list, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) }
    } else {
        answer
    };
    // The first path; the list ends with an empty one
    if answer != CR_SUCCESS || list.first().is_none_or(|&c| c == 0) {
        return Err(format!("the driver's private device is not there ({})", answer.0));
    }
    Ok(list)
}

impl Device {
    /// Opens the device and checks the protocol
    pub fn open() -> std::result::Result<Self, String> {
        let path = path()?;
        // SAFETY: the path ends with a zero.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        };
        let device = Self(handle.map_err(|e| format!("opening the private device: {e}"))?);
        let mut answer = [0; VersionInfo::SIZE];
        let length = device.call(ioctl::GET_VERSION, &mut answer).map_err(|e| format!("GET_VERSION: {e}"))?;
        let version = VersionInfo::decode(&answer[..length]).ok_or("GET_VERSION: wrong length")?;
        version.compatible().map_err(|e| e.to_string())?;
        Ok(device)
    }

    /// One request, waited for
    pub fn call(&self, code: u32, output: &mut [u8]) -> Result<usize> {
        let mut slot = Slot::new()?;
        // SAFETY: the slot and the buffer live until finish() returns.
        unsafe {
            slot.start(self, code, output.as_mut_ptr(), output.len())?;
            slot.finish(self)
        }
    }
}

/// One overlapped request at a time
struct Slot(Box<OVERLAPPED>);

impl Slot {
    fn new() -> Result<Self> {
        // SAFETY: plain call.
        let event = unsafe { CreateEventW(None, true, false, None)? };
        Ok(Self(Box::new(OVERLAPPED { hEvent: event, ..Default::default() })))
    }

    /// # Safety
    /// The slot and the buffer stay in place until finish() returns.
    unsafe fn start(&mut self, device: &Device, code: u32, buffer: *mut u8, length: usize) -> Result<()> {
        // SAFETY: guaranteed by the caller.
        let sent = unsafe {
            DeviceIoControl(device.0, code, None, 0, Some(buffer.cast()), length as u32, None, Some(&raw mut *self.0))
        };
        match sent {
            Err(e) if e.code() != ERROR_IO_PENDING => Err(e),
            _ => Ok(()),
        }
    }

    /// Waits for the request and returns how many bytes it returned
    fn finish(&self, device: &Device) -> Result<usize> {
        let mut bytes = 0;
        // SAFETY: start() used this structure.
        unsafe { GetOverlappedResult(device.0, &raw const *self.0, &mut bytes, true)? };
        Ok(bytes as usize)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        // SAFETY: created by new(), closed once.
        let _ = unsafe { CloseHandle(self.0.hEvent) };
    }
}

/// Keeps reads pending until it is stopped
pub struct Recorder {
    device: Arc<Device>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<std::result::Result<Vec<Packet>, String>>,
}

impl Recorder {
    pub fn start(pending: usize) -> std::result::Result<Self, String> {
        let device = Arc::new(Device::open()?);
        let stop = Arc::new(AtomicBool::new(false));
        let (on_device, on_stop) = (device.clone(), stop.clone());
        let thread = std::thread::spawn(move || record(&on_device, &on_stop, pending));
        // The first reads are pending before anything plays
        std::thread::sleep(std::time::Duration::from_millis(50));
        Ok(Self { device, stop, thread })
    }

    pub fn finish(self) -> std::result::Result<Vec<Packet>, String> {
        self.stop.store(true, Ordering::Release);
        // SAFETY: cancels this process's requests on the handle.
        let _ = unsafe { CancelIoEx(self.device.0, None) };
        self.thread.join().map_err(|_| "the reading thread panicked")?
    }
}

fn record(device: &Device, stop: &AtomicBool, pending: usize) -> std::result::Result<Vec<Packet>, String> {
    // SAFETY: plain call on this thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) }.map_err(|e| e.to_string())?;
    let mut slots = Vec::new();
    for _ in 0..pending {
        slots.push((Slot::new().map_err(|e| e.to_string())?, vec![0; MAX_READ]));
    }
    let mut packets = Vec::new();
    let mut result = Ok(());
    let mut started = 0;
    for (slot, buffer) in &mut slots {
        // SAFETY: the slots outlive the requests: every started one is
        // finished below, and nothing moves the buffers' memory.
        match unsafe { slot.start(device, ioctl::READ, buffer.as_mut_ptr(), buffer.len()) } {
            Ok(()) => started += 1,
            Err(e) => {
                result = Err(format!("READ: {e}"));
                break;
            }
        }
    }
    let mut running = result.is_ok();
    let mut open = started;
    let mut at = 0;
    while open > 0 {
        let (slot, buffer) = &mut slots[at];
        at = (at + 1) % started;
        let read = slot.finish(device);
        let arrived = now();
        open -= 1;
        if running {
            match read {
                Ok(length) => match PacketHeader::split(&buffer[..length]) {
                    Some((header, audio)) => packets.push(Packet { header, audio: audio.to_vec(), arrived }),
                    None => result = Err("a read with a header that makes no sense".into()),
                },
                Err(_) if stop.load(Ordering::Acquire) => {}
                Err(e) => result = Err(format!("READ: {e}")),
            }
        }
        if stop.load(Ordering::Acquire) || result.is_err() {
            if running {
                running = false;
                // SAFETY: cancels the reads that are still pending.
                let _ = unsafe { CancelIoEx(device.0, None) };
            }
            continue;
        }
        // SAFETY: as above.
        match unsafe { slot.start(device, ioctl::READ, buffer.as_mut_ptr(), buffer.len()) } {
            Ok(()) => open += 1,
            Err(e) => result = Err(format!("READ: {e}")),
        }
    }
    result.map(|()| packets)
}
