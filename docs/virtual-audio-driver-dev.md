---
title: BlueCaster virtual audio device (developer note)
layout: default
nav_exclude: true
english_only: true
---

# BlueCaster virtual audio device (developer note)

BlueCaster is getting its own virtual audio device: a speaker that apps play
to, and a microphone that BlueCaster feeds. The aim is to replace the bundled
virtual audio cables, with less delay and unchanged samples.

Status:

- **The driver runs in a test VM on Windows 11.** Apps can play to its
  speaker, and a test program receives the samples unchanged. The
  [driver's README](https://github.com/SeiyaFunaokaJP/BlueCaster/blob/develop-v3.x/drivers/bluecaster-audio/README.md#test-results)
  lists the test results.
- **Windows 10, ARM64 and real PCs are untested.** Statements below about
  run-time behaviour come from Microsoft's documentation and samples, unless
  they say that we measured them.
- **Nothing changes in the app.** Loopback and the bundled cables stay as
  they are. The new device will first appear in developer mode, beside them.
- **No release ships the driver.** Windows needs a Microsoft-signed package,
  as for the [USB driver](driver-method-dev.md).

## Decisions

| Question | Choice | Main reason |
|---|---|---|
| Driver model | ACX on KMDF, not PortCls | Plain C interface that Rust can call; same framework as the USB driver |
| Language | Rust only | The skeleton shows that no C++ is needed |
| Samples to the app | Pending reads on a private device interface | No second audio engine in the path; Windows cleans up if the app dies |
| Clock | The driver, from the PC's performance counter; later adjusted by the app | A stalled app cannot stall Windows audio |
| Effects | Raw mode only | Nothing for Windows to attach an effect to |
| Device | One persistent root-enumerated device | Stays selected as the default device across restarts |

```mermaid
flowchart LR
    apps["Apps"] --> engine["Windows audio engine<br>(or exclusive mode)"]
    engine -->|"shared buffer,<br>one packet per period"| speaker["BlueCasterAudio<br>speaker"]
    speaker -->|"pending read completes<br>when a packet is written"| core["BlueCaster"]
    core --> phones["Bluetooth<br>headphones"]
    phones -->|"voice link"| core
    core -->|"write"| mic["BlueCasterAudio<br>microphone"]
    mic --> engine2["Windows audio engine"] --> recorders["Recording apps"]
    core -.->|"small rate correction"| speaker
```

## Driver model: ACX or PortCls

Windows has two ways to write an audio driver. Both end in the same kind of
stream: Windows and the driver share a buffer, and no driver call is needed
to copy samples.

| | PortCls + WaveRT | ACX |
|---|---|---|
| Framework | WDM | KMDF |
| Interface | COM objects in C++ | C functions and callbacks |
| Oldest Windows | WaveRT: Vista. Low-latency packet interfaces: Windows 10 | ACX 1.1: Windows 10 2004, with KMDF 1.31 |
| Endpoint | Wave and topology filters, joined by physical connections | One circuit with pins |
| Microsoft's samples | SysVAD, Simple Audio Sample | AudioCodec |
| In Rust | 43 interface tables can be generated; the objects must be written by hand | Types can be generated; the calls go through a function table |

**ACX fits.** ACX 1.1 and the app have the same minimum: Windows 10 2004. Power,
removal and object lifetime go through WDF, as in the USB driver.

**The main risk is Windows 10.** Microsoft documents ACX 1.1 for version 2004,
but far fewer drivers use ACX than PortCls. The driver works on Windows 11.
We have no Windows 10 VM yet, so this risk remains. PortCls is the fallback.

### What Rust offers today

`wdk-sys` 0.5.2 has bindings for GPIO, HID, parallel ports, SPB, storage and
USB, but none for audio. We found no open issue about audio in the
windows-drivers-rs repository. We tried both models against the headers of
WDK 10.0.26100:

- **ACX:** bindgen generates all types. It skips the functions, because the
  headers define them as inline calls through a table. The build script
  generates those calls. `acxstub.lib` exists for x64 and ARM64, and links.
- **PortCls, headers read as C++:** bindgen generates the function table of
  `IUnknown` only. The derived interfaces come out as empty wrappers, so
  methods such as `Init` and `NewStream` are missing.
- **PortCls, headers read as C:** bindgen generates 43 complete interface
  tables. We would still have to write reference counting, `QueryInterface`
  and aggregation in unsafe Rust. Microsoft's helper library for that is C++.

### Memory integrity (HVCI)

The driver allocates only non-executable pool and has no writable code. That
is what HVCI requires, but the WDK's HVCI tests have not run yet.

## Bit-perfect audio

"Bit-perfect" depends on how an app plays:

- **Exclusive mode:** the app writes straight into the driver's buffer. The
  samples arrive unchanged if the device offers the app's format.
- **Shared mode:** the Windows audio engine mixes all apps in 32-bit float,
  at one rate. It converts other rates, and may limit peaks close to full
  scale. The driver cannot turn this off. How a single app at full volume
  comes through has to be measured.

In the VM, exclusive mode was bit-perfect in all 12 formats. We could not
measure shared mode, because Windows plays silence until someone signs in.

What the driver does for unchanged samples:

- **Raw mode only.** Windows drivers declare formats per signal processing
  mode. The speaker declares its formats only for raw mode, and the INF
  registers no effects. Windows picks the closest supported mode when an app
  asks for another one. On Windows 11, shared and exclusive mode both work
  this way.
- **Several rates.** The speaker offers 44.1, 48, 88.2 and 96 kHz, each with
  16-bit, 24-bit in 32-bit and 32-bit samples. In shared mode the user picks
  the rate in Windows' sound settings. We have not tried 32-bit float.
- **Volume control (later).** Without a volume element in the driver, Windows
  scales the samples itself. With one, the samples stay at full scale and
  the app gets the volume as a number, which it can send to the headphones.

**Protected audio.** Windows can mark a stream as copy-protected. A driver
that hands audio to an app must send silence for such a stream. The driver
does this and tells the app, but we had no protected stream to test it with.

## Delay

Windows sends audio to a driver in packets. The length of a packet, the
period, decides most of the delay.

- **The default period is 10 ms.** On Windows 11, the shared engine offers only
  this period today, while exclusive mode goes down to 3 ms. The driver can offer shorter ones through
  the device property `DEVPKEY_KsAudio_PacketSize_Constraints2`, which must
  be set before Windows enables the audio interface.
- **An app has to ask for a short period** through `IAudioClient3`. As soon as
  one app does, all apps on that endpoint and mode use the short period.
  BlueCaster could request it by keeping a silent stream open. Whether that
  works well has to be tested.
- **Exclusive mode** can use short periods too, and bypasses the engine.
- **Event-driven streams** use two packets: Windows writes one while the
  other plays. The INF enables them. Timer-driven apps use one packet.
- **About 2 to 3 ms is a realistic minimum.** Even a high-resolution kernel
  timer can fire about 1 ms late. For comparison, Windows' own HD Audio
  driver supports 128 samples (2.66 ms at 48 kHz).

Shorter periods bring nothing while BlueCaster encodes in rounds of about
10 ms. That stage of the app has to change at the same time.

## From the driver to BlueCaster

| Way | Delay after Windows writes a packet | Risk |
|---|---|---|
| Loop the speaker into a recording endpoint, as cables do | One more packet period and a second pass through the audio engine | Low, but it adds an endpoint users see, and more conversions |
| **Pending reads on a private interface** | One thread wake-up | Low. The USB driver works this way |
| Shared memory and an event | One thread wake-up, without the copy | High. The driver must manage memory mapped into an app that can exit at any time |

**We choose pending reads.** The app keeps several overlapped reads open. The
driver copies each packet into the next read and completes it. If the app
exits, Windows cancels the reads. One copy of a 10 ms packet is under 4 KB at
48 kHz, so shared memory would save very little. It can still be added later
as an optional capability.

**When a read completes.** Windows calls `EvtAcxStreamSetRenderPacket` right
after it wrote a packet. The driver can pass the packet on at that moment,
because no real speaker has to play it first. That saves up to one period.
In the VM, the audio reached the reader 0.07 ms after the app wrote it
(median).

Three details came out of the tests:

- **The first packet is not announced.** Windows writes it before the stream
  starts, so the driver hands it over at the start.
- **Timer-driven streams never make this call.** The driver looks at their
  buffer every 3 ms and reads up to 15 ms ahead of the playing position. It
  must not wait until the audio was played, because the app may already have
  written new audio there. The delay is therefore most of the app's buffer.
- **An open reader keeps the device from being disabled or updated** until
  the next restart. The app has to close the private device when Windows
  announces the removal.

**The private device** is a child of the audio device. ACX handles the
requests of the audio device itself, and Windows' audio service must be able
to open that one. The child has its own access rule: SYSTEM and
Administrators, one program at a time.

**The microphone** works the other way round. The app writes samples, and the
driver fills the packets that Windows reads. If the app is late, the driver
sends silence.

**The contract** between driver and app is the crate `audio-driver-proto`,
with a version handshake and a check for every request. Every completed read
starts with a header: the stream, its format, the position in frames and the
time the audio was written. A jump in the position shows the app that audio
was lost because no read was pending.

## Clock

Windows audio has no clock of its own. The audio engine follows the packet
events and positions the driver reports, so **the driver is the clock.**

- **Today:** the position comes from the performance counter at the nominal
  rate. The timer only triggers the packet events. A late timer therefore
  delays one event but never slows the stream. In the VM, the stream's clock
  stayed within 0.01 ppm of the performance counter for a minute.
- **The problem:** Bluetooth headphones and voice links run on their own
  clocks. Over time the app would have too many or too few samples.
- **The plan:** the app sends a rate correction in parts per million, and the
  driver accepts it within a small range. The speaker then runs exactly as
  fast as the headphones play, and nothing has to be resampled.
- **Not chosen:** letting the app trigger every packet. If the app stopped,
  every program playing to the device would hang.

The arithmetic is in its own crate, `packet-clock`. Its tests run without the
WDK.

## Installation

The device has no hardware, so something has to create it.

| | Persistent device (`ROOT\BlueCasterAudio`) | Software device (`SwDeviceCreate`) |
|---|---|---|
| Created by | `bluecaster-driver.exe`, once, elevated | A process with administrator rights |
| Lifetime | Until it is uninstalled | Until the handle closes, unless its lifetime is changed |
| Default device choice | Kept | Windows switches to another device whenever this one disappears |

**We choose the persistent device.** `bluecaster-driver.exe` already asks for
elevation and installs driver packages. Installing would add the package to
the driver store, create the device and install the driver on it. Uninstalling
would remove the device first, then the package. These are new steps beside
the existing ones, because the USB driver is bound to a device that exists.

The INF:

- uses the class `MEDIA` and starts at Windows 10 build 19041
- registers the speaker under the audio, render and real-time categories,
  with the reference string `Speaker0`, which must match the circuit's name
- names the device "BlueCaster"
- needs no coinstaller, because KMDF and ACX are part of Windows

**Signing** is the same as for the USB driver: the catalog and the `.sys` need
Microsoft's signature, through attestation signing or WHQL. One registration
covers both drivers.

## Stages

Each stage is one pull request. All of them stay in developer mode.

1. **Skeleton** (done). Proves that an ACX driver can be written in Rust
   and packaged.
2. **First run in the test VM**, on Windows 11 (done) and on Windows 10 (open),
   with Driver Verifier. Proves that the speaker appears, that an app plays at the right
   speed, and that the driver unloads cleanly. Decides between ACX and
   PortCls for good.
3. **Contract crate and the read path** (done for exclusive mode). Adds the
   private interface, pending reads and silence for protected audio. A test
   tool compares the received samples with the played ones. Shared mode and
   protected audio are still open.
4. **The app as a reader.** Adds a developer-mode audio source beside loopback
   and the cables, and measures the delay of all three.
5. **Install and uninstall** in `bluecaster-driver.exe`.
6. **More formats** (done) **and a volume element** (open). Proves bit-perfect
   playback up to 96 kHz.
7. **Short periods and rate correction**, together with shorter encoding
   rounds in the app. Proves the lower delay and hours of playback without
   drift.
8. **Microphone.**
9. **More than two channels.**
10. **Release**, once signing exists. The bundled cables stay until the new
    device has proven itself.

## Open questions for the owner

1. **Windows 10:** if ACX does not work reliably there, should the device be
   for Windows 11 only, or should we write a PortCls version?
2. **Visibility:** should the speaker be there all the time, or only while
   BlueCaster runs? Always visible keeps the user's default device. But apps
   then play into silence while BlueCaster is closed.
3. **Who may read the audio?** The core runs as the signed-in user, but only
   SYSTEM and Administrators can open the private device, as for the USB
   driver. The app needs a wider rule, or a service in between. A wider rule lets other
   programs of that user open the interface too. They can already record the
   same audio through loopback.
4. **Default format:** 48 kHz with 24-bit samples, or the rate of the
   connected headphones?
5. **Volume:** should the Windows volume of the speaker control the volume of
   the headphones?
6. **Signing:** who registers with Microsoft's Hardware Dev Center, and when?
   No stage before the release depends on it.

## Sources

Microsoft Learn:

- [ACX version overview](https://learn.microsoft.com/windows-hardware/drivers/audio/acx-version-overview)
- [ACX overview](https://learn.microsoft.com/windows-hardware/drivers/audio/acx-audio-class-extensions-overview)
- [ACX streaming](https://learn.microsoft.com/windows-hardware/drivers/audio/acx-streaming)
- [AcxRtStreamNotifyPacketComplete](https://learn.microsoft.com/windows-hardware/drivers/ddi/acxstreams/nf-acxstreams-acxrtstreamnotifypacketcomplete)
- [EVT_ACX_STREAM_SET_RENDER_PACKET](https://learn.microsoft.com/windows-hardware/drivers/ddi/acxstreams/nc-acxstreams-evt_acx_stream_set_render_packet)
- [EVT_ACX_STREAM_ALLOCATE_RTPACKETS](https://learn.microsoft.com/windows-hardware/drivers/ddi/acxstreams/nc-acxstreams-evt_acx_stream_allocate_rtpackets)
- [Low latency audio](https://learn.microsoft.com/windows-hardware/drivers/audio/low-latency-audio)
- [Audio signal processing modes](https://learn.microsoft.com/windows-hardware/drivers/audio/audio-signal-processing-modes)
- [KSAUDIO_PACKETSIZE_CONSTRAINTS2](https://learn.microsoft.com/windows-hardware/drivers/ddi/ksmedia/ns-ksmedia-_ksaudio_packetsize_constraints2)
- [PortCls support by operating system](https://learn.microsoft.com/windows-hardware/drivers/audio/portcls-support-by-operating-system)
- [IMiniportWaveRTStreamNotification](https://learn.microsoft.com/windows-hardware/drivers/ddi/portcls/nn-portcls-iminiportwavertstreamnotification)
- [High-resolution timers](https://learn.microsoft.com/windows-hardware/drivers/kernel/high-resolution-timers)
- [SwDeviceCreate](https://learn.microsoft.com/windows/win32/api/swdevice/nf-swdevice-swdevicecreate)

Code and headers:

- WDK 10.0.26100: the ACX 1.1 headers, `portcls.h`, `ks.h`, `ksmedia.h` and
  `acxstub.lib`
- [Windows-driver-samples](https://github.com/microsoft/Windows-driver-samples)
  at commit `bc620750`, read for structure: `audio/Acx/Samples` (AudioCodec
  and Common) and the packet handling in `audio/sysvad`. No file was copied.
- [windows-drivers-rs](https://github.com/microsoft/windows-drivers-rs):
  `wdk-sys` 0.5.2, `wdk-build` 0.6.0 and the issue list
