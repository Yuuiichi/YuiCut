use crate::ffmpeg_cli::hidden_command;
use anyhow::{Context, Result};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use yuicut_core::{us_to_secs, MediaAsset, TimeUs};

/// Extracts normalized peak amplitudes (`0.0..=1.0`) across evenly spaced time bins
/// for rendering audio waveforms on timeline clips.
pub fn extract_audio_waveform(ffmpeg_path: &Path, asset: &MediaAsset) -> Result<Vec<f32>> {
    if !asset.has_audio {
        return Ok(Vec::new());
    }

    let duration_secs = us_to_secs(asset.duration_us).max(0.1);
    let num_bins = ((duration_secs * 24.0).round() as usize).clamp(128, 2000);
    let expected_samples = (duration_secs * 4000.0).max(1.0);
    let mut bins = vec![0.0_f32; num_bins];

    let mut child = hidden_command(ffmpeg_path)
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&asset.path)
        .args([
            "-vn",
            "-ac",
            "1",
            "-ar",
            "4000",
            "-f",
            "s16le",
            "-acodec",
            "pcm_s16le",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Failed to spawn ffmpeg for waveform extraction")?;

    if let Some(mut stdout) = child.stdout.take() {
        let mut buf = [0u8; 8192];
        let mut carryover: Option<u8> = None;
        let mut sample_idx: usize = 0;

        loop {
            match stdout.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let mut start = 0usize;
                    if let Some(prev_byte) = carryover.take() {
                        let sample = i16::from_le_bytes([prev_byte, buf[0]]);
                        let amp = ((sample as i32).unsigned_abs() as f32 / 32768.0).clamp(0.0, 1.0);
                        let bin_idx = (((sample_idx as f64) / expected_samples) * num_bins as f64)
                            .floor() as usize;
                        let bin_idx = bin_idx.min(num_bins - 1);
                        if amp > bins[bin_idx] {
                            bins[bin_idx] = amp;
                        }
                        sample_idx += 1;
                        start = 1;
                    }

                    let mut pos = start;
                    while pos + 1 < n {
                        let sample = i16::from_le_bytes([buf[pos], buf[pos + 1]]);
                        let amp = ((sample as i32).unsigned_abs() as f32 / 32768.0).clamp(0.0, 1.0);
                        let bin_idx = (((sample_idx as f64) / expected_samples) * num_bins as f64)
                            .floor() as usize;
                        let bin_idx = bin_idx.min(num_bins - 1);
                        if amp > bins[bin_idx] {
                            bins[bin_idx] = amp;
                        }
                        sample_idx += 1;
                        pos += 2;
                    }

                    if pos < n {
                        carryover = Some(buf[pos]);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    }

    let _ = child.wait();
    Ok(bins)
}

/// Computes representative source timestamps for timeline filmstrip thumbnails.
pub fn filmstrip_timestamps(duration_us: TimeUs, is_image: bool) -> Vec<TimeUs> {
    if is_image || duration_us <= 0 {
        return vec![0];
    }
    let count = 10usize;
    (0..count)
        .map(|i| (((i as f64 + 0.5) / count as f64) * duration_us as f64).round() as TimeUs)
        .collect()
}
