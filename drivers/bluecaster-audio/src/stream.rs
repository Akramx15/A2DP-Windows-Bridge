//! A render stream: the buffer Windows writes, the state callbacks, and the
//! timer that plays the role of the hardware interrupt.
//!
//! The stream hands every packet to the app as soon as Windows has written
//! it ([`evt_set_render_packet`]); no real speaker has to play it first.
//! Timer-driven streams have one packet and do not announce what they write.
//! There the stream reads a little ahead of the playing position, as a sound
//! card would ([`StreamContext::follow`]).

use core::cell::UnsafeCell;
use core::mem::{size_of, zeroed};
use core::ptr::{null, null_mut};

use audio_driver_proto::{FLAG_END, FLAG_PROTECTED, Format, PacketHeader, check};
use packet_clock::{PacketClock, PacketWrite, check_write};
use wdk_sys::ntddk::{
    ExAllocatePool2, ExFreePoolWithTag, IoAllocateMdl, IoFreeMdl, KeQueryPerformanceCounter, MmBuildMdlForNonPagedPool,
};
use wdk_sys::{
    _WDF_MEMORY_DESCRIPTOR_TYPE, LARGE_INTEGER, NTSTATUS, PAGE_SIZE, PVOID, STATUS_DATA_LATE_ERROR,
    STATUS_DATA_OVERRUN, STATUS_INSUFFICIENT_RESOURCES, STATUS_INVALID_DEVICE_STATE, STATUS_INVALID_PARAMETER,
    STATUS_SUCCESS, ULONG, WDF_MEMORY_DESCRIPTOR, WDF_TIMER_CONFIG, WDFDEVICE, WDFSPINLOCK, WDFTIMER,
    call_unsafe_wdf_function_binding,
};

use crate::acx::{
    ACX_RT_STREAM_CALLBACKS, ACX_RTPACKET, ACX_STREAM_CALLBACKS, ACXCIRCUIT, ACXDATAFORMAT, ACXSTREAM, PACX_RTPACKET,
    PACXDRMRIGHTS, PACXSTREAM_INIT, acx_call,
};
use crate::device;
use crate::reader::{Read, Reader};
use crate::wdf::{self, attributes_parent, attributes_with, context, locked, status};

const POOL_TAG: ULONG = u32::from_le_bytes(*b"BCau");
/// POOL_FLAG_NON_PAGED (wdm.h; a 64-bit constant bindgen leaves out). The
/// memory is zeroed and not executable.
const POOL_FLAG_NON_PAGED: u64 = 0x40;
/// Far above any real packet; keeps sizes away from the 32-bit limit
const MAX_PACKET_BYTES: ULONG = 16 * 1024 * 1024;
/// How often a timer-driven stream looks for new audio, in 100 ns units
const FOLLOW_EVERY: u64 = 30_000;
/// How far ahead of the playing position it reads, in ms: enough for a late
/// timer
const LEAD: u64 = 15;
/// KSSTREAM_HEADER_OPTIONSF_ENDOFSTREAM (ks.h)
const FLAG_END_OF_STREAM: ULONG = 0x200;

struct StreamContext {
    /// Guards `state`
    lock: WDFSPINLOCK,
    /// One-shot, set to the end of the packet being played
    timer: WDFTIMER,
    /// The app's reads; part of the device's context, which outlives the
    /// device's streams
    reader: *const Reader,
    /// Identifies the stream to the app
    number: u32,
    /// Performance counter ticks per second
    frequency: u64,
    format: Format,
    state: UnsafeCell<State>,
}
context!(StreamContext, STREAM_CONTEXT_INFO, stream_context);

struct State {
    /// None while the stream has no buffer
    clock: Option<PacketClock>,
    packet_bytes: u32,
    /// The packets' addresses; the second is null for a timer-driven stream.
    /// Null while the stream has no buffer.
    packets: [*const u8; 2],
    /// Packets reported complete
    completed: u64,
    /// Windows announced the last packet
    ended: bool,
    /// Where the audio the app was not offered yet starts, in bytes
    sent: u64,
    /// Copy-protected audio: the app gets silence
    protected: bool,
}

