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

> **Status for developers:** the cable works in a test VM on Windows 11, also
> with 64 cables. See [Test results](#test-results). Windows 10, ARM64 and a
> real PC are untested. BlueCaster does not use the driver yet.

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
Windows' driver store. Commands that change a cable need an elevated prompt.

| Command | What it does |
|---|---|
| `list` | Lists the cables with their number, name and sample rate |
| `add [<name>]` | Adds a cable |
| `remove <number>` | Removes a cable |
| `rename <number> <name>` | Renames a cable and restarts it |
| `rate <number> <Hz>\|all` | Limits both ends to one sample rate, or offers all of them again. Restarts the cable and gives it new endpoints |
| `status <number>` | Shows what plays and records, and whether audio was lost |
| `remove-all` | Removes all cables and what Windows recorded about them |

A change to one cable does not interrupt the others. If a program is using the
cable, a new name or rate only takes effect after Windows restarts.

**After `rate` or a driver update, choose the cable again** in Windows' sound
settings and in your apps. Windows then treats its speaker and microphone as new
devices.

Other programs can use the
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
.\vm.ps1 install -Driver audio       # sign, copy, add the first cable or update all
.\vm.ps1 verifier on -Driver audio   # restarts the guest
.\vm.ps1 run 'C:\bc-test\audio\audio-check.exe play exclusive event 60'
.\vm.ps1 run 'C:\bc-test\audio\audio-cable.exe add Second'
.\vm.ps1 remove -Driver audio        # remove all cables and the package
```

`vm.ps1` needs both tools in the guest: list `audio-check.exe` and
`audio-cable.exe` under `AudioAppFiles` in `vm.config.psd1`.

The [VM checklist](../../docs/virtual-audio-driver-dev.md#vm-checklist) lists what
is still open.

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
| `both` with the options of `play` | `compare` and `loop` at the same time |
| `record` with the options of `play` | Records without playing, and compares the length with the PC's clock |
| `misuse` | Sends requests the driver must refuse, tries a second reader, and cancels pending reads 200 times |
| `abandon` | Exits with reads pending |
| `meter <seconds>` | Shows the loudest sample any program plays |
| `cycle <times>` | Opens, starts, stops, resets and closes streams of every kind |
| `stalls <seconds>` | Shows how often the PC itself stands still. Needs no audio device |

With several cables, set `AUDIO_CHECK_CABLE` to the number of the one to test. To
run a test on another audio device, set `AUDIO_CHECK_DEVICE` to a part of its
name. If audio is lost, run `stalls` before you look for a bug in the driver.

## Test results

Windows 11 build 26300.10251 in VMware on 2026-12-24, with the standard checks
and I/O verification of Driver Verifier on from the first load. Windows used 4
virtual processors. The driver caused no blue screen and no hang.

Nobody was signed in to the guest. This limits what we know about shared mode;
see [Not tested](#not-tested).

### The cable

| Test | Result |
|---|---|
| Speaker and microphone appear | Yes, with the cable's name and 48 kHz as the engine's format |
| Speaker to microphone, all 12 formats, event-driven and timer-driven, 2 s each | All frames identical |
| The same with 48 kHz, 24-bit, 60 s, event-driven | All frames identical in one run of four. The others lost audio, see [Lost audio in the VM](#lost-audio-in-the-vm) |
| 3 ms period, 10 to 20 s | Timer-driven: all frames identical. Event-driven: identical in one run of four |
| Delay from the program's write to the recording, 10 ms period | Event-driven 10 to 21 ms, timer-driven 103 to 118 ms (medians of the runs) |
| The same with a 3 ms period, event-driven | 2.6 to 6 ms |
| Private device and microphone at the same time, timer-driven, 20 s | All frames identical at both ends |
| Recording at 44.1 kHz while 48 kHz plays | A new recording is refused. One that runs already gets silence, and `status` shows both rates |
| Record silence, event-driven | 15 s keep pace with the PC's clock. In 20 minutes, 1.07 s was missing, see [Lost audio in the VM](#lost-audio-in-the-vm) |
| Shared mode, playing and recording, all rate settings | Runs without a glitch. The samples are not compared |

### Several cables

| Test | Result |
|---|---|
| 2 and 3 cables with different formats at the same time | All frames identical |
| 8 cables at the same time, 5 runs of 8 s | All frames identical. A sixth run lost audio on two cables while the test programs were starting |
| 16 cables at the same time, 8 s | All frames identical |
| Add, rename, limit and remove other cables while one plays for 30 s | The playing cable's frames are all identical |
| Rename or limit a cable while it plays | It plays on. The tool says that Windows has to restart |
| Remove a cable while a program uses it | The removal waits until the program is done |
| Disable a cable while it plays, or while its private device is open | Windows asks for a restart, and the cable plays on |
| Disable and enable an idle cable | 5 times |
| Restart Windows | Same numbers, names, rates and endpoint IDs |
| Update the driver | Same numbers, names and rates, **but new endpoint IDs** |
| Add 64 cables | All work, including the first and the last at the same time |
| Remove all cables | No device and no endpoint left; the driver unloads |

Adding a cable usually took 0.6 to 0.7 s, and both endpoints were ready after 1.5
to 2.5 s. The slowest one we noted took 5 s. With 64 cables:

- `audio-cable list` took 0.03 s.
- All 128 endpoints were ready when we first looked, 58 s after a restart.
- Windows used about 19 MB more non-paged memory than with 4 cables. Driver
  Verifier was on.
- Removing one cable took about 0.5 s.

### Playback and the private device

| Test | Result |
|---|---|
| Exclusive mode, event-driven, 20 s | 0.05 ppm off the PC's clock, no glitch |
| Shared mode, event-driven, 20 s | 0.00 ppm, no glitch |
| Speaker to the private device, all 12 formats, event-driven and timer-driven, 2 s each | All frames identical |
| The same with 48 kHz, 24-bit, event-driven, 60 s | All frames identical in an earlier session. In this one, all five runs had gaps |
| Pause and resume | All frames identical |
| Delay from the program's write to the reader, event-driven | 0.04 to 0.18 ms (medians of the runs) |
| Requests with a wrong code or size, second reader | Refused |
| Program ends with reads pending | No problem, 9 times |
| Open, start, stop, reset, close | 15 rounds of every kind of stream |

### Lost audio in the VM

Event-driven runs of 20 s or more often lost audio in the VM. No sample
ever had a wrong value. Some arrived too late, and the recording had silence or
a jump there.

The VM itself stands still at times. `audio-check stalls` measures this without
any audio. Each time, all four processors stop together.

| `stalls` | 10 ms or more | Longest |
|---|---|---|
| 60 s, driver not loaded, two runs | 4 and 7 times | 17 ms |
| 70 s, while recording silence | 11 times | 85 ms; the recording lost 12 packets |
| 70 s, while recording silence, second run | 6 times | 29 ms; the recording lost 4 packets |

An event-driven program has 10 ms for each packet, so it loses audio when the VM
stops for longer. The stops also happen without the driver. We have not proven
that they cause every loss. A long run on a real PC has to show that.

Windows does not tell a recording program about such a loss: the recording is
just shorter.

### Not tested

- **The samples in shared mode.** With nobody signed in, Windows plays silence
  for every program. To test this, sign in to the guest and run
  `audio-check.exe loop shared event 60`.
- **The default device after a restart**, and Windows' sound settings with many
  cables. Both need someone signed in.
- **Protected audio.** The driver sends silence for a stream that Windows marks
  as protected, but we had no such stream.
- **Sleep and wake-up.**
- **Runs of several hours.**
- **Windows 10, ARM64 and a real PC.**

### Two hangs of the guest

In earlier sessions, the guest froze twice, without a blue screen or a crash
dump. It has not happened again since.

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
