# BlueCaster — XM6 Spatial Edition

**Hi-Fi Bluetooth audio for Windows, with the XM6 360 Spatial Engine.** BlueCaster turns your Bluetooth adapter into a Hi-Fi audio transmitter for codecs Windows does not support on its own—including **LDAC @ 96 kHz**, **LHDC V5 @ 192 kHz**, **aptX Adaptive**, **SSC**, and **LE Audio (LC3)**—built on BlueCaster v3.1.3's native **GPUI** Windows UI (no WebView2 or Node.js) plus a **Sony 360RA / Upmixer spatial audio pipeline**, **96 kHz band-limited resampling**, and **automatic PC speaker mute**.

- **Works with the Bluetooth you already have.** A dedicated USB Bluetooth dongle works best, and built-in Intel, Realtek, or MediaTek USB adapters also work. One click switches the adapter to WinUSB, and one click gives it back to Windows.
- **Native GPUI interface (v3.1.3).** Fast, hardware-accelerated Rust desktop window (`bluecaster.exe`) and tray flyout—zero WebView2 overhead.
- **Built-in XM6 360 Spatial Engine.** Process captured desktop/app audio through the Sony 360RA chain (`WH-1000XM6` bass/speaker correction, personal HPP/HPS profiles) or the tunable Upmixer stage before encoding.
- **A headset mic that stays out of the way.** In **Auto** mode, the headset microphone turns on only while an app is recording, with built-in noise suppression, gain control, and noise gate.

