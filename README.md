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

> **Latest release:** [`v1.1.0`](https://github.com/Yuuiichi/YuiCut/releases/latest) — **Windows x64** (portable) & **Linux x64** *(experimental / untested)*.

A fast, lightweight native **Rust** desktop video editor (`eframe`/`egui` + `wgpu` + FFmpeg) with a clean dark UI.

## Purpose & Philosophy

**YuiCut** was built to **edit clips quickly for social media — and primarily Discord — with minimal friction**: open, cut, tweak, and export ready to upload in seconds.

Future additions focus on Quality-of-Life improvements and essential editing tools, **without trying to become a heavy suite like DaVinci Resolve**. The top priority will always be keeping YuiCut **simple, lightweight, and fast**.

## Screenshots

<p align="center">
  <img src="assets/screenshots/editor-main.jpg" alt="YuiCut Main Editor Interface" width="100%" />
</p>

<p align="center">
  <img src="assets/screenshots/export-modal.png" alt="YuiCut Smart MP4 Export Modal with GPU Detection and Discord Compression" width="460" />
</p>

## Download

Grab the [latest release (`v1.1.0`)](https://github.com/Yuuiichi/YuiCut/releases/latest):

- **Windows x64 (Portable):** Download `YuiCut-v1.1.0-windows-x64.zip`, extract anywhere, and run `YuiCut.exe` — FFmpeg is already bundled in `bin/`.
- **Linux x64 *(Experimental / Untested)*:** Download `YuiCut-v1.1.0-linux-x64.tar.gz`, extract, and run `./YuiCut` (requires `ffmpeg` in your `PATH`). *Note: YuiCut is developed and tested on Windows; Linux builds are compiled automatically via CI and have not been manually tested yet.*

## Key Features

- **Fast Multi-Track Timeline:** Video, Audio, and Text tracks with filmstrip thumbnails, audio waveforms, magnetic snapping, track solo/mute/lock, ripple trim (`Q`/`W`), ripple delete (`Shift+Del`), and auto-close gaps.
- **Interactive Preview & Social Presets:** Smooth playback (with automatic 720p proxies for >1080p clips), on-canvas drag & transform gizmo with snap guides, and one-click **16:9**, **9:16** (Shorts/Reels/TikTok), and **1:1** presets.
- **Keyframes, Effects & Transitions:** Keyframe animation with easing curves (`Linear`, `Ease In/Out`), **Blur / Pixelate** effects, color & crop controls, and **Crossfade / Dip to Black** transitions.
- **Animated Titles & Offline Auto-Subtitles:** Animated text overlays (`Fade`, `Slide`, `Pop`), `.srt` import/export, and **local Whisper CLI auto-subtitles** (runs 100% offline with your `ggml` model).
- **Audio Cleanup:** Detach audio, stereo VU meter, noise reduction, and `-16 LUFS` loudness normalization.
- **Smart GPU Export & Discord Mode:** Export MP4 (**H.264 / H.265**) or audio (**MP3 / WAV**) with auto-detected GPU acceleration (**NVENC**, **AMF**, **QSV**, **Media Foundation**) and optional **Discord compression** (only kicks in if the file exceeds 20 MB).
- **Lightweight & Bilingual:** Drag-and-drop directly onto timeline tracks, Undo/Redo, autosave recovery, and **English / Spanish** UI (`Ctrl + ,`).

<details>
<summary><strong>Building from Source</strong></summary>

Requires Rust stable (2021 edition) and `ffmpeg` / `ffprobe` in `bin/` or your system `PATH`.

```powershell
cargo run --release -p yuicut
cargo test --workspace
```

</details>

## Contributing & Support

Contributions, bug reports, and feature ideas are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

YuiCut is free, open-source software developed independently. If you find it useful, starring ⭐ the repo or supporting development helps a lot:

- **GitHub Sponsors:** [github.com/sponsors/Yuuiichi](https://github.com/sponsors/Yuuiichi)
- **Ko-fi:** [ko-fi.com/yuuiichi](https://ko-fi.com/yuuiichi)

## License

Licensed under **GNU GPL v3.0 (`GPL-3.0-only`)** — see [LICENSE](LICENSE). Any modified or derivative distribution must also be released under GPL-3.0 with its full source code available.

> **FFmpeg Notice:** Portable Windows releases bundle [FFmpeg](https://ffmpeg.org/) binaries compiled under GPL v3.0. FFmpeg is a trademark of Fabrice Bellard.
