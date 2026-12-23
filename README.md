<p align="center">
  <img src="assets/banner.svg" alt="YuiCut Banner" width="100%" />
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPLv3-blue.svg" alt="License: GPL v3" /></a>
  <a href="https://github.com/Yuuiichi/YuiCut/actions/workflows/ci.yml"><img src="https://github.com/Yuuiichi/YuiCut/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://rustyard.store/apps/yuicut/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" /></a>
  <a href="https://github.com/sponsors/Yuuiichi"><img src="https://img.shields.io/badge/Sponsor-GitHub-ea4aaa?logo=githubsponsors" alt="GitHub Sponsors" /></a>
  <a href="https://ko-fi.com/yuuiichi"><img src="https://img.shields.io/badge/Support-Ko--fi-FF5E5B?logo=ko-fi&logoColor=white" alt="Ko-fi" /></a>
</p>

> **Latest stable release:** [`v1.0.0`](https://github.com/Yuuiichi/YuiCut/releases/latest) — portable Windows x64.

A native **Rust** desktop video editor (`eframe`/`egui` + `wgpu` + FFmpeg) focused on speed, low resource usage, and a clean dark interface inspired by modern professional editors.

## Purpose & Philosophy

The original idea and main purpose of **YuiCut** is **editing clips quickly to share on social media — and primarily Discord — with minimal friction**: open, cut, tweak, and export ready to upload in seconds.

Future additions will focus on Quality-of-Life (QoL) improvements and standard video editing tools, **without trying to become a heavy, complex suite like DaVinci Resolve**. The top priority will always be keeping YuiCut **simple, lightweight, and fast**.

## Screenshots

<p align="center">
  <img src="assets/screenshots/editor-main.jpg" alt="YuiCut Main Editor Interface" width="100%" />
</p>

<p align="center">
  <img src="assets/screenshots/export-modal.png" alt="YuiCut Smart MP4 Export Modal with GPU Detection and Discord Compression" width="460" />
</p>

## Download

1. Go to the [latest release](https://github.com/Yuuiichi/YuiCut/releases/latest) and download `YuiCut-v1.0.0-windows-x64.zip`.
2. Extract it anywhere (no installer needed).
3. Run `YuiCut.exe` — FFmpeg is already bundled in `bin/`.

## Features

- **Smooth original-quality preview & 720p proxies**: streaming playback (up to 60 fps depending on the source), synchronized audio with a **stereo VU meter (L/R)**, frame snapshot export (PNG/JPG), and on-demand or automatic (>1080p) **720p proxy generation**.
- **Social-ready canvas & video controls**:
  - Aspect ratio presets: **Auto**, **16:9 (1920×1080)**, **9:16 (1080×1920)** for Shorts/Reels/TikTok, and **1:1 (1080×1080)**.
  - **Transform & Crop**: Scale, Rotation, Flip H/V, Crop (L/R/T/B), and quick **Fit / Fill** canvas buttons.
  - **Color adjustments**: Brightness, Contrast, and Saturation.
- **Multi-track timeline & transitions**:
  - **Text**, **Video**, and **Audio** tracks with video filmstrip thumbnails, visible audio waveforms, and a vertical per-clip volume bar.
  - **Clip transitions**: **Crossfade** and **Dip to Black** with adjustable duration.
  - Add tracks above/below, collapse/expand, mute, hide, lock, **reorder tracks** (6-dot grip), and **resize track height**.
  - Mouse-wheel zoom over the time ruler and magnetic snapping to clip edges.
- **Fast editing workflow**:
  - Split at the playhead with `S` / `Ctrl + B` or the draggable scissors button (horizontal and vertical).
  - Toggleable **auto-close gaps** mode that closes gaps on cut/delete and moves the playhead to the start of the shifted clip.
  - Linear fade-in and fade-out adjustable directly from clip corners or the Inspector.
  - Audio tools: detach audio/video, **noise reduction** (80 Hz high-pass + FFT denoise), and **loudness normalization** (-16 LUFS).
  - Undo/Redo (`Ctrl + Z` / `Ctrl + Y`), **Open Recent** projects, **Keyboard Shortcuts (`F1`)**, and bilingual UI (**English / Spanish**) via portable Preferences (`Ctrl + ,`).
- **On-screen text, titles & subtitles (`.srt`)**:
  - Quick `+` button on text tracks, built-in presets, drag on preview, and double-click to edit in place.
  - **Import & Export `.srt` subtitles**.
  - Card-based **Inspector** with high-contrast sliders, color swatches, background box, opacity, duration, quick alignment, and fades.
- **Media Library**:
  - Import via button, clicking empty space, or dragging files from Windows Explorer.
  - Marquee multi-selection, type and date sorting (ascending/descending), in-timeline usage badge, double-click to append to the timeline, and safe deletion (`Delete`) from both Media and the timeline.
- **Smart Export (MP4 H.264 / H.265, MP3, WAV)**:
  - Export video as **MP4 H.264** or **MP4 H.265 (HEVC)**, or export audio only as **MP3** or **WAV**.
  - Base resolution and FPS automatically detected from your edited clip.
  - Automatic hardware acceleration detection tailored to your PC (**NVENC**, **Media Foundation HW**, **AMF**, **QSV**), with an explicit confirmation prompt before falling back to CPU (`libx264` / `libx265`).
  - Optional automatic **Discord compression** (only triggered if the output exceeds 20 MB).
  - Windows completion sound notification and an **Open folder** button.

## Workspace Structure

```text
yuicut/
├── assets/            # Application icons (ICO / PNG / SVG)
├── bin/               # Portable ffmpeg.exe and ffprobe.exe (not versioned)
└── crates/
    ├── core/          # yuicut-core: data model, timeline, fades, text, Undo/Redo, JSON
    ├── media/         # yuicut-media: FFmpeg backend, GPU detection, streaming, export
    ├── render/        # yuicut-render: LRU frame cache and GPU textures
    └── app/           # yuicut: egui + wgpu desktop application (YuiCut.exe binary)
```

## Building & Running from Source

- Rust stable (2021 edition).
- `ffmpeg.exe` and `ffprobe.exe` placed in `bin/` (or available in your system `PATH`).

```powershell
# Build and run in release mode
cargo run --release -p yuicut

# Run the compiled release binary directly
.\target\release\YuiCut.exe

# Run all tests (unit + FFmpeg integration)
cargo test --workspace
```

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Space` | Play / Pause |
| `S` or `Ctrl + B` | Split clip at playhead |
| `Delete` | Delete selected media or clip |
| `Ctrl + Z` / `Ctrl + Y` | Undo / Redo |
| `Ctrl + S` | Save project (`.yuicut.json`) |
| `←` / `→` | Step backward / forward 1 frame |
| `Home` / `End` | Jump to start / end of timeline |
| `F1` | Keyboard shortcuts help |
| `Ctrl + ,` | Preferences |
| `Scroll wheel` on time ruler | Zoom timeline in / out |
| `Double-click` on media item | Append clip to end of timeline |
| `Double-click` on text (preview) | Edit text in place |
| `Double-click` on clip (timeline) | Open clip in Inspector |

## Notes

- The project format is `.yuicut.json` (older `.ocut.json` projects continue to open seamlessly).
- Portable Windows x64 distribution: includes `YuiCut.exe` alongside `bin/ffmpeg.exe` + `bin/ffprobe.exe` in the same folder. If FFmpeg is missing, YuiCut shows a banner with a **Re-check** button.

## Contributing

Contributions, bug reports, and feature suggestions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a Pull Request.

## Support the Project

YuiCut is free, open-source software developed independently. If you find it useful and want to support its ongoing development, you can donate via:

- **GitHub Sponsors:** [github.com/sponsors/Yuuiichi](https://github.com/sponsors/Yuuiichi)
- **Ko-fi:** [ko-fi.com/yuuiichi](https://ko-fi.com/yuuiichi)

Starring ⭐ the repository or reporting bugs also helps a lot!

## License

YuiCut is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See the [LICENSE](LICENSE) file for full details.

In short: you are free to use, study, modify, and share YuiCut, but any modified or derivative distribution **must also be distributed under the GPL-3.0 license with its full source code available**.

> **FFmpeg Notice:** Portable releases of YuiCut bundle [FFmpeg](https://ffmpeg.org/) binaries compiled under the GPL v3.0 license. FFmpeg is a trademark of Fabrice Bellard.