![BlueCaster's Codecs screen, streaming LDAC 990 kbps / 96 kHz to Sony WH-1000XM4, with its card above Windows Quick Settings](docs/images/app_sample.png)

**[Download Portable Release](https://github.com/Akramx15/A2DP-Windows-Bridge/releases)** (`BlueCaster-v3.1.3-xm6.1-win64-portable.zip`) | **[XM6 Feature Guide](docs/XM6-FEATURE.md)** | **[Upstream BlueCaster Docs](https://seiyafunaokajp.github.io/BlueCaster/)**

---

## BlueCaster XM6 Spatial Edition

### What the XM6 Fork Adds over Upstream BlueCaster v3.1.3

| Feature | Details |
|:--|:--|
| **XM6 360 Spatial Engine** | Runs captured audio through an isolated child-process stage (`Sony — المرجع القياسي`, `Sony XM6 BA`, `Sony HPP`, `Sony HPS`, or `Upmixer`) in 48 kHz stereo float32 (1024-frame blocks) before Bluetooth encoding. If a stage is unavailable or exits, audio passes through safely without dropping the stream. |
| **96 kHz Band-Limited Resampler** | Keeps 96 kHz capture and transport active for high-rate codecs (such as **LDAC 96 kHz** or **aptX Adaptive 96 kHz**) by downsampling 2:1 into the 48 kHz engine and upsampling back to 96 kHz using 127-tap windowed-sinc Kaiser FIR filters (22 kHz cutoff). |
| **Live Stage Controls & Profile Purpose** | Switch between **Sony**, **Upmixer**, and **Off** directly from **Home**, the **Tray Flyout**, or **Codecs**. Adjust `center_focus`, `ambience_spread`, and speaker correction (`None`, `Sony XM6`, `AutoEQ`) with zero-reconnect stage restarts, and tag profiles with purpose/notes. |
| **PC Speaker Auto-Mute** | Automatically mutes your default Windows playback speakers while streaming to headphones and unmutes them when the stream stops or disconnects, so system loopback audio stays private. |
| **CLI Spatial Mode** | Run headless via `bluecaster-core.exe --cli ... --spatial <exe>` (combine with `--rate 96000` to engage the 96 kHz resampler). |

### System Requirements

- **Operating System**: **Windows 10 (22H2 or later)** or **Windows 11**, **x64** or **ARM64** *(per-app capture requires Windows 10 2004+; ARM64 and Windows 10 have less real-hardware testing upstream)*.
- **Bluetooth Adapter**: A **USB Bluetooth adapter** controlled via **WinUSB**. A dedicated USB dongle is recommended so Windows keeps its built-in Bluetooth for mice, keyboards, and phone sync.
- **Optional (for the Upmixer stage)**: Python 3.12+ virtual environment (set up automatically by `tools/xm6/restore.ps1`).

### Download & Installation (Windows Portable)

1. **Download the release archive**:
   Grab **`BlueCaster-v3.1.3-xm6.1-win64-portable.zip`** (and optionally `SHA256SUMS.txt` to verify integrity) from the **[GitHub Releases](https://github.com/Akramx15/A2DP-Windows-Bridge/releases)** page.
2. **Extract to one folder**:
   Unzip all files into a dedicated directory—recommended: `%LOCALAPPDATA%\BlueCaster`—keeping **`bluecaster.exe`**, **`bluecaster-core.exe`**, and **`bluecaster-driver.exe`** together in the same folder.
3. **First-run setup**:
   Launch `bluecaster.exe`. In the Setup Wizard, choose your Bluetooth adapter and click **Set up this adapter** (Windows prompts once for administrator permission to assign WinUSB and load Realtek firmware if needed), then pair/connect your headphones.
4. **Install the spatial stages (`%APPDATA%\BlueCaster\stages`)**:
   The private Sony 360RA binaries and Upmixer runtime are **not** bundled in the public portable zip. On an authorized machine (requires GitHub CLI `gh` authenticated to `Akramx15/xm6-spatial-linux` and Python 3.12+), run:
   ```powershell
   powershell -ExecutionPolicy Bypass -File tools/xm6/restore.ps1
   ```
   This installs the stages into `%APPDATA%\BlueCaster\stages`, creates `%APPDATA%\BlueCaster\runtime\upmixer-venv`, updates `%APPDATA%\BlueCaster\profiles.json`, and verifies every stage byte-for-byte. You can also set a custom **Engine folder** in **Codecs**, or place stage folders in `%APPDATA%\BlueCaster\engines`.

### How to Use the Spatial Engine

1. **From Home or the Tray Flyout**: Pick a profile and choose **Sony**, **Upmixer**, or **Off** directly on the device card. When multiple stages or Upmixer controls exist, pick the stage (`Sony — المرجع القياسي`, `Sony XM6 BA`, `Sony HPP`, `Sony HPS`, `Upmixer`) and adjust sliders/corrections right on the card.
2. **From Codecs**: Configure the device's **XM6 360 spatial engine**, change or save the **Engine folder**, and click **Effect controls...** to edit stage settings.
3. **From the Command Line**:
   ```powershell
   bluecaster-core.exe --cli -d <DEVICE_ADDR> -c ldac --rate 96000 --spatial "%APPDATA%\BlueCaster\stages\sony-native-reference\sony_native_stream.exe"
   ```

---

## الشرح السريع بالعربية (Arabic Quick-Start)

**BlueCaster XM6 Spatial Edition** هو نسخة مطوّرة فوق مشروع **BlueCaster v3.1.3** لنقل الصوت عبر البلوتوث بجودة **Hi-Fi** على نظام ويندوز (مثل **LDAC 96 kHz** و **LHDC V5 192 kHz** و **aptX Adaptive** و **SSC** و **LE Audio**)، مع واجهة **GPUI** أصلية وسريعة بدون الحاجة إلى WebView2 أو Node.js، ومُدمَج معها:

- **محرك الصوت المحيطي XM6 360**: تشغيل سلسلة **Sony 360RA** (`Sony — المرجع القياسي` و `Sony XM6 BA` و `Sony HPP` و `Sony HPS`) أو مرحلة **Upmixer** كعملية منفصلة بدقة `48 kHz / 32-bit float` قبل التشفير، مع إمكانية تعديل **تركيز الوسط** و**انتشار الأجواء** و**تصحيح السماعة** (`بدون تصحيح` / `Sony XM6` / `AutoEQ`) مباشرة من البطاقة.
- **مُعيد التشكيل 96 kHz (`Resampler`)**: يحافظ على التقاط وإرسال الصوت بتردد **96 kHz** (مثل LDAC 96 kHz) عبر خفض التردد إلى `48 kHz` للمحرك ثم رفعه مجدداً إلى `96 kHz` دون فقدان جودة النطاق المسموع.
- **كتم سماعات الكمبيوتر تلقائياً**: يكتم صوت سماعات الجهاز الافتراضية تلقائياً أثناء البث إلى السماعة ويعيده عند الإيقاف أو الفصل.

### متطلبات التشغيل
- **النظام**: **Windows 10 (22H2 فأحدث)** أو **Windows 11** (معمارية **x64** أو **ARM64**).
- **البلوتوث**: محول بلوتوث USB (يُفضَّل دونجل USB مخصص) يتم تحويل تعريفه إلى **WinUSB** من داخل التطبيق بضغطة زر (ويمكن استعادة التعريف الأصلي لويندوز في أي وقت).

### التحميل والتثبيت
1. حمّل ملف **`BlueCaster-v3.1.3-xm6.1-win64-portable.zip`** من صفحة **[Releases](https://github.com/Akramx15/A2DP-Windows-Bridge/releases)**.
2. فك الضغط في مجلد واحد مثل `%LOCALAPPDATA%\BlueCaster` مع إبقاء الملفات الثلاثة معاً (`bluecaster.exe` و `bluecaster-core.exe` و `bluecaster-driver.exe`).
3. شغّل **`bluecaster.exe`**، واختر محول البلوتوث في معالج الإعداد ثم اضغط **Set up this adapter** لمنحه صلاحية WinUSB وتوصيل السماعة.
4. **إعداد مراحل الصوت المحيطي (`%APPDATA%\BlueCaster\stages`)**: ملفات مراحل Sony و Upmixer ليست مضمنة داخل الملف المضغوط العام. لاستعادتها تلقائياً على جهاز مخوّل، نفّذ في PowerShell:
   ```powershell
   powershell -ExecutionPolicy Bypass -File tools/xm6/restore.ps1
   ```
   سيقوم السكربت بنسخ المراحل إلى `%APPDATA%\BlueCaster\stages`، وإنشاء بيئة Python لـ Upmixer في `%APPDATA%\BlueCaster\runtime\upmixer-venv`، وتحديث `profiles.json`، والتحقق من تطابق الإخراج الصوتي بتّاً ببت.

### البناء من المصدر (للمطورين)
يتطلب فقط **Rust 1.90+** و **Visual Studio 2022+** (أو MSVC Build Tools مع C++ desktop workload) و **Git** و **Python 3.11+** (لا يتطلب Node.js أو pnpm):
```powershell
git clone --recursive https://github.com/Akramx15/A2DP-Windows-Bridge.git
cd A2DP-Windows-Bridge
git checkout feat/xm6
cargo build --release --locked -p bluecaster-core-exe -p bluecaster-driver -p bluecaster-ui
```

---

## Upstream BlueCaster v3.1.3 Features

- **GPUI Native UI**: Rewritten in Rust with GPUI—faster startup, crisp native Windows 11 styling, and zero WebView2 dependency.
- **Codec Support**: LHDC V5, LDAC, aptX Adaptive, Opus (Android / Opus 05), aptX HD, aptX, aptX Low Latency, AAC, SBC XQ, SBC, FastStream, **SSC (Samsung Scalable / Seamless Codec)**, and **LE Audio (LC3 / LC3 LL)** available directly without developer-mode gating (plus experimental **Auracast** broadcast & matrix mixer in developer mode).
- **16-Band Parametric Equalizer & Crossfeed**: Live per-device 16-point EQ (with Equalizer APO export) and speaker-like Crossfeed (in developer mode and the tray flyout).
- **Sony WF-1000XM6 & Hardware Improvements**: Includes upstream v3.1.3 LE Audio scan/identity/CSIP/CIS timing fixes (such as Sony WF-1000XM6 handling), DPAPI link-key encryption, and improved adapter/firmware bringup.
- **Capture Modes**: All system audio (loopback), a virtual audio device (Hi-Fi Cable / VB-CABLE), or a single application (Windows 10 2004+ / Windows 11).
- **Headset Microphone**: Classic HFP/mSBC/LC3-SWB and LE Audio microphone forwarding to a virtual cable with noise suppression, gain, and noise gate.
- **Runs in the Tray & Diagnostics**: Background streaming with auto-reconnect, volume sync, AVRCP media buttons, AFH Wi-Fi avoidance, link quality graphs, HCI capture (`.pklg`), and diagnostic bundles.
- **12 Languages**: English, Japanese, Chinese (Simplified / Traditional), Korean, German, French, Spanish, Ukrainian, Russian, Turkish, and Brazilian Portuguese.

## Codecs

| Codec | Bitrate | Sample rate | Bit depth |
|-------|---------|-------------|-----------|
| LHDC V5 | 400–1000 kbps, ABR 160–400 | 44.1–192 kHz | 16/24 bit |
| LDAC | 330/660/990 kbps | 44.1–96 kHz | 16/24/32 bit |
| aptX Adaptive | 265/427 kbps (96 kHz: 646) | 48/96 kHz | 24 bit |
| Opus (Android) | 256 kbps | 48 kHz | 16 bit |
| aptX HD | 576 kbps | 44.1/48 kHz | 24 bit |
| aptX | 352/384 kbps | 44.1/48 kHz | 16 bit |
| aptX Low Latency | 352 kbps | 44.1/48 kHz | 16 bit |
| AAC | up to 256 kbps | 44.1/48 kHz | 16 bit |
| SBC XQ | up to 552 kbps | 44.1/48 kHz | 16 bit |
| SBC | up to ~345 kbps | 44.1/48 kHz | 16 bit |
| FastStream | 198/216 kbps | 44.1/48 kHz | 16 bit |
| SSC (Samsung) | 192 kbps (96 kHz: 584) | 44.1/48/96 kHz | 16/24 bit |
| LC3 / LC3 LL (LE Audio, exp.) | 32–124 kbps / ch | 16/24/32/48 kHz | 16 bit |

## Why does BlueCaster take over a whole adapter?

Windows loads only kernel drivers signed through Microsoft, which requires an EV code-signing certificate. Instead, BlueCaster assigns Microsoft's own signed **WinUSB** driver to the Bluetooth adapter and runs the BTstack Bluetooth stack in user mode.

> **Warning:** While WinUSB is assigned, Windows' own Bluetooth cannot use that adapter. **Adapters > Restore original driver** returns the adapter to Windows at any time.

## Building from Source

## Building from Source

Requirements: **Rust** 1.90+, **Visual Studio 2022+** (or Build Tools) with the **Desktop development with C++** (MSVC) workload, **Git**, **PowerShell 7**, and **Python 3.11+** (for `tools/check_lang.py`). No Node.js or pnpm is required.

```powershell
git clone --recursive https://github.com/Akramx15/A2DP-Windows-Bridge.git
cd A2DP-Windows-Bridge
git checkout feat/xm6
pwsh ./build.ps1                      # bluecaster.exe, bluecaster-core.exe, bluecaster-driver.exe in target/release/
pwsh ./build.ps1 -Test                # also runs fmt, clippy -D warnings, cargo test --workspace, check_lang.py
pwsh ./build.ps1 -Release -Arch x64   # installer and portable zip (-Arch arm64 for ARM64)
```

Double-clicking `build.bat` runs `build.ps1`. See [docs/building.md](docs/building.md) and [docs/XM6-FEATURE.md](docs/XM6-FEATURE.md) for architecture details, and [docs/UPSTREAM-SYNC.md](docs/UPSTREAM-SYNC.md) for syncing with upstream `SeiyaFunaokaJP/BlueCaster`.

The nRF5340 DK firmware for Auracast is a separate nRF Connect SDK project: see [tools/nrf5340-hci](tools/nrf5340-hci/README.md).

## License

The BlueCaster source code is dual-licensed under the **Apache License 2.0** ([LICENSE-APACHE](LICENSE-APACHE)) or the **MIT License** ([LICENSE-MIT](LICENSE-MIT)), at your option. See [LICENSE](LICENSE).

> **Important:** The distributed programs include [BTstack](https://github.com/bluekitchen/btstack), whose license allows use and redistribution only for **personal, non-commercial purposes** ("solely for personal benefit and not for any commercial purpose or for monetary gain"). Commercial licenses are available from BlueKitchen GmbH.

Third-party libraries (BTstack, libldac, libopenaptx, fdk-aac, the LHDC V5 encoder, libopus, the SSC encoder, GPUI, and others) come under their own licenses; see [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
