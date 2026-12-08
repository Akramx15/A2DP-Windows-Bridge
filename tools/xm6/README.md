# The XM6 spatial engine on Windows (BlueCaster v3.1.3+)

This fork carries a private Sony 360RA chain (seven-plane upmix, HPP/HPS profiles,
XM6 bass correction) driven by BlueCaster as a child process, plus an Upmixer stage
that exposes live effect controls and a 96 kHz band-limited resampler. Three tools
keep the fork portable and easy to update:

| Tool | When to run it |
|---|---|
| `restore.ps1` | On a fresh machine, or after deleting the local working copies. Recreates the stages, the pinned Upmixer runtime, and points `profiles.json` at them. |
| `sync_upstream.py` | Supported upstream merge harness (`SeiyaFunaokaJP/BlueCaster` tag → `feat/xm6`). Resolves `app/lang/*.json` and `app/src/crates/ipc/bindings/*.ts`, runs MSVC gates, and updates `STATE.json`. |
| `apply-upstream.ps1` | PowerShell helper to merge a new upstream tag, build the three MSVC release binaries, install them to `%LOCALAPPDATA%\BlueCaster`, and run the stage verifier. |

## A new upstream release

Recommended merge workflow on `feat/xm6`:

```powershell
python tools/xm6/sync_upstream.py
```

Or to merge, build with MSVC, and install to `%LOCALAPPDATA%\BlueCaster` in one step:

```powershell
powershell -ExecutionPolicy Bypass -File tools/xm6/apply-upstream.ps1
```

Useful switches for `apply-upstream.ps1`: `-Tag v3.1.3`, `-Test` (run `cargo fmt`,
`clippy`, `cargo test --workspace --locked`, and `tools/check_lang.py`),
`-SkipBuild` (git work only), `-SkipInstall`.

BlueCaster v3.1.3 uses a native **GPUI** window (`bluecaster-ui`) and builds cleanly
with the standard **MSVC** toolchain (Visual Studio 2022+ with the C++ desktop workload,
Rust 1.90+). No Node.js, pnpm, WebView2, or MinGW/GNU toolchain is required.

## After deleting everything

The app's stages, the Upmixer runtime, and the engine build outputs are *not* in the
git history of this repository. They are reproduced from the private engine repository:

```powershell
powershell -ExecutionPolicy Bypass -File tools/xm6/restore.ps1
```

Needs: `git`, `gh` (the engine repository is private), Python 3.12+, network for the
three pinned Python packages (`numpy==2.3.5`, `scipy==1.16.3`, `soundfile==0.13.1`).
It clones both repositories when missing, installs the prebuilt stages into
`%APPDATA%\BlueCaster\stages`, builds `%APPDATA%\BlueCaster\runtime\upmixer-venv`,
rewrites `%APPDATA%\BlueCaster\profiles.json`, and verifies all five stages byte-for-byte
against their recorded PCM.

## What is where

| Thing | Location | In git? |
|---|---|---|
| App fork (this repository) | `Akramx15/A2DP-Windows-Bridge` (`feat/xm6`) | yes |
| Upstream repository | `SeiyaFunaokaJP/BlueCaster` | — |
| Engine sources, `win_compat`, prebuilt stages, PCM verifier | `Akramx15/xm6-spatial-linux` → `engine/win-port/` | yes (private) |
| User Sony assets, `private/` work, dev venv | `xm6-spatial-linux/private/` | no (git-ignored, user data) |
| Installed binaries | `%LOCALAPPDATA%\BlueCaster` (`bluecaster.exe`, `bluecaster-core.exe`, `bluecaster-driver.exe`) | no |
| Stage binaries in use | `%APPDATA%\BlueCaster\stages` | copy of the prebuilt set |
| Upmixer interpreter | `%APPDATA%\BlueCaster\runtime\upmixer-venv` | rebuilt from pins |
| Rust build cache | `target/` | no, rebuilt by cargo |

## Verification gates

```powershell
cargo check --workspace --locked
cargo test --workspace --locked
python tools/check_lang.py
```

On the machine that owns the stages, also run `engine/win-port/qa/verify_win_pcm.py`
in the engine repository. It strips extra toolchains from `PATH` and checks every stage
byte-for-byte against its recorded PCM hashes.
