# YuiCut `v1.0.1`

Maintenance and security hardening patch release for **YuiCut**.

## What's Changed Since `v1.0.0`

- **Supply-chain & CI/Release hardening:**
  - Pinned GitHub Actions dependencies and FFmpeg release verification in `.github/workflows/release.yml` and `.github/workflows/ci.yml`.
  - Enforced locked builds (`Cargo.lock`) for reproducible release binaries.
- **Safer FFmpeg binary discovery:**
  - Hardened `ffmpeg.exe` / `ffprobe.exe` resolution in `yuicut-media` to prefer the bundled `bin/` folder next to `YuiCut.exe` and avoid unintended binary pickup from nearby folders.
- **Documentation:** Added the **Listed on Rustyard** badge to `README.md`.

## Quick Install (Portable Windows x64)

1. Download `YuiCut-v1.0.1-windows-x64.zip`.
2. Extract the archive wherever you prefer.
3. Run `YuiCut.exe` (already bundles `bin/ffmpeg.exe` and `bin/ffprobe.exe`).