const IDLE: State =
    State { clock: None, packet_bytes: 0, packets: [null(); 2], completed: 0, ended: false, sent: 0, protected: false };

impl State {
    fn timer_driven(&self) -> bool {
        self.packets[1].is_null()
    }
}

impl StreamContext {
    /// Runs `f` on the state, under the lock.
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        // SAFETY: the lock lives as long as the stream, every caller runs at
        // IRQL <= DISPATCH_LEVEL, and no `f` takes the lock again. The
        // reference to the state exists only under the lock.
        unsafe { locked(self.lock, || f(&mut *self.state.get())) }
    }

    /// Sets the timer to the end of the packet being played, or to the next
    /// look at a timer-driven stream; nothing while the stream is paused. Called under the lock, so that a pause either
    /// comes first or stops this timer.
    fn arm(&self, state: &State, now: u64) {
        let Some(mut wait) = state.clock.and_then(|clock| clock.until_packet_end(now)) else { return };
        if state.timer_driven() {
            wait = wait.min(FOLLOW_EVERY);
        }
        // SAFETY: the timer lives as long as the stream; a negative time is
        // relative. WdfTimerStart may be called at DISPATCH_LEVEL. It returns
        // whether the timer was already set, which makes no difference.
        let _ = unsafe { call_unsafe_wdf_function_binding!(WdfTimerStart, self.timer, -wait.cast_signed()) };
    }
}

impl StreamContext {
    /// Offers the app the stream's bytes from `from` to `to`, which Windows
    /// has written. What finds no pending read is dropped.
    fn offer(&self, mut from: u64, to: u64) {
        let written = now();
        // SAFETY: the device's context outlives its streams.
        let reader = unsafe { &*self.reader };
        while from < to {
            let Some(read) = reader.take() else { return };
            // One read's worth per turn, so that the lock is held briefly
            let header = self.with(|state| {
                let bytes = self.copy(state, &read, from, to - from);
                self.header(state, from, written, bytes)
            });
            let bytes = header.bytes;
            read.finish(&header);
            if bytes == 0 {
                // The buffer is gone: the stream is closing
                return;
            }
            from += u64::from(bytes);
        }
    }

    /// Copies up to `left` bytes from stream position `from` into a read and
    /// returns how many. The app of the other side can write the source at
    /// any time; the driver only passes the bytes on.
    fn copy(&self, state: &State, read: &Read, from: u64, left: u64) -> u32 {
        if state.packets[0].is_null() {
            return 0;
        }
        let packet_bytes = u64::from(state.packet_bytes);
        let offset = from % packet_bytes;
        let source = if state.timer_driven() { 0 } else { (from / packet_bytes % 2) as usize };
        let left = left.min(packet_bytes - offset) as usize;
        let bytes = check::portion(read.length, left, self.format.block());
        // SAFETY: the packet holds `packet_bytes` bytes, offset + bytes is at
        // most that, and the lock keeps evt_free_packets from freeing it. The
        // read has room for `bytes` bytes behind its header.
        unsafe {
            if state.protected {
                read.audio().write_bytes(0, bytes);
            } else {
                read.audio().copy_from_nonoverlapping(state.packets[source].add(offset as usize), bytes);
            }
        }
        bytes as u32
    }

    fn header(&self, state: &State, from: u64, written: u64, bytes: u32) -> PacketHeader {
        PacketHeader {
            position: from / self.format.block() as u64,
            written,
            stream: self.number,
            flags: if state.protected { FLAG_PROTECTED } else { 0 },
            format: self.format,
            bytes,
        }
    }

