use crate::backend::{
    ExportCancelHandle, ExportProgress, MediaBackend, RgbaFrame, EXPORT_CANCELLED_ERR,
};
use crate::filtergraph::{
    build_compress_file_command_args, build_export_command_args, build_snapshot_command_args,
    DetectedGpuCodec, ExportCodec, ExportFormat, ExportSettings,
};
use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;
use yuicut_core::{secs_to_us, MediaAsset, MediaKind, Project, TimeUs};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub(crate) fn hidden_command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone)]
pub struct FfmpegCliBackend {
    pub ffmpeg_path: PathBuf,
    pub ffprobe_path: PathBuf,
    available_gpu_codecs: Vec<DetectedGpuCodec>,
}

impl FfmpegCliBackend {
    pub fn discover_fast() -> Self {
        let ffmpeg_name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let ffprobe_name = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };

        let ffmpeg_path = find_binary(ffmpeg_name);
        let ffprobe_path = find_binary(ffprobe_name);

        Self {
            ffmpeg_path,
            ffprobe_path,
            available_gpu_codecs: Vec::new(),
        }
    }

    pub fn detect_gpu_codecs(&self) -> Vec<DetectedGpuCodec> {
        detect_available_gpu_codecs(&self.ffmpeg_path)
    }

    pub fn with_detected_gpu_codecs(&self) -> Self {
        let mut backend = self.clone();
        backend.available_gpu_codecs = self.detect_gpu_codecs();
        backend
    }

    pub fn discover() -> Self {
        Self::discover_fast().with_detected_gpu_codecs()
    }

    fn run_ffprobe(&self, path: &Path, fast_probe: bool) -> Result<FfprobeOutput> {
        let mut cmd = hidden_command(&self.ffprobe_path);
        cmd.args(["-v", "quiet", "-print_format", "json"]);
        if fast_probe {
            cmd.args(["-probesize", "1000000", "-analyzeduration", "1000000"]);
        }
        let output = cmd
            .args(["-show_format", "-show_streams"])
            .arg(path)
            .output()
            .with_context(|| format!("Failed to run ffprobe on {}", path.display()))?;

        if !output.status.success() {
            return Err(anyhow!("ffprobe failed for {}", path.display()));
        }

        serde_json::from_slice(&output.stdout).context("Failed to parse ffprobe JSON output")
    }

    pub fn export_snapshot(
        &self,
        project: &Project,
        time_us: TimeUs,
        output_path: &Path,
    ) -> Result<()> {
        if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create snapshot directory {}", parent.display())
            })?;
        }
        let args = build_snapshot_command_args(project, time_us, output_path);
        let output = hidden_command(&self.ffmpeg_path)
            .args(&args)
            .output()
            .with_context(|| {
                format!(
                    "Failed to run ffmpeg snapshot export to {}",
                    output_path.display()
                )
            })?;
        if !output.status.success() {
            return Err(anyhow!(
                "FFmpeg snapshot export failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }

    pub fn extract_video_frame_png(
        &self,
        src_path: &Path,
        time_us: TimeUs,
        dst_png: &Path,
    ) -> Result<()> {
        if let Some(parent) = dst_png.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create frame directory {}", parent.display())
            })?;
        }
        let secs = yuicut_core::us_to_secs(time_us.max(0));
        let output = hidden_command(&self.ffmpeg_path)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &format!("{secs:.4}"),
                "-i",
            ])
            .arg(src_path)
            .args(["-an", "-sn", "-dn", "-frames:v", "1"])
            .arg(dst_png)
            .output()
            .with_context(|| {
                format!(
                    "Failed to extract video frame from {} to {}",
                    src_path.display(),
                    dst_png.display()
                )
            })?;
        if !output.status.success() {
            return Err(anyhow!(
                "FFmpeg video frame extraction failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }

    fn build_decode_frame_command(
        &self,
        asset: &MediaAsset,
        time_us: TimeUs,
        max_width: u32,
    ) -> (Command, u32, u32) {
        let src_w = asset.width.max(2);
        let src_h = asset.height.max(2);
        let original_res = max_width == 0 || max_width >= src_w;
        let (target_w, target_h) = if original_res {
            (src_w, src_h)
        } else {
            let tw = ((src_w.min(max_width.max(64))) / 2 * 2).max(2);
            let aspect = src_h as f64 / src_w as f64;
            let th = (((tw as f64 * aspect).round() as u32) / 2 * 2).max(2);
            (tw, th)
        };

        let secs =
            (time_us.max(0) as f64 / 1_000_000.0).min(asset.duration_us as f64 / 1_000_000.0);

        let mut cmd = hidden_command(&self.ffmpeg_path);
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-probesize",
            "1000000",
            "-analyzeduration",
            "500000",
            "-threads",
            "2",
        ]);
        if asset.kind != MediaKind::Image {
            cmd.args(["-ss", &format!("{secs:.4}")]);
        }
        cmd.arg("-i").arg(&asset.path).args([
            "-an",
            "-sn",
            "-dn",
            "-frames:v",
            "1",
            "-sws_flags",
            "fast_bilinear",
        ]);
        if !original_res {
            cmd.args([
                "-vf",
                &format!("scale={target_w}:{target_h}:flags=fast_bilinear"),
            ]);
        }
        cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);
        (cmd, target_w, target_h)
    }

    pub fn decode_frame_cancellable(
        &self,
        asset: &MediaAsset,
        time_us: TimeUs,
        max_width: u32,
        cancel_gen: &AtomicU64,
        expected_gen: u64,
    ) -> Result<Option<RgbaFrame>> {
        if cancel_gen.load(Ordering::Relaxed) != expected_gen {
            return Ok(None);
        }

        let (mut cmd, target_w, target_h) =
            self.build_decode_frame_command(asset, time_us, max_width);
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Failed to execute ffmpeg frame decode")?;

        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!("Failed to capture ffmpeg frame decode stdout"));
        };

        let expected_len = (target_w as usize) * (target_h as usize) * 4;
        let mut reader = BufReader::with_capacity(256 * 1024, stdout);
        let mut data = vec![0u8; expected_len];
        let mut filled = 0usize;
        const CHUNK_SIZE: usize = 64 * 1024;

        while filled < expected_len {
            if cancel_gen.load(Ordering::Relaxed) != expected_gen {
                drop(reader);
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            let end = (filled + CHUNK_SIZE).min(expected_len);
            match reader.read(&mut data[filled..end]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    drop(reader);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e).context("Failed reading ffmpeg frame decode output");
                }
            }
        }

        drop(reader);
        let _ = child.wait();

        if cancel_gen.load(Ordering::Relaxed) != expected_gen {
            return Ok(None);
        }

        if filled < expected_len {
            return Err(anyhow!(
                "Decoded frame too small ({filled} < {expected_len})"
            ));
        }

        Ok(Some(RgbaFrame {
            width: target_w,
            height: target_h,
            data,
        }))
    }
}

