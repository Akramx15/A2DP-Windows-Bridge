# BlueCasterAudio: virtual audio device driver (KMDF + ACX)

> **Status: works in a test VM on Windows 11. Nothing hears the audio yet.**
> Windows shows the speaker, and apps can play to it. The driver runs under
> Driver Verifier and unloads cleanly. See [Test results](#test-results).
> Windows 10, ARM64 and a real PC are untested.

BlueCasterAudio is meant to become BlueCaster's own virtual speaker and
microphone, in place of the bundled virtual audio cables. It is a Windows
kernel-mode driver written in Rust with Microsoft's
[windows-drivers-rs](https://github.com/microsoft/windows-drivers-rs), and
uses Microsoft's Audio Class Extensions (ACX).

The design, the reasons for it and the planned stages are in
[docs/virtual-audio-driver-dev.md](../../docs/virtual-audio-driver-dev.md).

What the driver has today:

- one speaker with one format: 48 kHz, stereo, 24-bit in 32-bit samples
- streams that run on the PC's clock and discard their audio

The driver has no microphone, no volume control and no connection to the
app. No installer contains it.

## Before you load it: read this

> [!CAUTION]
> **A bug in a kernel driver crashes Windows (blue screen), and can corrupt
> data on the disk.** Load this driver **only in a test VM or on a separate
> test PC** that holds nothing you would miss, never on the PC you develop on.
>
> - Test-signing mode (`bcdedit /set testsigning on`) lowers the security of
>   the whole PC. Turn it on only on the test machine, and turn it off again
>   when you are done (`bcdedit /set testsigning off`).
> - Run Driver Verifier on the driver during every test session.
> - Attach a kernel debugger (KDNET) so a crash leaves a usable trace.

## Building

The prerequisites are the same as for the
[USB driver](../bluecaster-usb/README.md#prerequisites). The WDK contains
everything ACX needs.

```powershell
cd drivers\bluecaster-audio
cargo wdk build --profile release --sign-mode off
```

The package lands in `target\release\bluecasteraudio_package\`:
`bluecasteraudio.sys`, `bluecasteraudio.inf`, `bluecasteraudio.cat` and the
PDB. The files are unsigned. Add `--target-arch arm64` for ARM64.

Do not set `CARGO_TARGET_DIR`: wdk-build looks for `Cargo.lock` above the
target folder and stops when the folder is somewhere else.

Checks:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p packet-clock
```

The `driver` workflow runs these checks for every pull request that touches
`drivers/`, and builds the package for x64 and ARM64. It also runs InfVerif with
`/w` and `/h`. See "CI" in the
[USB driver's README](../bluecaster-usb/README.md#ci) for the toolchain.

## Testing in the VM

The [test VM of the USB driver](../bluecaster-usb/test-vm/README.md) serves
this driver too. Build the package and the test tool, then run in
`drivers\bluecaster-usb\test-vm`:

```powershell
.\vm.ps1 install -Driver audio       # sign, copy, create the device
.\vm.ps1 verifier on -Driver audio   # restarts the guest
.\vm.ps1 run 'C:\bc-test\audio\audio-check.exe play exclusive event 60'
.\vm.ps1 remove -Driver audio        # remove the device and the package
```

`audio-check.exe` works over SSH, without anyone signed in to the guest:

| Command | What it does |
|---|---|
| `list` | Lists the playback devices with their format and periods |
| `formats` | Shows which formats exclusive mode accepts |
| `play shared\|exclusive event\|timer <seconds> [<format> [<period in us>]]` | Plays silence, and compares the stream's clock with the PC's. A format is `48000:24:32`: rate, valid bits, container bits |
| `cycle <times>` | Opens, starts, stops, resets and closes streams of every kind |

Set `AUDIO_CHECK_DEVICE` to a part of another device's name to run the same
test on that device. A busy host causes glitches in the VM with any audio
driver, so compare the two before you look for a bug.

## Test results

Windows 11 build 26300.10251 in VMware, 16 virtual processors, Driver Verifier
with the standard checks (2026-12-24):

| Test | Result |
|---|---|
| Speaker appears | Yes, with 48 kHz as the engine's format |
| Exclusive mode, event-driven, 60 s | 0.00 ppm off the PC's clock, no glitch |
| Shared mode, event-driven, 60 s | -0.01 ppm, no glitch |
| Exclusive mode, 3 ms period, 20 to 30 s | Runs. No glitch in one run, 4 in another |
| Timer-driven, both modes, 10 s | Runs |
| Open, start, stop, reset, close | 10 rounds of every kind of stream |
| Disable and enable the idle device | 11 times; the driver unloaded each time |
| Disable the device while an app plays | Windows asks for a restart, as it does for VMware's own audio device |

**One hang is unexplained.** The guest froze once while the speaker played,
without a blue screen, so there is no crash dump. Driver Verifier was off, the
host was fully loaded, and two copies of the device existed.

One possible cause has been removed. The driver used to set its packet timer
before it reported the finished packet, so a stalled processor could report
packets out of order. The driver now sets the timer last. We could not
reproduce the freeze with the old code, so the cause remains unproven.

## Layout

| Path | Contents |
|---|---|
| `src/lib.rs` | `DriverEntry`: registers the driver with WDF and ACX |
| `src/device.rs` | Device add, hardware prepare and release |
| `src/speaker.rs` | The speaker: its ACX circuit, pins and format |
| `src/stream.rs` | A stream: buffer, states, position and packet timer |
| `src/format.rs` | The audio format and the kernel streaming GUIDs |
| `src/acx.rs`, `src/wdf.rs` | ACX and WDF helpers for Rust |
| `packet-clock/` | Clock and packet arithmetic; needs no WDK |
| `audio-check/` | The test tool for the VM; an ordinary Windows program |
| `build.rs`, `acx-bindings.h` | The bindings described below |
| `bluecasteraudio.inx` | The INF template |

## Bindings

`wdk-sys` 0.5.2 has no ACX or kernel streaming types, so `build.rs`
generates them from the WDK's headers:

- **Types:** bindgen generates only the ACX types and a few audio format
  types. All others come from `wdk-sys`, so a `WDFDEVICE` is the same type
  everywhere.
- **Functions:** the ACX headers define every function as an inline call
  through a table, and bindgen skips inline functions. `build.rs` generates
  the macro `acx_call!`, which makes the same calls. It pairs each table
  index with its function type by name, and the build stops if one is missing.
- **Library:** the driver links `acxstub.lib` from the WDK. The stub makes
  Windows load ACX before the driver.
