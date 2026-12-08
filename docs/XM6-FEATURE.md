# The XM6 spatial engine in this fork

This fork adds the **XM6 360 spatial engine** pipeline, **96 kHz band-limited resampling**,
**profile purpose metadata**, and **automatic PC speaker mute** on top of upstream **BlueCaster v3.1.3**
(native GPUI desktop UI, MSVC toolchain). Audio captured by BlueCaster can be processed by a
spatial engine stage before Bluetooth encoding, so headphones receive a binaural 360 mix instead
of plain stereo.

It is the Windows port of the chain used on Linux: Sony's 360RA spatial chain (Music upmix →
virtualizer → UPL → limiter) with `WH-1000XM6` bass/speaker correction (`Sony XM6` / `AutoEQ`),
plus an alternative **Upmixer** stage with live controls (`center_focus`, `ambience_spread`, and
speaker correction).

## What the user sees

- **Home & Tray Flyout** (`DeviceEffects` in `app/src/ui/src/ui/spatial.rs`):
  - Quick segmented switch between **Sony** (`profile.spatial_sony`), **Upmixer** (`profile.spatial_upmixer`), and **Off** (`profile.spatial_off`), plus a status badge on the active device card.
  - **Profile** switcher when multiple profiles exist for the device, and **Stage** selector when the chosen family has multiple stages (`Sony — المرجع القياسي`, `Sony XM6 BA`, `Sony HPP (بدون تصحيح)`, `Sony HPS`, `Upmixer`).
  - Inline stage controls (sliders and speaker-correction selector) when a stage declares them.
- **Codecs** (`SpatialStage` in `app/src/ui/src/ui/spatial.rs`):
  - Full spatial engine settings per device profile: family mode, stage selection, custom **Engine folder** (`spatial_engine_registry`), and the **Effect controls...** dialog (`SpatialControls`).
- **Command line** (`app/src/core/src/cli.rs`):
  - `bluecaster-core.exe --cli ... --spatial <exe>` enables a spatial engine stage in headless CLI mode (combine with `--rate 96000` for 96 kHz resampling around the 48 kHz engine).

The stage list is read from the configured stage folder (`%APPDATA%\BlueCaster\stages` when
installed by `tools/xm6/restore.ps1`, or `%APPDATA%\BlueCaster\engines` as the default fallback
when `spatial_engine_registry` is empty; legacy `%APPDATA%\A2DPWB` paths are automatically rebased
on load). Each stage is a subfolder containing an executable/runtime and a `manifest.json`
declaring its `label`, `family` (`sony` / `upmixer`), command line, and optional `controls`.
Per-profile control overrides are stored under `%APPDATA%\BlueCaster\spatial\<profile>.json`.

## How it is wired

```
capture (48 kHz or 96 kHz)
   → [Downsample2: 96 kHz → 48 kHz]  only when capture is 96 kHz (127-tap Kaiser FIR)
   → spatial engine (child process, 1024-frame blocks, 48 kHz stereo float32)
   → [Upsample2: 48 kHz → 96 kHz]    only when capture is 96 kHz
   → v3.1.3 pipeline (EQ / Crossfeed / channel mix / swap)
   → encoder → LDAC / LHDC V5 / aptX Adaptive / SSC / AAC / SBC …
```

- **Isolated child process**: The engine runs as a separate process over stdin/stdout pipes, so it
  cannot crash BlueCaster and can be updated without recompiling.
- **Graceful fallback**: If the engine fails to start or exits unexpectedly, audio passes through
  unchanged and the failure is logged—a broken stage never kills the stream.
- **Zero-reconnect parameter updates**: Changing stage controls restarts the stage process in the
  background (`StageUpdate` / `PENDING_STAGE`) and swaps it seamlessly in `encode_thread` without
  dropping the Bluetooth link.