#[cfg(any(not(debug_assertions), test))]
fn find_binary_in_exe_dir(exe_dir: Option<&Path>, name: &str) -> PathBuf {
    if let Some(dir) = exe_dir {
        for candidate in [dir.join("bin").join(name), dir.join(name)] {
            if candidate.is_file() {
                return candidate;
            }
        }
    }

    PathBuf::from(name)
}

#[cfg(any(debug_assertions, test))]
fn find_binary_dev_fallback(exe_dir: Option<&Path>, cwd: Option<&Path>, name: &str) -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();

    let mut cur = exe_dir;
    for _ in 0..7 {
        let Some(dir) = cur else { break };
        candidates.push(dir.join("bin").join(name));
        candidates.push(dir.join(name));
        cur = dir.parent();
    }

    let mut cur = cwd;
    for _ in 0..5 {
        let Some(dir) = cur else { break };
        candidates.push(dir.join("bin").join(name));
        cur = dir.parent();
    }

    for c in candidates {
        if c.is_file() {
            return c;
        }
    }

    PathBuf::from(name)
}

fn find_binary(name: &str) -> PathBuf {
    let exe = std::env::current_exe().ok();
    let exe_dir = exe.as_deref().and_then(Path::parent);

    #[cfg(not(any(debug_assertions, test)))]
    {
        find_binary_in_exe_dir(exe_dir, name)
    }

    #[cfg(any(debug_assertions, test))]
    {
        let cwd = std::env::current_dir().ok();
        find_binary_dev_fallback(exe_dir, cwd.as_deref(), name)
    }
}

fn first_mft_friendly_name(stderr: &str) -> Option<&str> {
    let marker = "MFT_FRIENDLY_NAME_Attribute='";
    let start = stderr.find(marker)? + marker.len();
    let rest = &stderr[start..];
    let end = rest.find('\'')?;
    Some(&rest[..end])
}

