# Contributing to YuiCut

Thank you for your interest in contributing to **YuiCut**! Bug reports, feature suggestions, documentation improvements, and Pull Requests are all welcome.

## Before You Start

- If you have a large idea or architectural change, **open an Issue first** to discuss it before investing time writing code. This avoids duplicated effort or changes outside the project's scope.
- Keep YuiCut's core philosophy in mind: **simple, lightweight, and fast** — focused on editing clips for social media and Discord with minimal friction, rather than becoming a complex suite like DaVinci Resolve.

## Reporting a Bug

Use the **Bug Report** issue template and include:

1. YuiCut version and operating system (e.g., Windows 11 x64).
2. Exact steps to reproduce the issue.
3. Expected behavior vs. actual behavior.
4. If relevant, screenshots or media file details (resolution, codec, FPS).

## Submitting a Pull Request

1. **Fork** the repository and create a descriptive branch from `main` (e.g., `fix/timeline-zoom` or `feat/audio-normalize`).
2. Make sure you have Rust stable (2021 edition) installed and `ffmpeg`/`ffprobe` available in `bin/` or on your `PATH`.
3. Before pushing, verify formatting, lints, and tests:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

4. Open a Pull Request explaining **what** changed and **why**, linking any related Issue.

## Contribution License

YuiCut is licensed under the **GNU General Public License v3.0 (GPL-3.0-only)**. By submitting a contribution to this repository, you agree that your contribution will be distributed under the same [GPL-3.0](LICENSE) license.
