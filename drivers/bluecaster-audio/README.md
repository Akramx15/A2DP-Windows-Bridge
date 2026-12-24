# BlueCasterAudio: virtual audio cable (KMDF + ACX)

BlueCasterAudio sends the sound of one app to another. It adds a speaker and a
microphone to Windows. Whatever an app plays to the speaker, another app can
record from the microphone.

- **Free and open source**, without a limit on the number of cables.
- **Unchanged samples**, if both apps use exclusive mode and the same format.
- **44.1 to 96 kHz**, with 16, 24 or 32 bits.
- **Works without BlueCaster.** No other program has to run.

> [!IMPORTANT]
> **You cannot install it on a normal PC yet.** Windows only loads drivers that
> Microsoft has signed, and this one is not signed. There is no download.

> **Status for developers:** the speaker ran in a test VM on Windows 11. The
> microphone, several cables and the `audio-cable` tool have only been built and
> unit-tested. See [Test results](#test-results). Windows 10, ARM64 and a real
> PC are untested. BlueCaster does not use the driver yet.

It is a Windows kernel-mode driver written in Rust with Microsoft's
[windows-drivers-rs](https://github.com/microsoft/windows-drivers-rs), and
uses Microsoft's Audio Class Extensions (ACX).

The design, the planned stages and the question of signing are in
[docs/virtual-audio-driver-dev.md](../../docs/virtual-audio-driver-dev.md).

What the driver has today:

- any number of cables, each with a stereo speaker and a stereo microphone
- 44.1, 48, 88.2 and 96 kHz at both ends, each with 16-bit, 24-bit in 32-bit
  and 32-bit samples
- streams that run on the PC's clock. The microphone delivers silence while
  nothing plays
- a private device per cable that hands the audio to one program directly. The
  contract is in the crate
  [`audio-driver-proto`](../../crates/audio/audio-driver-proto).

Only SYSTEM and Administrators can open the private device.

**Both ends need the same sample rate.** The driver does not convert it. If the
rates differ, the recording is silent or does not start. You can limit a cable
to one rate, as described below.

The driver has no volume control, and no installer contains it.

## Managing cables

`audio-cable.exe` adds and removes cables. The driver package has to be in
Windows' driver store. Every command except `list` needs an elevated prompt.

| Command | What it does |
|---|---|
| `list` | Lists the cables with their number, name and sample rate |
| `add [<name>]` | Adds a cable |
| `remove <number>` | Removes a cable |
| `rename <number> <name>` | Renames a cable and restarts it |
| `rate <number> <Hz>\|all` | Limits both ends to one sample rate, or offers all of them again. Restarts the cable |
| `status <number>` | Shows what plays and records, and whether audio was lost |
| `remove-all` | Removes all cables and what Windows recorded about them |

A change to one cable does not interrupt the others. Other programs can use the
same functions through the library `audio-cables`, in `cables/`.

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
cargo test -p packet-clock -p audio-cables -p audio-check
```

The `driver` workflow runs these checks for every pull request that touches
`drivers/`, and builds the package for x64 and ARM64. It also runs InfVerif with
`/w` and `/h`. See "CI" in the
[USB driver's README](../bluecaster-usb/README.md#ci) for the toolchain.

## Testing in the VM

The [test VM of the USB driver](../bluecaster-usb/test-vm/README.md) serves
this driver too. Build the package, then the tools with
`cargo build --release -p audio-check -p audio-cables`. Then run in
`drivers\bluecaster-usb\test-vm`:

```powershell
.\vm.ps1 install -Driver audio       # sign, copy, create the device
.\vm.ps1 verifier on -Driver audio   # restarts the guest
.\vm.ps1 run 'C:\bc-test\audio\audio-check.exe play exclusive event 60'
.\vm.ps1 run 'C:\bc-test\audio\audio-cable.exe add Second'
.\vm.ps1 remove -Driver audio        # remove all cables and the package
```

`vm.ps1 install` creates its device with `devcon`, so this device has no cable
number, and `audio-cable list` does not show it. `remove-all` removes it too.

The next session should follow the
[VM checklist](../../docs/virtual-audio-driver-dev.md#vm-checklist).

`audio-check.exe` runs over SSH. Only `compare`, `pause` and `loop` in shared mode
need someone signed in to the guest, because Windows plays silence until then.

| Command | What it does |
|---|---|
| `list` | Lists the playback and recording devices with their format and periods |
| `formats` | Shows which formats exclusive mode accepts |
| `play shared\|exclusive event\|timer <seconds> [<format> [<period in us>]]` | Plays silence, and compares the stream's clock with the PC's. A format is `48000:24:32`: rate, valid bits, container bits |
| `compare` with the options of `play` | Plays a known pattern, reads it back from the driver and compares every frame. Measures the delay |
| `pause` with the options of `play` | The same, with a pause halfway |
| `loop` with the options of `play` | Plays a known pattern, records it from the microphone and compares every frame. Measures the delay through the cable |
| `misuse` | Sends requests the driver must refuse, tries a second reader, and cancels pending reads 200 times |
| `abandon` | Exits with reads pending |
| `meter <seconds>` | Shows the loudest sample any program plays |
| `cycle <times>` | Opens, starts, stops, resets and closes streams of every kind |

Set `AUDIO_CHECK_DEVICE` to a part of another device's name to run the same
test on that device. With several cables, set `AUDIO_CHECK_CABLE` to the number of
the one whose private device you want to read. A busy host causes glitches in the VM with any audio
driver, so compare the two before you look for a bug.

## Test results

These results are from the version before the microphone. That version had one
speaker, and the private device opened only once. **The microphone and several
cables have not run in Windows yet.**

Windows 11 build 26300.10251 in VMware, Driver Verifier with the standard
checks (2026-12-24). Windows used 4 of the 16 virtual processors.

### Playback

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

### Reading the audio

| Test | Result |
|---|---|
| 48 kHz, 24-bit, event-driven, 60 s | All 2,880,000 frames identical |
| 48 kHz, 24-bit, timer-driven, 30 s | All 1,440,000 frames identical |
| All 12 formats, event-driven and timer-driven, 2 s each | All frames identical |
| Pause and resume | All frames identical |
| 3 ms period, 5 to 10 s | 5 gaps per run. The test program delivered these periods too late |
| Delay from the program's write to the reader, event-driven | 0.07 ms median, 0.22 ms for 99 %, 3.3 ms at most (60 s) |
| Delay of the read itself, event-driven | 0.04 ms median, 0.11 ms for 99 %, 0.9 ms at most (60 s) |
| Requests with a wrong code or size, second opener | Refused |
| Program ends with reads pending | No problem, 5 times |
| Play, disable and enable the device | 10 times; the driver unloaded each time |
| Disable the device while a program has the private device open | Windows asks for a restart |

These results are for exclusive mode. Occasional runs had a gap of one period
when the host was busy; VMware's own audio device has such gaps too.

**The samples in shared mode are not compared yet.** With nobody signed in,
Windows played silence for every program and on VMware's own audio device too.
To test it, sign in to the guest and run `audio-check.exe compare shared event
10` as administrator.

**Protected audio is not tested.** The driver sends silence for a stream that
Windows marks as protected, but we had no such stream.

### Two hangs of the guest

The guest froze twice, without a blue screen or a crash dump.

- **First hang:** the speaker was playing, and Driver Verifier was off. We
  could not reproduce this hang, and its cause is unknown.
- **Second hang:** we examined the memory of the frozen guest. One processor
  no longer took interrupts. It had stopped in a page fault of a PowerShell
  process that was just starting. Two others waited for its answer. The test
  program was not running, and our driver was not active on any processor.

The second hang points to VMware rather than the driver: the host was busy
both times, and VMware shares it with Hyper-V. This is not proven.

## Layout

| Path | Contents |
|---|---|
| `src/lib.rs` | `DriverEntry`: registers the driver with WDF and ACX |
| `src/device.rs` | Device add, hardware prepare and release |
| `src/endpoint.rs` | The speaker and the microphone: their ACX circuits, pins and formats |
| `src/stream.rs` | A playing stream: states, position and packet timer |
| `src/capture.rs` | A recording stream |
| `src/packets.rs` | The buffers Windows shares with both kinds of stream |
| `src/cable.rs` | The way from the speaker to the microphone, with its lock and memory |
| `src/reader.rs` | The private device and its pending reads |
| `src/format.rs` | The audio formats and the kernel streaming GUIDs |
| `src/acx.rs`, `src/wdf.rs` | ACX and WDF helpers for Rust |
| `packet-clock/` | Clock and packet arithmetic, and the inside of a cable; needs no WDK |
| `cables/` | The library `audio-cables` and the tool `audio-cable` |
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
