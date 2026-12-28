# YuiCut `v1.1.0`

A major feature release bringing **Linux x64 builds**, **keyframe animation**, **interactive canvas transform controls**, **offline Whisper auto-subtitles**, **blur/pixelate effects**, **animated text**, and faster timeline editing.

## What's New

### Linux x64 Support *(Experimental / Untested)*
- Added **Linux x64** CI and release packaging (`YuiCut-v1.1.0-linux-x64.tar.gz` + `.sha256`), built alongside the portable Windows x64 ZIP.
- **Note:** YuiCut is developed and tested on **Windows**. The Linux build is compiled via CI and has not been manually tested yet — bug reports from Linux users are very welcome.

### Keyframe Animation & Interactive Preview
- **Keyframes with Easing:** Animate clip properties over time with `Linear`, `Ease In`, `Ease Out`, and `Ease In/Out` curves, plus timeline keyframe markers and Inspector navigation (Previous / Next / Add / Remove).
- **Interactive Video Gizmo & Snap Guides:** Drag and transform video/image clips directly inside the preview canvas with magnetic center/edge snap guides.

### Offline Auto-Subtitles (Whisper CLI)
- Generate timed subtitles directly from any clip's audio using a local `whisper.cpp` CLI binary (`whisper-cli` auto-detected in `./bin` or configured in Preferences) and a local `ggml` `.bin` model — 100% offline.
- Trigger from the **Titles** panel or the timeline clip context menu, with live status pill and safe cancellation on exit.

### Effects & Text Animations
- **Blur & Pixelate Effects:** Apply adjustable **Blur** or **Pixelate** to video clips from the Inspector (rendered both in preview and export).
- **Text Animations:** Animate titles and captions with **Fade**, **Slide Up**, **Slide Down**, and **Pop** with configurable duration.

### Faster Timeline & Editing Workflow
- **Drag-and-drop directly onto timeline tracks:** Drop media files from Windows Explorer / Linux file managers straight onto a specific track and timestamp.
- **Ripple Editing & Gaps:** Added **Ripple Trim** start/end to playhead (`Q` / `W`), **Ripple Delete** (`Shift+Del`), and **Close Gap** in the clip context menu.
- **Copy & Paste Clip Attributes:** Transfer transform, color, effects, and settings between clips with `Ctrl+Shift+C` / `Ctrl+Shift+V`.
- **Track Solo:** Isolate individual audio/video tracks with the new **Solo** button.
- **Faster Navigation:** Step 10 frames with `Shift+←` / `Shift+→` and jump between edit points with `↑` / `↓`.

### Fixes & Polish
- Pressing `Delete` while a timeline clip is selected now removes only the clip without accidentally deleting the asset from the Media Library.
- Made the Keyboard Shortcuts (`F1`) modal scrollable and refined the Export summary layout.

## Quick Install

### Windows x64 (Portable)
1. Download `YuiCut-v1.1.0-windows-x64.zip`.
2. Extract anywhere and run `YuiCut.exe` (bundles `bin/ffmpeg.exe` and `bin/ffprobe.exe`).

### Linux x64 *(Experimental / Untested)*
1. Ensure `ffmpeg` and `ffprobe` are installed in your `PATH`.
2. Download and extract `YuiCut-v1.1.0-linux-x64.tar.gz`, then run `./YuiCut`.