fn probe_gpu_codec(ffmpeg: &Path, codec: ExportCodec) -> Option<DetectedGpuCodec> {
    let started = std::time::Instant::now();
    let mut cmd = hidden_command(ffmpeg);
    let use_verbose_mf = codec == ExportCodec::H264Mf;
    cmd.args([
        "-hide_banner",
        "-loglevel",
        if use_verbose_mf { "verbose" } else { "error" },
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x180:d=0.05:r=30",
        "-frames:v",
        "1",
        "-pix_fmt",
        codec.pixel_format(),
        "-c:v",
        codec.ffmpeg_name(),
    ]);
    if codec == ExportCodec::H264Mf {
        cmd.args(["-hw_encoding", "true", "-b:v", "2000k"]);
    }
    cmd.args(["-f", "null", "-"]).stdout(Stdio::null());

    let (ok, mf_vendor_info) = if use_verbose_mf {
        cmd.stderr(Stdio::piped());
        match cmd.output() {
            Ok(out) => {
                let ok = out.status.success();
                let info = if ok {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    first_mft_friendly_name(&stderr).map(|name| {
                        let lower = name.to_ascii_lowercase();
                        if lower.contains("nvidia") {
                            (true, "H.264 (GPU NVIDIA - Media Foundation HW)".to_string())
                        } else if lower.contains("amd") || lower.contains("radeon") {
                            (true, "H.264 (GPU AMD - Media Foundation HW)".to_string())
                        } else if lower.contains("intel") {
                            (false, "H.264 (GPU Intel - Media Foundation HW)".to_string())
                        } else {
                            (false, format!("H.264 ({name} - Media Foundation HW)"))
                        }
                    })
                } else {
                    None
                };
                (ok, info)
            }
            Err(_) => (false, None),
        }
    } else {
        let ok = cmd
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        (ok, None)
    };

    if !ok {
        return None;
    }

    let probe_ms = started.elapsed().as_millis().max(1) as u64;
    let (is_dedicated, display_label) = match mf_vendor_info {
        Some(info) => info,
        None => (
            matches!(
                codec,
                ExportCodec::H264Nvenc | ExportCodec::H264Amf | ExportCodec::H264VideoToolbox
            ),
            codec.display_name().to_string(),
        ),
    };

    Some(DetectedGpuCodec {
        codec,
        display_label,
        is_dedicated,
        probe_ms,
    })
}

fn detect_available_gpu_codecs(ffmpeg: &Path) -> Vec<DetectedGpuCodec> {
    let mut detected: Vec<DetectedGpuCodec> = std::thread::scope(|s| {
        let handles: Vec<_> = ExportCodec::platform_gpu_candidates()
            .iter()
            .copied()
            .map(|codec| s.spawn(move || probe_gpu_codec(ffmpeg, codec)))
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    });
    detected.sort_by_key(|g| g.rank_key());
    detected
}

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    format: Option<FfprobeFormat>,
}

#[derive(Debug, Deserialize)]
struct FfprobeSideData {
    rotation: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct FfprobeTags {
    rotate: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    duration: Option<String>,
    #[serde(default)]
    side_data_list: Vec<FfprobeSideData>,
    tags: Option<FfprobeTags>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
}

fn parse_positive_f64(raw: &str) -> Option<f64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn stream_rotation_deg(stream: &FfprobeStream) -> Option<f64> {
    stream
        .side_data_list
        .iter()
        .find_map(|sd| sd.rotation.filter(|v| v.is_finite()))
        .or_else(|| {
            stream
                .tags
                .as_ref()
                .and_then(|t| t.rotate.as_deref())
                .and_then(|r| r.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
        })
}

fn rotation_swaps_dimensions(rotation_deg: f64) -> bool {
    ((rotation_deg.round() as i32).rem_euclid(180)) == 90
}

fn parse_fps(raw: Option<&str>) -> Option<f64> {
    let s = raw?.trim();
    let fps = if let Some((num, den)) = s.split_once('/') {
        let n: f64 = num.trim().parse().ok()?;
        let d: f64 = den.trim().parse().ok()?;
        if d > 0.0 && n > 0.0 {
            n / d
        } else {
            return None;
        }
    } else {
        s.parse::<f64>().ok()?
    };
    (fps.is_finite() && (1.0..=240.0).contains(&fps)).then_some(fps)
}

fn extract_probe_metadata(parsed: &FfprobeOutput, is_image: bool) -> (bool, bool, f64, u32, u32, f64) {
    let video_stream = parsed
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"));
    let audio_stream = parsed
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("audio"));

    let has_video = video_stream.is_some();
    let has_audio = audio_stream.is_some();

    let dur_secs = parsed
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .and_then(parse_positive_f64)
        .or_else(|| {
            video_stream
                .and_then(|s| s.duration.as_deref())
                .and_then(parse_positive_f64)
        })
        .or_else(|| {
            audio_stream
                .and_then(|s| s.duration.as_deref())
                .and_then(parse_positive_f64)
        })
        .unwrap_or(if is_image { 5.0 } else { 1.0 });

    let mut width = video_stream.and_then(|s| s.width).unwrap_or(1920);
    let mut height = video_stream.and_then(|s| s.height).unwrap_or(1080);
    if video_stream
        .and_then(stream_rotation_deg)
        .is_some_and(rotation_swaps_dimensions)
    {
        std::mem::swap(&mut width, &mut height);
    }

    let fps = video_stream
        .and_then(|s| {
            parse_fps(s.avg_frame_rate.as_deref()).or_else(|| parse_fps(s.r_frame_rate.as_deref()))
        })
        .unwrap_or(30.0);

    (has_video, has_audio, dur_secs, width, height, fps)
}

impl MediaBackend for FfmpegCliBackend {
    fn is_available(&self) -> bool {
        let ffmpeg_ok = hidden_command(&self.ffmpeg_path)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let ffprobe_ok = hidden_command(&self.ffprobe_path)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        ffmpeg_ok && ffprobe_ok
    }

