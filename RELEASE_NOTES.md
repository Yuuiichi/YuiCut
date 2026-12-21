# YuiCut `v0.1.0-beta.1`

First beta release of **YuiCut**, a native Windows desktop video editor written in Rust (`eframe`/`egui` + `wgpu` + FFmpeg), built to edit clips for social media and Discord quickly with minimal friction.

## What's Included in This Beta

- Smooth streaming playback (original quality and source FPS) with synchronized audio and volume control.
- Multi-track timeline with video filmstrip previews, visible audio waveforms, per-clip vertical volume bars, and audio/video detachment.
- Vertical track reordering via the 6-dot grip handle on the track header and free track height resizing from the bottom header edge.
- Quick splitting with `S` / `Ctrl + B` or the draggable scissors button (horizontal and vertical), with toggleable auto-close gaps and automatic playhead positioning.
- Linear fade-in and fade-out handles directly on clip corners and in the Inspector.
- Draggable on-screen text blocks with in-place double-click editing on the preview.
- Redesigned card-based Inspector with high-contrast sliders, color swatches, and quick alignment controls.
- Media Library with type/date sorting, marquee multi-selection, in-timeline indicator, and safe deletion (`Delete`).
- Smart MP4 export with automatic GPU hardware encoder detection (NVENC / Media Foundation HW / AMF / QSV), explicit confirmation before CPU fallback, optional conditional Discord compression (≤ 20 MB), completion sound notification, and an **Open folder** button.

## Quick Install (Portable Windows x64)

1. Download `YuiCut-v0.1.0-beta.1-windows-x64.zip`.
2. Extract the archive wherever you prefer.
3. Run `YuiCut.exe` (already bundles `bin/ffmpeg.exe` and `bin/ffprobe.exe`).

## Known Notes

- This is a **beta** release; projects are saved in `.yuicut.json` format (backward compatible with older `.ocut.json` files).
- If your GPU drivers don't support a specific hardware encoder (e.g. an older NVENC API version), YuiCut automatically falls back to another compatible hardware encoder or asks for confirmation before using CPU encoding.