- **48 kHz engine + 96 kHz transport**: The engine always runs at **48 kHz / 1024 frames** (~21 ms
  block latency). For 96 kHz Bluetooth transports, `resample.rs` performs a band-limited 2:1
  downsample before the engine and upsample after it (check the log for
  `capturing at 96000 Hz, resampling around the 48000 Hz engine`).
- **PC Speaker Auto-Mute**: While BlueCaster is streaming, `crates/core/src/speakers.rs` mutes the
  default Windows playback endpoint so system loopback audio is heard only in the headphones, and
  unmutes it when returning to `Idle` or `Error`.

## Where the code is

| Path | Responsibility |
|---|---|
| `app/src/crates/ipc/src/{protocol.rs,access.rs}` | `Profile` spatial/purpose fields, `SpatialEngine`/`SpatialControls` types, `spatial.*` IPC methods & TypeScript bindings (`app/src/crates/ipc/bindings/`) |
| `app/src/crates/core/src/spatial.rs` | Stage discovery, manifests, controls, per-profile config storage, launch configuration |
| `app/src/crates/core/src/speakers.rs` | Automatic PC default-speaker mute while streaming (`service.rs`) |
| `app/src/crates/pipeline/src/spatial.rs` | Child process driver: stereo f32 PCM in/out, block buffering, restart on reset |
| `app/src/crates/pipeline/src/resample.rs` | Band-limited 2:1 windowed-sinc FIR down/up sampler around the 48 kHz engine |
| `app/src/crates/pipeline/src/lib.rs` | `encode_thread` spatial/resampler hook + background stage warming (`request_stage`) |
| `app/src/crates/ui-model/src/spatial.rs` | Shared UI model logic (`SpatialMode`, stage/control labels, folder helpers) |
| `app/src/ui/src/ui/spatial.rs` | GPUI `DeviceEffects`, `SpatialStage`, and `SpatialControls` modal (mounted in `screens/home.rs`, `screens/flyout.rs`, `screens/codecs.rs`) |
| `tools/xm6/` | Stage restore (`restore.ps1`), upstream sync (`sync_upstream.py`, `apply-upstream.ps1`), state file |

## Installing the stages on a machine

The stage binaries and the Upmixer runtime are **not** in this repository (they belong to
the private engine repository `Akramx15/xm6-spatial-linux`, which also holds the Sony profile material).

```powershell
powershell -ExecutionPolicy Bypass -File tools/xm6/restore.ps1
```

It clones the engine repository, installs the prebuilt stages into
`%APPDATA%\BlueCaster\stages`, builds `%APPDATA%\BlueCaster\runtime\upmixer-venv`, rewrites
`%APPDATA%\BlueCaster\profiles.json`, and verifies every stage byte-for-byte against its recorded PCM.

## Limits worth knowing

- **48 kHz engine**: A 96 kHz capture is resampled twice (`96 → 48 → 96 kHz`); the Bluetooth transport
  runs at 96 kHz while the engine's internal rate stays 48 kHz.
- **Latency**: The engine adds one block (1024 frames ≈ 21.3 ms at 48 kHz) plus ~1.3 ms round-trip
  group delay from the FIR resamplers when running at 96 kHz.
- **Stage layout is user data**: `%APPDATA%\BlueCaster\stages` is not tracked in git. Losing it
  only requires re-running `tools/xm6/restore.ps1`.
- **The Upmixer runtime** is a Python 3.12+ virtual environment with pinned packages
  (`numpy==2.3.5`, `scipy==1.16.3`, `soundfile==0.13.1`) managed by `restore.ps1`.

## Building & Upstream Sync

- Build with MSVC (Rust 1.90+, Visual Studio 2022+ C++ desktop workload; no Node.js or pnpm):
  `cargo build --release --locked -p bluecaster-core-exe -p bluecaster-driver -p bluecaster-ui`
- Syncing with upstream `SeiyaFunaokaJP/BlueCaster`: see [docs/UPSTREAM-SYNC.md](UPSTREAM-SYNC.md).