    fn supports_nvenc(&self) -> bool {
        self.available_gpu_codecs
            .iter()
            .any(|g| g.codec == ExportCodec::H264Nvenc)
    }

    fn available_gpu_codecs(&self) -> Vec<DetectedGpuCodec> {
        self.available_gpu_codecs.clone()
    }

    fn probe_asset(&self, path: &Path) -> Result<MediaAsset> {
        let mut parsed = self.run_ffprobe(path, true)?;
        let has_any_av = parsed.streams.iter().any(|s| {
            matches!(s.codec_type.as_deref(), Some("video") | Some("audio"))
        });
        if !has_any_av {
            // Rare container fallback: retry full probe without probesize/analyzeduration caps
            if let Ok(full) = self.run_ffprobe(path, false) {
                parsed = full;
            }
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let is_image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp");

        let (has_video, has_audio, dur_secs, width, height, fps) =
            extract_probe_metadata(&parsed, is_image);

        let kind = if is_image {
            MediaKind::Image
        } else if has_video {
            MediaKind::Video
        } else {
            MediaKind::Audio
        };

        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("clip")
            .to_string();

        let modified_at_secs = std::fs::metadata(path)
            .ok()
            .and_then(|m| m.modified().ok().or_else(|| m.created().ok()))
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs());

        Ok(MediaAsset {
            id: Uuid::new_v4(),
            name,
            path: path.to_path_buf(),
            kind,
            duration_us: secs_to_us(dur_secs.max(0.1)),
            width,
            height,
            fps,
            has_video,
            has_audio,
            modified_at_secs,
        })
    }

    fn decode_frame(&self, asset: &MediaAsset, time_us: TimeUs, max_width: u32) -> Result<RgbaFrame> {
        let (mut cmd, target_w, target_h) =
            self.build_decode_frame_command(asset, time_us, max_width);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let output = cmd.output().context("Failed to execute ffmpeg frame decode")?;
        let expected_len = (target_w as usize) * (target_h as usize) * 4;
        if output.stdout.len() < expected_len {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!(
                "Decoded frame too small ({} < {}): {}",
                output.stdout.len(),
                expected_len,
                err.trim()
            ));
        }

        let mut data = output.stdout;
        data.truncate(expected_len);
        Ok(RgbaFrame {
            width: target_w,
            height: target_h,
            data,
        })
    }

