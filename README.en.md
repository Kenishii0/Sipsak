<p align="center">
  <img src="ui/sipsak-logo.png" alt="Şipşak logo" width="96" height="96" />
</p>

<h1 align="center">Şipşak</h1>

<p align="center">
  A fast, lightweight video, audio, and GIF downloader for Windows with a companion browser extension.<br/>
  <strong>Tauri v2 &amp; Rust</strong> · <strong>yt-dlp</strong> · <strong>FFmpeg</strong>
</p>

<p align="center">
  <a href="https://github.com/Kenishii0/Sipsak">Türkçe</a> · <strong>English</strong>
</p>

<p align="center">
  <a href="https://github.com/Kenishii0/Sipsak/releases/latest"><img src="https://img.shields.io/github/v/release/Kenishii0/Sipsak?label=release&amp;color=6e1420" alt="Latest release" /></a>
  <a href="https://github.com/Kenishii0/Sipsak/releases"><img src="https://img.shields.io/github/downloads/Kenishii0/Sipsak/total?label=downloads&amp;color=12804a" alt="Total downloads" /></a>
  <a href="https://www.virustotal.com/gui/file/24f4e94ba1abe2a3630b570bae0ca1540f9bec8ecf9fcb79106a1a95fdb31585"><img src="https://img.shields.io/badge/VirusTotal-1%2F66%20(false%20positive)-12804a?logo=virustotal&amp;logoColor=white" alt="VirusTotal" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6?logo=windows&amp;logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/Tauri%20v2-Rust-24C8DB?logo=tauri&amp;logoColor=white" alt="Tauri v2 &amp; Rust" />
  <img src="https://img.shields.io/badge/language-TR%20%7C%20EN-5b6673" alt="TR | EN" />
</p>

<p align="center">
  <a href="https://github.com/Kenishii0/Sipsak/releases/latest"><strong>Download Latest (.exe)</strong></a>
  &nbsp;·&nbsp;
  <a href="https://kenishii0.github.io/Sipsak/"><strong>Website</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Kenishii0/Sipsak/issues"><strong>Report an Issue</strong></a>
</p>

---

<!--
Uncomment after placing screenshots inside docs/assets/:

<p align="center">
  <img src="docs/assets/demo.gif" alt="Şipşak demo" width="820" />
</p>
<p align="center">
  <img src="docs/assets/screenshot-dark.png" alt="Dark theme" width="49%" />
  <img src="docs/assets/extension.png" alt="Browser extension" width="49%" />
</p>
-->

> **Transparency note:** Roughly 99% of this project's code was written with AI assistance. Feature decisions, testing, and daily use are handled by me. If you spot a bug or have a cleaner approach, feel free to open an [issue](https://github.com/Kenishii0/Sipsak/issues) or a pull request.

## Features

| Area | Details |
| --- | --- |
| **Supported sites** | YouTube (videos &amp; Shorts), TikTok, Instagram, X, Reddit, and generic HTML5 video sites |
| **Formats &amp; options** | **Video (MP4)** (up to 4K quality &amp; FPS), **Audio (MP3)**, **GIF**, trimming, and subtitles |
| **Smart compression** | `H.264` / `H.265` encoding — CRF and 2-pass target MB modes with live size estimation |
| **Queue &amp; library** | Live preview, pause / resume / cancel / retry controls, and a built-in **History** library |
| **Browser extension** | On-page download buttons, per-site toggles, connection status, live progress/speed/ETA, and appearance/blur settings |
| **Themes &amp; UX** | 8 preset themes + custom accent color, TR/EN interface, system tray, and silent start with Windows |
| **Setup &amp; maintenance** | Automatic `yt-dlp` / `ffmpeg` (optional `deno`) setup, in-app auto-updater, and first-run VP9/AV1/HEVC + player check |

## Installation

### Desktop app
1. Download and run the latest `.exe` installer from the [Releases](https://github.com/Kenishii0/Sipsak/releases/latest) page.
2. The first-run wizard walks through **language selection**, **browser extension path**, and **codec/player checks**.

### Browser extension

**Chrome, Edge, Opera, Opera GX, Brave, Vivaldi:**
1. Open the **Browser extension** tab inside Şipşak and copy the extension folder path.
2. Navigate to your browser's extensions page (`chrome://extensions`, `edge://extensions`, `opera://extensions`, `brave://extensions`, or `vivaldi://extensions`).
3. Enable **Developer mode**.
4. Click **Load unpacked** and select the copied folder.

**Firefox:**
1. Open `about:debugging#/runtime/this-firefox`.
2. Click **Load Temporary Add-on** and select `manifest.json` from the extension folder.
   *(Temporary add-ons are unloaded when Firefox closes and must be reloaded after a restart.)*

## Security &amp; Verification

Because the installer is not signed with a commercial code-signing certificate yet, each release's **SHA-256** checksum and official **VirusTotal** report are shared on the [Releases](https://github.com/Kenishii0/Sipsak/releases/latest) page.

* **Last scanned release (`v1.12.50` — `Sipsak-win-Setup.exe`):**
  * **SHA-256:** `24f4e94ba1abe2a3630b570bae0ca1540f9bec8ecf9fcb79106a1a95fdb31585`
  * **VirusTotal:** [1/66](https://www.virustotal.com/gui/file/24f4e94ba1abe2a3630b570bae0ca1540f9bec8ecf9fcb79106a1a95fdb31585) — Likely false positive due to the unsigned NSIS installer bundling `yt-dlp` and `ffmpeg`.

## FAQ

<details>
<summary><strong>Windows SmartScreen shows "Windows protected your PC"</strong></summary>

Because the installer is not signed with a commercial code-signing certificate yet, SmartScreen may display a warning. If you downloaded it directly from this repository's [Releases](https://github.com/Kenishii0/Sipsak/releases/latest) page, check the **SHA-256** / **VirusTotal** report and click **More info → Run anyway**.
</details>

<details>
<summary><strong>Downloaded video plays audio only or won't play in 4K</strong></summary>

Stripped-down or LTSC Windows editions may lack **VP9**, **AV1**, or **HEVC** video extensions. Run the codec check inside the setup wizard, choose **H.264** as the output format, or play files with **VLC / mpv / MPC-HC / PotPlayer**.
</details>

<details>
<summary><strong>The browser extension does not show "Connected"</strong></summary>

Make sure the Şipşak desktop app is running (or minimized in the system tray). The extension communicates with the desktop app locally.
</details>

## Building from Source

Prerequisites: **Rust**, **Tauri CLI**, and `yt-dlp.exe`, `ffmpeg.exe`, `ffprobe.exe` placed inside `resources/bin/`.

```powershell
git clone [https://github.com/Kenishii0/Sipsak.git](https://github.com/Kenishii0/Sipsak.git)
cd Sipsak

# Run in development mode
cargo tauri dev

# Build release NSIS installer
cargo tauri build
```

---

<p align="center">
  Found a bug or have a suggestion? Open an issue in <a href="https://github.com/Kenishii0/Sipsak/issues">Issues</a>.
</p>