    /// Offers what Windows has written without telling: a timer-driven
    /// stream's audio up to [`LEAD`] ahead of the playing position, as Windows
    /// may write over everything behind it, and the first packet of the
    /// others, which is written before the stream starts.
    fn follow(&self, now: u64) {
        let part = self.with(|state| {
            let clock = state.clock?;
            let packet = u64::from(state.packet_bytes);
            let (from, to) = if state.timer_driven() {
                let played = clock.position(now);
                let block = self.format.block() as u64;
                let lead = clock.position(now + LEAD * self.frequency / 1000) - played;
                let half = packet / 2 / block * block;
                // A late timer may still find the audio behind the position;
                // after a longer stall it is lost
                (state.sent.max(played.saturating_sub(half)), played + lead.min(half))
            } else if state.sent == 0 {
                (0, packet)
            } else {
                return None;
            };
            state.sent = state.sent.max(to);
            Some((from, to))
        });
        if let Some((from, to)) = part {
            self.offer(from, to);
        }
    }
}

/// The performance counter
fn now() -> u64 {
    // SAFETY: callable at any IRQL; the frequency is optional.
    unsafe { KeQueryPerformanceCounter(null_mut()).QuadPart }.cast_unsigned()
}

fn frequency() -> u64 {
    let mut frequency = LARGE_INTEGER::default();
    // SAFETY: `frequency` is valid for the call, which always sets it.
    unsafe {
        KeQueryPerformanceCounter(&mut frequency);
        frequency.QuadPart.cast_unsigned()
    }
}

/// Creates a stream; ACX owns it from here on.
///
/// # Safety
/// Called from EvtAcxCircuitCreateStream with its arguments.
pub unsafe fn create(
    device: WDFDEVICE,
    circuit: ACXCIRCUIT,
    mut init: PACXSTREAM_INIT,
    format: ACXDATAFORMAT,
) -> Result<(), NTSTATUS> {
    let mut callbacks = ACX_STREAM_CALLBACKS {
        EvtAcxStreamPrepareHardware: Some(evt_prepare_hardware),
        EvtAcxStreamReleaseHardware: Some(evt_release_hardware),
        EvtAcxStreamRun: Some(evt_run),
        EvtAcxStreamPause: Some(evt_pause),
        EvtAcxStreamAssignDrmContentId: Some(evt_assign_drm_content),
        ..ACX_STREAM_CALLBACKS::init()
    };
    let mut rt_callbacks = ACX_RT_STREAM_CALLBACKS {
        EvtAcxStreamGetHwLatency: Some(evt_get_hw_latency),
        EvtAcxStreamAllocateRtPackets: Some(evt_allocate_packets),
        EvtAcxStreamFreeRtPackets: Some(evt_free_packets),
        EvtAcxStreamSetRenderPacket: Some(evt_set_render_packet),
        EvtAcxStreamGetCurrentPacket: Some(evt_get_current_packet),
        EvtAcxStreamGetPresentationPosition: Some(evt_get_presentation_position),
        ..ACX_RT_STREAM_CALLBACKS::init()
    };
    let mut attributes = attributes_with(&STREAM_CONTEXT_INFO);
    let mut stream: ACXSTREAM = null_mut();
    // SAFETY: init is valid until AcxRtStreamCreate takes it over; ACX
    // copies the callbacks.
    unsafe {
        wdf::check(acx_call!(AcxStreamInitAssignAcxStreamCallbacks(init, &mut callbacks)))?;
        wdf::check(acx_call!(AcxStreamInitAssignAcxRtStreamCallbacks(init, &mut rt_callbacks)))?;
        // Event-driven clients: they wait for AcxRtStreamNotifyPacketComplete
        acx_call!(AcxStreamInitSetAcxRtStreamSupportsNotifications(init));
        wdf::check(acx_call!(AcxRtStreamCreate(device, circuit, &mut attributes, &mut init, &mut stream)))?;
    }

    // SAFETY: the format object is live during this call.
    let format = unsafe {
        Format {
            sample_rate: acx_call!(AcxDataFormatGetSampleRate(format)),
            channels: acx_call!(AcxDataFormatGetChannelsCount(format)),
            container_bits: acx_call!(AcxDataFormatGetBitsPerSample(format)) as u16,
            valid_bits: acx_call!(AcxDataFormatGetValidBitsPerSample(format)) as u16,
        }
    };
    // SAFETY: the device is live, and add_device has filled in its context.
    let reader = unsafe { device::reader(device) };
    // SAFETY: the stream exists.
    let context = unsafe {
        StreamContext {
            lock: create_lock(stream)?,
            timer: create_timer(stream)?,
            reader,
            number: reader.next_stream(),
            frequency: frequency(),
            format,
            state: UnsafeCell::new(IDLE),
        }
    };
    // SAFETY: the stream has a StreamContext of this type, which nothing
    // reads before this function returns to ACX.
    unsafe { stream_context(stream.cast()).write(context) };
    Ok(())
}