    fn export_project(
        &self,
        project: &Project,
        settings: &ExportSettings,
        cancel: ExportCancelHandle,
        on_progress: Box<dyn Fn(ExportProgress) + Send>,
    ) -> Result<()> {
        let total_us = project.total_duration_us().max(1);
        let export_fps = settings.fps.max(1.0);

        if cancel.is_cancelled() {
            cleanup_export_artifacts(&settings.output_path, None);
            return Err(anyhow!(EXPORT_CANCELLED_ERR));
        }

        on_progress(ExportProgress {
            fraction: 0.0,
            current_us: 0,
            total_us,
            status: "Starting FFmpeg export...".into(),
        });

        if settings.format.is_audio_only() {
            let args = build_export_command_args(project, settings);
            let status_prefix = match settings.format {
                ExportFormat::AudioMp3 => "Exporting MP3...",
                ExportFormat::AudioWav => "Exporting WAV...",
                ExportFormat::Mp4H264 | ExportFormat::Mp4Hevc => unreachable!(),
            };
            if let Err(e) = run_ffmpeg_export_pass(
                &self.ffmpeg_path,
                &args,
                total_us,
                export_fps,
                0.0,
                0.99,
                status_prefix,
                &cancel,
                on_progress.as_ref(),
            ) {
                cleanup_export_artifacts(&settings.output_path, None);
                if cancel.is_cancelled() || e.to_string().contains(EXPORT_CANCELLED_ERR) {
                    return Err(anyhow!(EXPORT_CANCELLED_ERR));
                }
                return Err(e);
            }
            if cancel.is_cancelled() {
                cleanup_export_artifacts(&settings.output_path, None);
                return Err(anyhow!(EXPORT_CANCELLED_ERR));
            }
            return Ok(());
        }

        let chosen_codec = if settings.codec.is_gpu() {
            let mut gpu_candidates = vec![settings.codec];
            for g in &self.available_gpu_codecs {
                if !gpu_candidates.contains(&g.codec) {
                    gpu_candidates.push(g.codec);
                }
            }

            let mut succeeded_codec = None;
            let mut last_err = None;
            for (idx, codec) in gpu_candidates.into_iter().enumerate() {
                if cancel.is_cancelled() {
                    cleanup_export_artifacts(&settings.output_path, None);
                    return Err(anyhow!(EXPORT_CANCELLED_ERR));
                }
                if idx > 0 {
                    on_progress(ExportProgress {
                        fraction: 0.0,
                        current_us: 0,
                        total_us,
                        status: format!("Trying fallback GPU ({})...", codec.display_name()),
                    });
                }
                let mut attempt = settings.clone();
                attempt.codec = codec;
                attempt.target_size_mb = None;
                let args = build_export_command_args(project, &attempt);
                match run_ffmpeg_export_pass(
                    &self.ffmpeg_path,
                    &args,
                    total_us,
                    export_fps,
                    0.0,
                    0.99,
                    "Rendering (GPU)...",
                    &cancel,
                    on_progress.as_ref(),
                ) {
                    Ok(()) => {
                        succeeded_codec = Some(codec);
                        break;
                    }
                    Err(e) => {
                        cleanup_export_artifacts(&settings.output_path, None);
                        if cancel.is_cancelled() || e.to_string().contains(EXPORT_CANCELLED_ERR) {
                            return Err(anyhow!(EXPORT_CANCELLED_ERR));
                        }
                        last_err = Some(e);
                    }
                }
            }

            match succeeded_codec {
                Some(codec) => codec,
                None => {
                    let reason = last_err
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "No GPU encoder could start".into());
                    return Err(anyhow!("GPU_EXPORT_FAILED: {reason}"));
                }
            }
        } else {
            let mut attempt = settings.clone();
            attempt.target_size_mb = None;
            let args = build_export_command_args(project, &attempt);
            if let Err(e) = run_ffmpeg_export_pass(
                &self.ffmpeg_path,
                &args,
                total_us,
                export_fps,
                0.0,
                0.99,
                "Rendering (CPU)...",
                &cancel,
                on_progress.as_ref(),
            ) {
                cleanup_export_artifacts(&settings.output_path, None);
                if cancel.is_cancelled() || e.to_string().contains(EXPORT_CANCELLED_ERR) {
                    return Err(anyhow!(EXPORT_CANCELLED_ERR));
                }
                return Err(e);
            }
            ExportCodec::H264Cpu
        };

        if cancel.is_cancelled() {
            cleanup_export_artifacts(&settings.output_path, None);
            return Err(anyhow!(EXPORT_CANCELLED_ERR));
        }

