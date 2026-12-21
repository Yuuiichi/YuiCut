# YuiCut `v1.0.0`

The **first stable release** of **YuiCut**, a fast, lightweight native Rust desktop video editor (`eframe`/`egui` + `wgpu` + FFmpeg) built for editing social media and Discord clips with minimal friction.

## Highlights

- **Multi-track timeline** (Text / Video / Audio) with filmstrip thumbnails, waveforms, snapping, track reorder/resize, and auto-close gaps.
- **Fast editing:** split at playhead (`S` / `Ctrl + B`), fades, **Crossfade** and **Dip to Black** transitions, Undo/Redo.
- **Social-ready canvas:** Auto, **16:9**, **9:16** (Shorts/Reels/TikTok), and **1:1** presets, plus Crop, Fit/Fill, Scale, Rotation, Flip, and Brightness/Contrast/Saturation.
- **Audio tools:** noise reduction, loudness normalization (-16 LUFS), per-clip volume, and a stereo VU meter.
- **Text & subtitles:** on-canvas text editing, presets, and `.srt` import/export.
- **Smart export:**
  - **MP4 H.264** or **MP4 H.265 (HEVC)** video, or **MP3 / WAV** audio only.
  - Automatic GPU encoder detection (NVENC / Media Foundation HW / AMF / QSV) with confirmation before CPU fallback.
  - Optional **Discord auto-compression** (≤ 20 MB, only when needed).
- **Smooth preview:** original-quality streaming up to 60 fps and optional 720p proxies for heavy footage.
- **QoL:** Open Recent, frame snapshots (PNG/JPG), Keyboard Shortcuts (`F1`), bilingual UI (English / Spanish), portable Preferences (`Ctrl + ,`), and autosave.

## What's New Since `v0.2.0-beta`

- New export formats: **H.265 / HEVC**, **MP3**, and **WAV**.
- Clear **FFmpeg missing** banner with a **Re-check** button.
- Faster, parallel media metadata and thumbnail loading.
- Quick color swatches in the Inspector, `Home` / `End` navigation, and more polished tooltips.
- Many stability fixes and performance improvements across the timeline, preview, and export pipeline.
- CI now enforces `cargo clippy -D warnings`.

## Quick Install (Portable Windows x64)

1. Download `YuiCut-v1.0.0-windows-x64.zip`.
2. Extract the archive wherever you prefer.
3. Run `YuiCut.exe` (already bundles `bin/ffmpeg.exe` and `bin/ffprobe.exe`).

## Notes

- Projects are saved as `.yuicut.json` (projects from the beta versions and older `.ocut.json` files open normally).
- If your GPU drivers don't support a specific hardware encoder, YuiCut automatically picks another compatible one or asks before using CPU encoding.