/// # Safety
/// `stream` is live, at PASSIVE_LEVEL.
unsafe fn create_lock(stream: ACXSTREAM) -> Result<WDFSPINLOCK, NTSTATUS> {
    let mut attributes = attributes_parent(stream.cast());
    let mut lock: WDFSPINLOCK = null_mut();
    // SAFETY: all pointers are valid for the call.
    wdf::check(unsafe { call_unsafe_wdf_function_binding!(WdfSpinLockCreate, &mut attributes, &mut lock) })?;
    Ok(lock)
}

/// # Safety
/// `stream` is live, at PASSIVE_LEVEL.
unsafe fn create_timer(stream: ACXSTREAM) -> Result<WDFTIMER, NTSTATUS> {
    let mut config = WDF_TIMER_CONFIG {
        Size: size_of::<WDF_TIMER_CONFIG>() as ULONG,
        EvtTimerFunc: Some(evt_timer),
        // Expires at most about a millisecond late, and never early
        UseHighResolutionTimer: 1,
        ..Default::default()
    };
    let mut attributes = attributes_parent(stream.cast());
    let mut timer: WDFTIMER = null_mut();
    // SAFETY: all pointers are valid for the call.
    wdf::check(unsafe { call_unsafe_wdf_function_binding!(WdfTimerCreate, &mut config, &mut attributes, &mut timer) })?;
    Ok(timer)
}

/// The context of the stream a callback is for.
///
/// # Safety
/// `stream` is the live stream ACX or the timer passed to a callback.
unsafe fn of<'a>(stream: ACXSTREAM) -> &'a StreamContext {
    // SAFETY: create() wrote the context before ACX got the stream, and it
    // lives until the last callback has returned.
    unsafe { &*stream_context(stream.cast()) }
}

// ---- States: stop -> (prepare) -> pause <-> run, and back ----

unsafe extern "C" fn evt_prepare_hardware(_stream: ACXSTREAM) -> NTSTATUS {
    // The clock was set up with the buffer, which ACX allocates before this
    STATUS_SUCCESS
}

unsafe extern "C" fn evt_release_hardware(stream: ACXSTREAM) -> NTSTATUS {
    // SAFETY: the stream comes from ACX.
    let stream = unsafe { of(stream) };
    stream.with(|state| {
        if let Some(clock) = &mut state.clock {
            clock.reset();
        }
        state.completed = 0;
        state.ended = false;
        state.sent = 0;
    });
    // SAFETY: as in offer().
    if let Some(read) = unsafe { &*stream.reader }.take() {
        let header = stream.with(|state| stream.header(state, 0, now(), 0));
        read.finish(&PacketHeader { flags: header.flags | FLAG_END, ..header });
    }
    STATUS_SUCCESS
}

/// Windows says what the driver may do with the audio. The app is no
/// protected output, so protected audio stays here.
unsafe extern "C" fn evt_assign_drm_content(stream: ACXSTREAM, _content: ULONG, rights: PACXDRMRIGHTS) -> NTSTATUS {
    // SAFETY: ACX passes the live stream and valid rights.
    let (stream, rights) = unsafe { (of(stream), rights.read()) };
    stream.with(|state| state.protected = rights.CopyProtect != 0 || rights.DigitalOutputDisable != 0);
    STATUS_SUCCESS
}