        if let Some(limit_mb) = settings.target_size_mb {
            let limit_bytes = (limit_mb * 1_000_000.0).round() as u64;
            let actual_bytes = std::fs::metadata(&settings.output_path)
                .map(|m| m.len())
                .unwrap_or(0);
            if actual_bytes > limit_bytes {
                let actual_mb = actual_bytes as f64 / 1_000_000.0;
                let tmp_path = precompress_tmp_path(&settings.output_path);
                let _ = std::fs::remove_file(&tmp_path);
                std::fs::rename(&settings.output_path, &tmp_path)
                    .context("Failed to stage temporary MP4 for Discord compression")?;

                let status_prefix =
                    format!("Exceeds {limit_mb:.0} MB ({actual_mb:.1} MB) — compressing...");
                on_progress(ExportProgress {
                    fraction: 0.0,
                    current_us: 0,
                    total_us,
                    status: status_prefix.clone(),
                });

                if chosen_codec.is_gpu() {
                    let mut gpu_candidates = vec![chosen_codec];
                    for g in &self.available_gpu_codecs {
                        if !gpu_candidates.contains(&g.codec) {
                            gpu_candidates.push(g.codec);
                        }
                    }
                    let mut compressed_ok = false;
                    let mut last_err = None;
                    for codec in gpu_candidates {
                        if cancel.is_cancelled() {
                            cleanup_export_artifacts(&settings.output_path, Some(&tmp_path));
                            return Err(anyhow!(EXPORT_CANCELLED_ERR));
                        }
                        let mut comp_settings = settings.clone();
                        comp_settings.codec = codec;
                        let compress_args = build_compress_file_command_args(
                            &tmp_path,
                            &comp_settings.output_path,
                            yuicut_core::us_to_secs(total_us).max(0.1),
                            &comp_settings,
                            limit_mb,
                        );
                        match run_ffmpeg_export_pass(
                            &self.ffmpeg_path,
                            &compress_args,
                            total_us,
                            export_fps,
                            0.0,
                            0.99,
                            &status_prefix,
                            &cancel,
                            on_progress.as_ref(),
                        ) {
                            Ok(()) => {
                                compressed_ok = true;
                                break;
                            }
                            Err(e) => {
                                if cancel.is_cancelled()
                                    || e.to_string().contains(EXPORT_CANCELLED_ERR)
                                {
                                    cleanup_export_artifacts(
                                        &settings.output_path,
                                        Some(&tmp_path),
                                    );
                                    return Err(anyhow!(EXPORT_CANCELLED_ERR));
                                }
                                last_err = Some(e);
                            }
                        }
                    }
                    if !compressed_ok {
                        let _ = std::fs::remove_file(&settings.output_path);
                        let _ = std::fs::rename(&tmp_path, &settings.output_path);
                        let reason = last_err
                            .map(|e| e.to_string())
                            .unwrap_or_else(|| "GPU compression failed".into());
                        return Err(anyhow!("GPU_EXPORT_FAILED: {reason}"));
                    }
                } else {
                    let mut comp_settings = settings.clone();
                    comp_settings.codec = ExportCodec::H264Cpu;
                    let compress_args = build_compress_file_command_args(
                        &tmp_path,
                        &comp_settings.output_path,
                        yuicut_core::us_to_secs(total_us).max(0.1),
                        &comp_settings,
                        limit_mb,
                    );
                    let res = run_ffmpeg_export_pass(
                        &self.ffmpeg_path,
                        &compress_args,
                        total_us,
                        export_fps,
                        0.0,
                        0.99,
                        &status_prefix,
                        &cancel,
                        on_progress.as_ref(),
                    );
                    if let Err(e) = res {
                        if cancel.is_cancelled() || e.to_string().contains(EXPORT_CANCELLED_ERR) {
                            cleanup_export_artifacts(&settings.output_path, Some(&tmp_path));
                            return Err(anyhow!(EXPORT_CANCELLED_ERR));
                        }
                        let _ = std::fs::remove_file(&settings.output_path);
                        let _ = std::fs::rename(&tmp_path, &settings.output_path);
                        return Err(e);
                    }
                }
                let _ = std::fs::remove_file(&tmp_path);
            }
        }

        if cancel.is_cancelled() {
            cleanup_export_artifacts(&settings.output_path, None);
            return Err(anyhow!(EXPORT_CANCELLED_ERR));
        }

        Ok(())
    }
}

fn precompress_tmp_path(output_path: &Path) -> PathBuf {
    let parent = output_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("export");
    parent.join(format!("{stem}.yui_precompress.tmp.mp4"))
}

