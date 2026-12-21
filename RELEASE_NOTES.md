# YuiCut `v0.2.0-beta`

Second beta release of **YuiCut**, a fast, lightweight native Rust desktop video editor (`eframe`/`egui` + `wgpu` + FFmpeg) built for editing social media and Discord clips with minimal friction.

## What's New in `v0.2.0-beta`

- **Canvas Aspect Ratio Presets:** Switch cleanly between **Auto**, **16:9 (1920×1080)**, **9:16 (1080×1920)** for vertical clips, and **1:1 (1080×1080)**.
- **Video Crop, Fit/Fill & Color Controls:** Per-clip Crop (Left/Right/Top/Bottom), quick **Fit** and **Fill** canvas buttons, plus **Brightness**, **Contrast**, and **Saturation** adjustments.
- **Clip Transitions:** Seamless **Crossfade** and **Dip to Black** transitions with configurable duration.
- **Audio Polish & Metering:** **Noise reduction** (80 Hz high-pass + FFT denoise), **loudness normalization** (-16 LUFS export / dynamic preview), and a live **Stereo VU meter (L/R)** in the preview panel.
- **Subtitles (`.srt`):** Import and export standard `.srt` subtitle files directly from the File menu.
- **720p Proxies:** Generate 720p proxies on demand (or automatically for videos over 1080p) for silky-smooth preview playback, with a **Clear Proxy Cache** control in Preferences.
- **Workflow & QoL Improvements:**
  - **Open Recent** projects menu.
  - **Frame Snapshot** export (PNG/JPG) straight from the preview.
  - **Help Menu:** Keyboard Shortcuts modal (`F1`) and About YuiCut dialog.
  - **Bilingual UI (English / Spanish)** and portable Preferences (`Ctrl + ,`).

## Quick Install (Portable Windows x64)

1. Download `YuiCut-v0.2.0-beta-windows-x64.zip`.
2. Extract the archive wherever you prefer.
3. Run `YuiCut.exe` (already bundles `bin/ffmpeg.exe` and `bin/ffprobe.exe`).

## Known Notes

- This is a **beta** release; projects are saved in `.yuicut.json` format (backward compatible with older `.ocut.json` files).
- If your GPU drivers don't support a specific hardware encoder (e.g. an older NVENC API version), YuiCut automatically falls back to another compatible hardware encoder or asks for confirmation before using CPU encoding.