unsafe extern "C" fn evt_run(stream: ACXSTREAM) -> NTSTATUS {
    // SAFETY: the stream comes from ACX.
    let stream = unsafe { of(stream) };
    // The same instant for both, so that no frame is played in between
    let now = now();
    let started = stream.with(|state| {
        let Some(clock) = &mut state.clock else { return STATUS_INVALID_DEVICE_STATE };
        clock.run(now);
        stream.arm(state, now);
        STATUS_SUCCESS
    });
    stream.follow(now);
    started
}

unsafe extern "C" fn evt_pause(stream: ACXSTREAM) -> NTSTATUS {
    // SAFETY: the stream comes from ACX.
    let stream = unsafe { of(stream) };
    stream.with(|state| {
        if let Some(clock) = &mut state.clock {
            clock.pause(now());
        }
    });
    // The clock is paused, so evt_timer does not set the timer again.
    // SAFETY: at PASSIVE_LEVEL and without the lock, as waiting for a
    // running evt_timer needs. Whether the timer was still set does not matter.
    let _ = unsafe { call_unsafe_wdf_function_binding!(WdfTimerStop, stream.timer, 1) };
    STATUS_SUCCESS
}

/// A packet has ended, or a timer-driven stream has moved on. The timer is set again only at the end: if this
/// processor stalls for a whole packet, a timer set earlier would run this
/// function on another one meanwhile, and ACX would get the packets out of
/// order.
unsafe extern "C" fn evt_timer(timer: WDFTIMER) {
    // SAFETY: create_timer() made the stream the timer's parent.
    let handle: ACXSTREAM = unsafe { call_unsafe_wdf_function_binding!(WdfTimerGetParentObject, timer) }.cast();
    // SAFETY: the timer is deleted before its parent.
    let stream = unsafe { of(handle) };
    stream.follow(now());
    let ended = stream.with(|state| {
        let clock = state.clock?;
        let now = now();
        let playing = clock.packet(now);
        if !clock.running() || playing <= state.completed {
            return None;
        }
        // After a stall this skips to the newest packet, as a device whose
        // interrupts were held up would
        state.completed = playing;
        Some((playing - 1, clock.packet_start(playing).unwrap_or(now)))
    });
    if let Some((packet, time)) = ended {
        // SAFETY: the stream is live; allowed at DISPATCH_LEVEL. A failure
        // means the stream is being torn down.
        let _ = unsafe { acx_call!(AcxRtStreamNotifyPacketComplete(handle, packet, time)) };
    }
    stream.with(|state| stream.arm(state, now()));
}

// ---- Position ----

unsafe extern "C" fn evt_get_hw_latency(_stream: ACXSTREAM, fifo_size: *mut ULONG, delay: *mut ULONG) -> NTSTATUS {
    // SAFETY: ACX passes valid pointers. Nothing lies behind the buffer yet.
    unsafe {
        fifo_size.write(0);
        delay.write(0);
    }
    STATUS_SUCCESS
}

unsafe extern "C" fn evt_get_current_packet(stream: ACXSTREAM, packet: *mut ULONG) -> NTSTATUS {
    // SAFETY: the stream comes from ACX.
    let current = unsafe { of(stream) }.with(|state| state.clock.map_or(0, |clock| clock.packet(now())));
    // SAFETY: ACX passes a valid pointer. Packet numbers wrap at 32 bits.
    unsafe { packet.write(current as ULONG) };
    STATUS_SUCCESS
}

unsafe extern "C" fn evt_get_presentation_position(stream: ACXSTREAM, blocks: *mut u64, qpc: *mut u64) -> NTSTATUS {
    // SAFETY: the stream comes from ACX.
    let (position, time) = unsafe { of(stream) }.with(|state| {
        let now = now();
        (state.clock.map_or(0, |clock| clock.frames(now)), now)
    });
    // SAFETY: ACX passes valid pointers.
    unsafe {
        blocks.write(position);
        qpc.write(time);
    }
    STATUS_SUCCESS
}