fn cleanup_export_artifacts(output_path: &Path, tmp_path: Option<&Path>) {
    let _ = std::fs::remove_file(output_path);
    if let Some(tp) = tmp_path {
        let _ = std::fs::remove_file(tp);
    } else {
        let inferred = precompress_tmp_path(output_path);
        let _ = std::fs::remove_file(inferred);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_ffmpeg_export_pass(
    ffmpeg_path: &Path,
    args: &[String],
    total_us: TimeUs,
    fps: f64,
    frac_min: f32,
    frac_max: f32,
    status_prefix: &str,
    cancel: &ExportCancelHandle,
    on_progress: &dyn Fn(ExportProgress),
) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(anyhow!(EXPORT_CANCELLED_ERR));
    }

    let mut child = hidden_command(ffmpeg_path)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to spawn ffmpeg for export")?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stderr_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = String::new();
        if let Some(mut err) = stderr {
            let _ = err.read_to_string(&mut buf);
        }
        buf
    });

    cancel.set_active_child(child);

    let total_frames = (yuicut_core::us_to_secs(total_us) * fps.max(1.0)).max(1.0) as f32;
    let mut max_raw_frac: f32 = 0.0;
    let mut last_emitted_raw: f32 = -1.0;
    let mut last_cur_us: TimeUs = 0;

    if let Some(stdout) = stdout {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if cancel.is_cancelled() {
                break;
            }
            if let Some(val) = line.strip_prefix("out_time_us=") {
                if let Ok(cur_us) = val.trim().parse::<i64>() {
                    if cur_us >= 0 {
                        last_cur_us = cur_us.max(last_cur_us);
                        let raw = (cur_us as f32 / total_us as f32).clamp(0.0, 1.0);
                        if raw > max_raw_frac {
                            max_raw_frac = raw;
                        }
                        if max_raw_frac - last_emitted_raw >= 0.002 {
                            last_emitted_raw = max_raw_frac;
                            let mapped =
                                (frac_min + max_raw_frac * (frac_max - frac_min)).clamp(0.0, 0.99);
                            on_progress(ExportProgress {
                                fraction: mapped,
                                current_us: last_cur_us,
                                total_us,
                                status: format!("{status_prefix} {:.0}%", mapped * 100.0),
                            });
                        }
                    }
                }
            } else if let Some(val) = line.strip_prefix("frame=") {
                if let Ok(frame_num) = val.trim().parse::<f32>() {
                    if frame_num >= 0.0 {
                        let raw = (frame_num / total_frames).clamp(0.0, 1.0);
                        if raw > max_raw_frac {
                            max_raw_frac = raw;
                        }
                        if max_raw_frac - last_emitted_raw >= 0.005 {
                            last_emitted_raw = max_raw_frac;
                            let est_us = (max_raw_frac as f64 * total_us as f64).round() as TimeUs;
                            last_cur_us = last_cur_us.max(est_us);
                            let mapped =
                                (frac_min + max_raw_frac * (frac_max - frac_min)).clamp(0.0, 0.99);
                            on_progress(ExportProgress {
                                fraction: mapped,
                                current_us: last_cur_us,
                                total_us,
                                status: format!("{status_prefix} {:.0}%", mapped * 100.0),
                            });
                        }
                    }
                }
            } else if line.trim() == "progress=end" {
                on_progress(ExportProgress {
                    fraction: frac_max.clamp(0.0, 0.99),
                    current_us: total_us,
                    total_us,
                    status: "Finalizing output file...".into(),
                });
            }
        }
    }

    let status = if let Some(mut child) = cancel.take_active_child() {
        if cancel.is_cancelled() {
            let _ = child.kill();
        }
        child.wait()?
    } else {
        return Err(anyhow!(EXPORT_CANCELLED_ERR));
    };
    let stderr_text = stderr_handle.join().unwrap_or_default();

    if cancel.is_cancelled() {
        return Err(anyhow!(EXPORT_CANCELLED_ERR));
    }

    if !status.success() {
        return Err(anyhow!("FFmpeg export failed: {}", stderr_text.trim()));
    }

    Ok(())
}