/// Windows wrote a packet
unsafe extern "C" fn evt_set_render_packet(
    stream: ACXSTREAM,
    packet: ULONG,
    flags: ULONG,
    end_length: ULONG,
) -> NTSTATUS {
    // SAFETY: the stream comes from ACX.
    let stream = unsafe { of(stream) };
    let accepted = stream.with(|state| {
        let Some(clock) = state.clock else { return Err(STATUS_INVALID_DEVICE_STATE) };
        if state.ended {
            return Err(STATUS_INVALID_DEVICE_STATE);
        }
        let last = flags & FLAG_END_OF_STREAM != 0;
        if flags & !FLAG_END_OF_STREAM != 0 || (last && end_length > state.packet_bytes) {
            return Err(STATUS_INVALID_PARAMETER);
        }
        let current = clock.packet(now());
        match check_write(packet, current as u32, clock.running()) {
            PacketWrite::Accepted => {
                state.ended = last;
                let from = (current + u64::from(clock.running())) * u64::from(state.packet_bytes);
                let to = from + u64::from(if last { end_length } else { state.packet_bytes });
                state.sent = to;
                Ok((from, to))
            }
            PacketWrite::Late => Err(STATUS_DATA_LATE_ERROR),
            PacketWrite::TooEarly => Err(STATUS_DATA_OVERRUN),
        }
    });
    status(accepted.map(|(from, to)| stream.offer(from, to)))
}

// ---- The buffer Windows shares with the driver ----

unsafe extern "C" fn evt_allocate_packets(
    stream: ACXSTREAM,
    count: ULONG,
    bytes: ULONG,
    packets: *mut PACX_RTPACKET,
) -> NTSTATUS {
    // SAFETY: the stream comes from ACX.
    let stream = unsafe { of(stream) };
    if bytes > MAX_PACKET_BYTES {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(clock) =
        PacketClock::new(stream.frequency, stream.format.sample_rate, stream.format.block() as u32, bytes)
    else {
        return STATUS_INVALID_PARAMETER;
    };
    // SAFETY: called at PASSIVE_LEVEL.
    status(unsafe { allocate(count, bytes) }.map(|array| {
        let mut addresses = [null(); 2];
        for (i, address) in addresses.iter_mut().enumerate().take(count as usize) {
            // SAFETY: the array has `count` entries, at most 2, all filled in.
            *address = unsafe { packet_address(&*array.add(i)) };
        }
        stream.with(|state| {
            let protected = state.protected;
            *state = State { clock: Some(clock), packet_bytes: bytes, packets: addresses, protected, ..IDLE };
        });
        // SAFETY: ACX passes a valid pointer. It hands the array back to
        // evt_free_packets.
        unsafe { packets.write(array) };
    }))
}

unsafe extern "C" fn evt_free_packets(stream: ACXSTREAM, packets: PACX_RTPACKET, count: ULONG) {
    // SAFETY: the stream comes from ACX.
    unsafe { of(stream) }.with(|state| *state = State { protected: state.protected, ..IDLE });
    // SAFETY: the array comes from allocate(), with the same count.
    unsafe { free(packets, count) };
}

/// Allocates the packets as ACX maps them into the audio engine: each in
/// whole pages of its own, so that no other kernel memory is mapped with
/// them. The first packet ends where its pages end and the second starts
/// where its pages start, so the two are contiguous in the mapping.
///
/// # Safety
/// At PASSIVE_LEVEL; `bytes` is not 0 and at most [`MAX_PACKET_BYTES`].
unsafe fn allocate(count: ULONG, bytes: ULONG) -> Result<PACX_RTPACKET, NTSTATUS> {
    let pages = bytes.next_multiple_of(PAGE_SIZE);
    // ACX maps a single packet twice in a row, which needs whole pages
    if !matches!((count, pages == bytes), (2, _) | (1, true)) {
        return Err(STATUS_INVALID_PARAMETER);
    }
    // SAFETY: at PASSIVE_LEVEL.
    let array: PACX_RTPACKET =
        unsafe { ExAllocatePool2(POOL_FLAG_NON_PAGED, u64::from(count) * size_of::<ACX_RTPACKET>() as u64, POOL_TAG) }
            .cast();
    if array.is_null() {
        return Err(STATUS_INSUFFICIENT_RESOURCES);
    }
    for i in 0..count {
        let offset = if i == 0 { pages - bytes } else { 0 };
        // SAFETY: the array has `count` entries, zeroed by the allocation,
        // so free() skips the ones not reached here.
        unsafe {
            let Some(buffer) = allocate_pages(pages) else {
                free(array, count);
                return Err(STATUS_INSUFFICIENT_RESOURCES);
            };
            array.add(i as usize).write(ACX_RTPACKET {
                RtPacketBuffer: buffer,
                RtPacketOffset: offset,
                RtPacketSize: bytes,
                ..ACX_RTPACKET::init()
            });
        }
    }
    Ok(array)
}

/// Zeroed pages with the MDL that describes them (WDF_MEMORY_DESCRIPTOR_INIT_MDL)
///
/// # Safety
/// At PASSIVE_LEVEL; `bytes` is a multiple of the page size.
unsafe fn allocate_pages(bytes: ULONG) -> Option<WDF_MEMORY_DESCRIPTOR> {
    // SAFETY: guaranteed by the caller. Pool allocations of a page or more
    // start on a page boundary.
    let buffer: PVOID = unsafe { ExAllocatePool2(POOL_FLAG_NON_PAGED, u64::from(bytes), POOL_TAG) };
    if buffer.is_null() {
        return None;
    }
    // SAFETY: the buffer is non-paged pool of this length.
    let mdl = unsafe { IoAllocateMdl(buffer, bytes, 0, 0, null_mut()) };
    if mdl.is_null() {
        // SAFETY: allocated above with this tag.
        unsafe { ExFreePoolWithTag(buffer, POOL_TAG) };
        return None;
    }
    // SAFETY: the MDL describes the non-paged buffer. A zeroed descriptor
    // is valid; the MDL member is the one its type names.
    unsafe {
        MmBuildMdlForNonPagedPool(mdl);
        let mut descriptor: WDF_MEMORY_DESCRIPTOR = zeroed();
        descriptor.Type = _WDF_MEMORY_DESCRIPTOR_TYPE::WdfMemoryDescriptorTypeMdl;
        descriptor.u.MdlType.Mdl = mdl;
        descriptor.u.MdlType.BufferLength = bytes;
        Some(descriptor)
    }
}

/// Where a packet starts. The MDL of non-paged pool carries the buffer's
/// address (MmGetMdlVirtualAddress).
///
/// # Safety
/// `packet` comes from allocate() and is not freed.
unsafe fn packet_address(packet: &ACX_RTPACKET) -> *const u8 {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let mdl = packet.RtPacketBuffer.u.MdlType.Mdl;
        (*mdl).StartVa.cast::<u8>().add((*mdl).ByteOffset as usize + packet.RtPacketOffset as usize)
    }
}

/// # Safety
/// `array` comes from allocate() with this `count` and is not used again.
unsafe fn free(array: PACX_RTPACKET, count: ULONG) {
    for i in 0..count as usize {
        // SAFETY: every entry is zeroed or holds an MDL of allocate_pages();
        // the MDL of non-paged pool carries the buffer's address
        // (MmGetMdlVirtualAddress).
        unsafe {
            let mdl = (*array.add(i)).RtPacketBuffer.u.MdlType.Mdl;
            if !mdl.is_null() {
                let buffer: PVOID = (*mdl).StartVa.byte_add((*mdl).ByteOffset as usize);
                IoFreeMdl(mdl);
                ExFreePoolWithTag(buffer, POOL_TAG);
            }
        }
    }
    // SAFETY: allocated by allocate() with this tag.
    unsafe { ExFreePoolWithTag(array.cast(), POOL_TAG) };
}