pub fn generate_video_proxy(ffmpeg_path: &Path, src_path: &Path, dst_path: &Path) -> Result<()> {
    if let Some(parent) = dst_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create proxy directory {}", parent.display()))?;
    }

    let tmp_path = dst_path.with_extension("tmp.mp4");
    let _ = std::fs::remove_file(&tmp_path);

    let output = hidden_command(ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-threads",
            "2",
            "-i",
        ])
        .arg(src_path)
        .args([
            "-map",
            "0:v:0",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            "scale='min(1280,iw)':'min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=fast_bilinear",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "24",
            "-g",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(&tmp_path)
        .output()
        .with_context(|| {
            format!(
                "Failed to run ffmpeg proxy generation for {}",
                src_path.display()
            )
        })?;

    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(anyhow!(
            "ffmpeg proxy generation failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    if std::fs::rename(&tmp_path, dst_path).is_err() {
        let _ = std::fs::remove_file(dst_path);
        std::fs::rename(&tmp_path, dst_path).with_context(|| {
            format!(
                "Failed to move proxy from {} to {}",
                tmp_path.display(),
                dst_path.display()
            )
        })?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video_stream(
        side_data_rotation: Option<f64>,
        tag_rotate: Option<&str>,
    ) -> FfprobeStream {
        FfprobeStream {
            codec_type: Some("video".into()),
            width: Some(1920),
            height: Some(1080),
            r_frame_rate: Some("30/1".into()),
            avg_frame_rate: Some("30/1".into()),
            duration: None,
            side_data_list: side_data_rotation
                .map(|r| vec![FfprobeSideData { rotation: Some(r) }])
                .unwrap_or_default(),
            tags: tag_rotate.map(|r| FfprobeTags {
                rotate: Some(r.into()),
            }),
        }
    }

    #[test]
    fn test_probe_rotation_swaps_dimensions() {
        for (sd, tag, expected) in [
            (Some(-90.0), None, (1080, 1920)),
            (Some(270.0), None, (1080, 1920)),
            (Some(180.0), None, (1920, 1080)),
            (None, Some("90"), (1080, 1920)),
            (None, Some("-270"), (1080, 1920)),
        ] {
            let parsed = FfprobeOutput {
                streams: vec![video_stream(sd, tag)],
                format: None,
            };
            let (_, _, _, w, h, _) = extract_probe_metadata(&parsed, false);
            assert_eq!(
                (w, h),
                expected,
                "rotation side_data={sd:?} tag={tag:?}"
            );
        }
    }

    #[test]
    fn test_parse_fps_rejects_out_of_range() {
        assert_eq!(parse_fps(Some("1000/1")), None);
        assert_eq!(parse_fps(Some("0/0")), None);
        assert_eq!(parse_fps(Some("0.5")), None);

        let ntsc = parse_fps(Some("30000/1001")).expect("30000/1001 should be Some");
        assert!((ntsc - (30000.0 / 1001.0)).abs() < 1e-6);
        assert_eq!(parse_fps(Some("60/1")), Some(60.0));
        assert_eq!(parse_fps(Some("240/1")), Some(240.0));
    }

    #[test]
    fn test_probe_duration_falls_back_to_audio_stream() {
        let parsed = FfprobeOutput {
            streams: vec![
                video_stream(None, None),
                FfprobeStream {
                    codec_type: Some("audio".into()),
                    width: None,
                    height: None,
                    r_frame_rate: None,
                    avg_frame_rate: None,
                    duration: Some("12.5".into()),
                    side_data_list: Vec::new(),
                    tags: None,
                },
            ],
            format: Some(FfprobeFormat { duration: None }),
        };
        let (has_video, has_audio, dur_secs, _, _, _) = extract_probe_metadata(&parsed, false);
        assert!(has_video);
        assert!(has_audio);
        assert_eq!(dur_secs, 12.5);
    }

    #[test]
    fn test_find_binary_release_and_dev_resolution() {
        struct TempDirGuard(PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("test_find_binary_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("create temp test root");
        let _guard = TempDirGuard(root.clone());

        let name = "fake_ffmpeg_test.exe";

        // Both <exe_dir>/bin/<name> and <exe_dir>/<name> exist -> prefer bin/<name>.
        let exe_dir_both = root.join("case_both");
        let exe_bin_both = exe_dir_both.join("bin");
        std::fs::create_dir_all(&exe_bin_both).expect("create bin dir");
        let in_bin = exe_bin_both.join(name);
        let next_to_exe = exe_dir_both.join(name);
        std::fs::write(&in_bin, b"bin").expect("write bin candidate");
        std::fs::write(&next_to_exe, b"root").expect("write exe dir candidate");
        assert_eq!(find_binary_in_exe_dir(Some(&exe_dir_both), name), in_bin);

        // Only <exe_dir>/<name> exists -> return <exe_dir>/<name>.
        let exe_dir_only = root.join("case_only_exe_dir");
        std::fs::create_dir_all(&exe_dir_only).expect("create exe_dir_only");
        let only_next_to_exe = exe_dir_only.join(name);
        std::fs::write(&only_next_to_exe, b"root").expect("write exe dir candidate");
        assert_eq!(
            find_binary_in_exe_dir(Some(&exe_dir_only), name),
            only_next_to_exe
        );

        // Only <parent>/bin/<name> exists -> release helper does not climb; dev fallback does.
        let parent_dir = root.join("case_parent");
        let child_exe_dir = parent_dir.join("child");
        let parent_bin_dir = parent_dir.join("bin");
        std::fs::create_dir_all(&child_exe_dir).expect("create child_exe_dir");
        std::fs::create_dir_all(&parent_bin_dir).expect("create parent_bin_dir");
        let parent_bin_file = parent_bin_dir.join(name);
        std::fs::write(&parent_bin_file, b"parent_bin").expect("write parent bin candidate");
        assert_eq!(
            find_binary_in_exe_dir(Some(&child_exe_dir), name),
            PathBuf::from(name)
        );
        assert_eq!(
            find_binary_dev_fallback(Some(&child_exe_dir), None, name),
            parent_bin_file
        );

        // Only <cwd>/bin/<name> exists -> dev fallback climbs from cwd.
        let empty_exe_dir = root.join("case_cwd/empty_exe");
        let cwd_dir = root.join("case_cwd/workspace");
        let cwd_bin_dir = cwd_dir.join("bin");
        std::fs::create_dir_all(&empty_exe_dir).expect("create empty_exe_dir");
        std::fs::create_dir_all(&cwd_bin_dir).expect("create cwd_bin_dir");
        let cwd_bin_file = cwd_bin_dir.join(name);
        std::fs::write(&cwd_bin_file, b"cwd_bin").expect("write cwd bin candidate");
        assert_eq!(
            find_binary_dev_fallback(Some(&empty_exe_dir), Some(&cwd_dir), name),
            cwd_bin_file
        );

        // Absent everywhere -> fall back to bare binary name.
        let absent_dir = root.join("case_absent");
        std::fs::create_dir_all(&absent_dir).expect("create absent_dir");
        assert_eq!(
            find_binary_dev_fallback(Some(&absent_dir), Some(&absent_dir), name),
            PathBuf::from(name)
        );
    }
}
