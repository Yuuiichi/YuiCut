use std::path::{Path, PathBuf};
use yuicut_core::{us_to_secs, ClipContent, MediaKind, Project, TextStyle, TimeUs, TrackKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportCodec {
    H264Nvenc,
    H264Amf,
    H264VideoToolbox,
    H264Mf,
    H264Qsv,
    H264Vaapi,
    H264Cpu,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedGpuCodec {
    pub codec: ExportCodec,
    pub display_label: String,
    pub is_dedicated: bool,
    pub probe_ms: u64,
}

impl DetectedGpuCodec {
    /// Dynamic priority ranking across any user PC hardware:
    /// Tier 0: Direct dedicated/native GPU SDK (NVENC, AMF, Apple VideoToolbox)
    /// Tier 1: Dedicated GPU routed via Media Foundation HW (NVIDIA/AMD MFT)
    /// Tier 2: Direct integrated GPU SDK (Intel Quick Sync, Linux VAAPI)
    /// Tier 3: Integrated or generic Media Foundation HW
    /// Within the same tier, lower measured probe latency wins.
    pub fn rank_key(&self) -> (u8, u64) {
        let tier = match self.codec {
            ExportCodec::H264Nvenc | ExportCodec::H264Amf | ExportCodec::H264VideoToolbox => 0,
            ExportCodec::H264Mf if self.is_dedicated => 1,
            ExportCodec::H264Qsv | ExportCodec::H264Vaapi => 2,
            ExportCodec::H264Mf => 3,
            ExportCodec::H264Cpu => 4,
        };
        (tier, self.probe_ms)
    }
}

pub fn detected_cpu_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

pub fn cpu_preset_for_threads(threads: usize, target_size_mode: bool) -> &'static str {
    if target_size_mode {
        if threads >= 12 {
            "medium"
        } else if threads >= 6 {
            "fast"
        } else {
            "veryfast"
        }
    } else if threads >= 12 {
        "fast"
    } else if threads >= 6 {
        "veryfast"
    } else {
        "superfast"
    }
}

impl ExportCodec {
    pub const GPU_PRIORITY: &'static [ExportCodec] = &[
        Self::H264Nvenc,
        Self::H264Amf,
        Self::H264VideoToolbox,
        Self::H264Mf,
        Self::H264Qsv,
        Self::H264Vaapi,
    ];

    pub fn platform_gpu_candidates() -> &'static [ExportCodec] {
        #[cfg(target_os = "windows")]
        {
            &[
                Self::H264Nvenc,
                Self::H264Amf,
                Self::H264Mf,
                Self::H264Qsv,
            ]
        }
        #[cfg(target_os = "macos")]
        {
            &[Self::H264VideoToolbox]
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            &[
                Self::H264Nvenc,
                Self::H264Vaapi,
                Self::H264Qsv,
                Self::H264Amf,
            ]
        }
    }

    pub fn is_gpu(self) -> bool {
        !matches!(self, Self::H264Cpu)
    }

    pub fn pixel_format(self) -> &'static str {
        match self {
            Self::H264Mf | Self::H264Qsv | Self::H264Vaapi => "nv12",
            Self::H264Nvenc | Self::H264Amf | Self::H264VideoToolbox | Self::H264Cpu => "yuv420p",
        }
    }

    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            ExportCodec::H264Nvenc => "h264_nvenc",
            ExportCodec::H264Amf => "h264_amf",
            ExportCodec::H264VideoToolbox => "h264_videotoolbox",
            ExportCodec::H264Mf => "h264_mf",
            ExportCodec::H264Qsv => "h264_qsv",
            ExportCodec::H264Vaapi => "h264_vaapi",
            ExportCodec::H264Cpu => "libx264",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ExportCodec::H264Nvenc => "H.264 (GPU NVIDIA - NVENC)",
            ExportCodec::H264Amf => "H.264 (GPU AMD - AMF)",
            ExportCodec::H264VideoToolbox => "H.264 (GPU Apple - VideoToolbox)",
            ExportCodec::H264Mf => "H.264 (GPU Hardware - Media Foundation)",
            ExportCodec::H264Qsv => "H.264 (GPU Intel - Quick Sync)",
            ExportCodec::H264Vaapi => "H.264 (GPU Linux - VAAPI)",
            ExportCodec::H264Cpu => "H.264 (CPU - libx264)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TargetSizePlan {
    pub target_mb: f64,
    pub video_kbps: u32,
    pub maxrate_kbps: u32,
    pub bufsize_kbps: u32,
    pub audio_kbps: u32,
    pub width: u32,
    pub height: u32,
}

fn downscale_preserving_aspect(w: u32, h: u32, max_long_side: u32) -> (u32, u32) {
    let w = w.max(2);
    let h = h.max(2);
    let long_side = w.max(h);
    if long_side <= max_long_side {
        return ((w / 2 * 2).max(2), (h / 2 * 2).max(2));
    }
    let scale = max_long_side as f64 / long_side as f64;
    let new_w = (((w as f64 * scale).round() as u32) / 2 * 2).max(2);
    let new_h = (((h as f64 * scale).round() as u32) / 2 * 2).max(2);
    (new_w, new_h)
}

/// Computes optimal video/audio bitrates and resolution to keep an exported MP4
/// under `target_mb` (e.g., 20 MB for Discord) for a given timeline duration.
pub fn compute_target_size_plan(
    target_mb: f64,
    duration_secs: f64,
    requested_width: u32,
    requested_height: u32,
) -> TargetSizePlan {
    // 7% safety margin for MP4 container overhead & VBR peaks
    let effective_bytes = target_mb.max(0.5) * 1_000_000.0 * 0.93;
    let total_kbps = (effective_bytes * 8.0) / duration_secs.max(0.5) / 1000.0;

    let audio_kbps = if total_kbps >= 1500.0 {
        128
    } else if total_kbps >= 600.0 {
        96
    } else if total_kbps >= 250.0 {
        64
    } else {
        48
    };

    let raw_video = (total_kbps - audio_kbps as f64).max(120.0);
    let (width, height) = if raw_video < 500.0 {
        downscale_preserving_aspect(requested_width, requested_height, 854)
    } else if raw_video < 1400.0 {
        downscale_preserving_aspect(requested_width, requested_height, 1280)
    } else {
        downscale_preserving_aspect(requested_width, requested_height, requested_width.max(requested_height))
    };

    let video_kbps = (raw_video.round() as u32).clamp(120, 12_000);
    let maxrate_kbps = ((video_kbps as f64) * 1.15).round() as u32;
    let bufsize_kbps = video_kbps * 2;

    TargetSizePlan {
        target_mb,
        video_kbps,
        maxrate_kbps,
        bufsize_kbps,
        audio_kbps,
        width,
        height,
    }
}

#[derive(Debug, Clone)]
pub struct ExportSettings {
    pub output_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: ExportCodec,
    pub crf: u8,
    pub target_size_mb: Option<f64>,
}

impl ExportSettings {
    pub fn from_project(project: &Project, output_path: PathBuf, use_nvenc: bool) -> Self {
        Self {
            output_path,
            width: project.width,
            height: project.height,
            fps: project.fps,
            codec: if use_nvenc {
                ExportCodec::H264Nvenc
            } else {
                ExportCodec::H264Cpu
            },
            crf: 20,
            target_size_mb: None,
        }
    }
}

/// Escapes text for FFmpeg `drawtext` filter.
fn escape_drawtext(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace(':', "\\:")
        .replace('\'', "'\\\\\\''")
        .replace('%', "\\%")
        .replace('\r', "")
        .replace('\n', "\\n")
}

fn escape_font_path(path: &str) -> String {
    path.replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

/// Builds a chained FFmpeg `atempo` filter string for any speed in `0.25..=8.0`
/// keeping every individual `atempo` stage within FFmpeg's valid `[0.5, 2.0]` range.
/// Returns an empty string when speed is effectively `1.0`.
pub fn build_atempo_chain(speed: f32) -> String {
    let s = if speed.is_finite() {
        speed.clamp(0.25, 8.0) as f64
    } else {
        1.0
    };
    if (s - 1.0).abs() < 0.005 {
        return String::new();
    }
    let mut parts = Vec::new();
    let mut rem = s;
    while rem > 2.0 + 1e-6 {
        parts.push("atempo=2.0".to_string());
        rem /= 2.0;
    }
    while rem < 0.5 - 1e-6 {
        parts.push("atempo=0.5".to_string());
        rem /= 0.5;
    }
    if (rem - 1.0).abs() > 0.0005 {
        parts.push(format!("atempo={rem:.4}"));
    }
    parts.join(",")
}

fn default_font_file() -> &'static str {
    if cfg!(windows) {
        "C\\:/Windows/Fonts/arial.ttf"
    } else {
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
    }
}

fn rgba_to_ffmpeg_hex(rgba: [u8; 4]) -> String {
    format!("0x{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
}

/// Builds the complete FFmpeg CLI argument list for exporting a multi-track project
/// with video joining, cuts, Fade-in/Fade-out (video, audio, text), and Text overlays.
pub fn build_export_command_args(project: &Project, settings: &ExportSettings) -> Vec<String> {
    let total_dur_secs = us_to_secs(project.total_duration_us()).max(0.1);
    let size_plan = settings
        .target_size_mb
        .map(|mb| compute_target_size_plan(mb, total_dur_secs, settings.width, settings.height));
    let (w, h) = size_plan
        .map(|p| (p.width, p.height))
        .unwrap_or((settings.width, settings.height));
    let fps = if settings.fps > 0.1 { settings.fps } else { 30.0 };

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-progress".into(),
        "pipe:1".into(),
    ];

    let mut filter_parts: Vec<String> = Vec::new();
    let mut input_idx: usize = 0;

    // Base black canvas for the entire timeline duration
    filter_parts.push(format!(
        "color=c=black:s={w}x{h}:d={total_dur_secs:.4}:r={fps:.3},format=rgba[vbase]"
    ));
    let mut current_v = "vbase".to_string();
    let mut audio_labels: Vec<String> = Vec::new();

    // 1. Visual media clips (bottom-to-top: V1, then V2, etc.)
    for track in project.tracks.iter().rev() {
        if track.hidden || track.kind != TrackKind::Video {
            continue;
        }
        for clip in &track.clips {
            let Some(asset_id) = clip.asset_id() else {
                continue;
            };
            let Some(asset) = project.find_asset(asset_id) else {
                continue;
            };

            let start_s = us_to_secs(clip.timeline_start_us);
            let dur_s = us_to_secs(clip.duration_us);
            let end_s = start_s + dur_s;
            let src_in_s = us_to_secs(clip.source_in_us);
            let speed = clip.effective_speed();
            let src_dur_s = dur_s * speed as f64;
            let fi_s = us_to_secs(clip.fade_in_us.min(clip.duration_us));
            let fo_s = us_to_secs(clip.fade_out_us.min(clip.duration_us));

            if asset.kind == MediaKind::Image {
                args.push("-loop".into());
                args.push("1".into());
                args.push("-t".into());
                args.push(format!("{dur_s:.4}"));
                args.push("-i".into());
                args.push(asset.path.to_string_lossy().into_owned());
            } else {
                args.push("-ss".into());
                args.push(format!("{src_in_s:.4}"));
                args.push("-t".into());
                args.push(format!("{src_dur_s:.4}"));
                args.push("-i".into());
                args.push(asset.path.to_string_lossy().into_owned());
            }

            let idx = input_idx;
            input_idx += 1;

            // Video chain for this clip (transparent overlay with speed, transform, flip & rotation)
            let tr = clip.transform;
            let scale_factor = tr.scale.clamp(0.1, 4.0) as f64;
            let src_w = if asset.width > 0 {
                asset.width as f64
            } else {
                w as f64
            };
            let src_h = if asset.height > 0 {
                asset.height as f64
            } else {
                h as f64
            };
            let fit = (w as f64 / src_w).min(h as f64 / src_h);
            let target_w = (((src_w * fit * scale_factor).round() as u32) / 2 * 2).max(2);
            let target_h = (((src_h * fit * scale_factor).round() as u32) / 2 * 2).max(2);

            let speed_prefix = if asset.kind != MediaKind::Image && (speed - 1.0).abs() > 0.005 {
                format!("setpts=(PTS-STARTPTS)/{speed:.4},")
            } else {
                String::new()
            };
            let mut v_chain = format!(
                "[{idx}:v]{speed_prefix}scale={target_w}:{target_h}:flags=lanczos,setsar=1,fps={fps:.3},format=rgba"
            );

            if tr.flip_h {
                v_chain.push_str(",hflip");
            }
            if tr.flip_v {
                v_chain.push_str(",vflip");
            }
            if tr.rotation_deg.abs() > 0.01 {
                let rad = (tr.rotation_deg as f64).to_radians();
                v_chain.push_str(&format!(
                    ",rotate={rad:.6}:c=none:ow=rotw({rad:.6}):oh=roth({rad:.6})"
                ));
            }

            if fi_s > 0.001 {
                v_chain.push_str(&format!(",fade=t=in:st=0:d={fi_s:.4}:alpha=1"));
            }
            if fo_s > 0.001 {
                let fo_start = (dur_s - fo_s).max(0.0);
                v_chain.push_str(&format!(",fade=t=out:st={fo_start:.4}:d={fo_s:.4}:alpha=1"));
            }
            if fi_s > 0.001 || fo_s > 0.001 {
                // VEGAS Pro Smooth Cubic (3t^2 - 2t^3) on 8-bit alpha channel via LUT
                v_chain.push_str(",lut=a='clip(val*val*(765-2*val)/65025,0,255)'");
            }
            if clip.opacity < 0.999 {
                v_chain.push_str(&format!(",colorchannelmixer=aa={:.3}", clip.opacity.clamp(0.0, 1.0)));
            }

            v_chain.push_str(&format!(",setpts=PTS-STARTPTS+{start_s:.4}/TB[vc{idx}]"));
            filter_parts.push(v_chain);

            let px = tr.pos_x.clamp(-1.0, 1.0);
            let py = tr.pos_y.clamp(-1.0, 1.0);
            let next_v = format!("vmix{idx}");
            filter_parts.push(format!(
                "[{current_v}][vc{idx}]overlay=x=(W-w)/2+({px:.4}*W):y=(H-h)/2+({py:.4}*H):eof_action=pass:shortest=0:enable='between(t,{start_s:.4},{end_s:.4})'[{next_v}]"
            ));
            current_v = next_v;

            // Audio from video clip (if present, track not muted & not detached)
            if asset.has_audio && !track.muted && !clip.audio_detached && clip.volume > 0.001 {
                let delay_ms = (start_s * 1000.0).round() as i64;
                let atempo = build_atempo_chain(speed);
                let mut a_chain = format!("[{idx}:a]atrim=0:{src_dur_s:.4},asetpts=PTS-STARTPTS");
                if !atempo.is_empty() {
                    a_chain.push(',');
                    a_chain.push_str(&atempo);
                    a_chain.push_str(&format!(",atrim=0:{dur_s:.4},asetpts=PTS-STARTPTS"));
                }
                a_chain.push_str(&format!(",volume={:.3}", clip.volume));
                if fi_s > 0.001 {
                    a_chain.push_str(&format!(",afade=t=in:st=0:d={fi_s:.4}:curve=qsin"));
                }
                if fo_s > 0.001 {
                    let fo_start = (dur_s - fo_s).max(0.0);
                    a_chain.push_str(&format!(",afade=t=out:st={fo_start:.4}:d={fo_s:.4}:curve=qsin"));
                }
                a_chain.push_str(&format!(",adelay={delay_ms}|{delay_ms}[ac{idx}]"));
                filter_parts.push(a_chain);
                audio_labels.push(format!("[ac{idx}]"));
            }
        }
    }

    // 2. Standalone Audio tracks (A1, etc.)
    for track in &project.tracks {
        if track.muted || track.kind != TrackKind::Audio {
            continue;
        }
        for clip in &track.clips {
            let Some(asset_id) = clip.asset_id() else {
                continue;
            };
            let Some(asset) = project.find_asset(asset_id) else {
                continue;
            };
            if !asset.has_audio || clip.volume <= 0.001 {
                continue;
            }

            let start_s = us_to_secs(clip.timeline_start_us);
            let dur_s = us_to_secs(clip.duration_us);
            let src_in_s = us_to_secs(clip.source_in_us);
            let speed = clip.effective_speed();
            let src_dur_s = dur_s * speed as f64;
            let fi_s = us_to_secs(clip.fade_in_us.min(clip.duration_us));
            let fo_s = us_to_secs(clip.fade_out_us.min(clip.duration_us));
            let delay_ms = (start_s * 1000.0).round() as i64;

            args.push("-ss".into());
            args.push(format!("{src_in_s:.4}"));
            args.push("-t".into());
            args.push(format!("{src_dur_s:.4}"));
            args.push("-i".into());
            args.push(asset.path.to_string_lossy().into_owned());

            let idx = input_idx;
            input_idx += 1;

            let atempo = build_atempo_chain(speed);
            let mut a_chain = format!("[{idx}:a]atrim=0:{src_dur_s:.4},asetpts=PTS-STARTPTS");
            if !atempo.is_empty() {
                a_chain.push(',');
                a_chain.push_str(&atempo);
                a_chain.push_str(&format!(",atrim=0:{dur_s:.4},asetpts=PTS-STARTPTS"));
            }
            a_chain.push_str(&format!(",volume={:.3}", clip.volume));
            if fi_s > 0.001 {
                a_chain.push_str(&format!(",afade=t=in:st=0:d={fi_s:.4}:curve=qsin"));
            }
            if fo_s > 0.001 {
                let fo_start = (dur_s - fo_s).max(0.0);
                a_chain.push_str(&format!(",afade=t=out:st={fo_start:.4}:d={fo_s:.4}:curve=qsin"));
            }
            a_chain.push_str(&format!(",adelay={delay_ms}|{delay_ms}[ac{idx}]"));
            filter_parts.push(a_chain);
            audio_labels.push(format!("[ac{idx}]"));
        }
    }

    // 3. Text / Title overlays (drawn on top of all video tracks, with Fade-in & Fade-out)
    let mut text_idx = 0usize;
    let font_file = default_font_file();
    for track in project.tracks.iter().rev() {
        if track.hidden || track.kind != TrackKind::Text {
            continue;
        }
        for clip in &track.clips {
            let ClipContent::Text(style) = &clip.content else {
                continue;
            };
            if style.text.trim().is_empty() {
                continue;
            }
            let next_v = format!("vtxt{text_idx}");
            let draw = build_drawtext_filter(
                style,
                us_to_secs(clip.timeline_start_us),
                us_to_secs(clip.duration_us),
                us_to_secs(clip.fade_in_us.min(clip.duration_us)),
                us_to_secs(clip.fade_out_us.min(clip.duration_us)),
                clip.opacity,
                h,
                font_file,
            );
            filter_parts.push(format!("[{current_v}]{draw}[{next_v}]"));
            current_v = next_v;
            text_idx += 1;
        }
    }

    // Final video format conversion matching encoder pixel format requirement
    filter_parts.push(format!(
        "[{current_v}]format={}[vout]",
        settings.codec.pixel_format()
    ));

    // Final audio mix (or silent track if no audio clips exist)
    let audio_map = if audio_labels.is_empty() {
        filter_parts.push(format!(
            "anullsrc=channel_layout=stereo:sample_rate=48000,atrim=0:{total_dur_secs:.4}[aout]"
        ));
        "[aout]"
    } else if audio_labels.len() == 1 {
        let single = audio_labels[0].trim_matches(|c| c == '[' || c == ']');
        filter_parts.push(format!("[{single}]apad=whole_dur={total_dur_secs:.4},atrim=0:{total_dur_secs:.4}[aout]"));
        "[aout]"
    } else {
        let joined = audio_labels.join("");
        let n = audio_labels.len();
        filter_parts.push(format!(
            "{joined}amix=inputs={n}:duration=longest:dropout_transition=0:normalize=0,\
             atrim=0:{total_dur_secs:.4}[aout]"
        ));
        "[aout]"
    };

    args.push("-filter_complex".into());
    args.push(filter_parts.join(";"));
    args.push("-map".into());
    args.push("[vout]".into());
    args.push("-map".into());
    args.push(audio_map.into());

    // Video encoder settings
    push_video_codec_args(&mut args, settings.codec, settings.crf, size_plan.as_ref());

    // Audio encoder settings
    let audio_kbps = size_plan.map(|p| p.audio_kbps).unwrap_or(192);
    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push(format!("{audio_kbps}k"));
    args.push("-movflags".into());
    args.push("+faststart".into());
    args.push(settings.output_path.to_string_lossy().into_owned());

    args
}

/// Builds FFmpeg arguments to compress an already-exported MP4 file so its total size fits
/// under `target_mb` (used conditionally when a normal export exceeds the Discord 20 MB limit).
pub fn build_compress_file_command_args(
    input_path: &Path,
    output_path: &Path,
    duration_secs: f64,
    settings: &ExportSettings,
    target_mb: f64,
) -> Vec<String> {
    let plan = compute_target_size_plan(target_mb, duration_secs, settings.width, settings.height);

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-i".into(),
        input_path.to_string_lossy().into_owned(),
    ];

    if plan.width != settings.width || plan.height != settings.height {
        args.push("-vf".into());
        args.push(format!("scale={}:{}:flags=lanczos", plan.width, plan.height));
    }

    args.push("-pix_fmt".into());
    args.push(settings.codec.pixel_format().into());
    push_video_codec_args(&mut args, settings.codec, settings.crf, Some(&plan));

    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push(format!("{}k", plan.audio_kbps));
    args.push("-movflags".into());
    args.push("+faststart".into());
    args.push(output_path.to_string_lossy().into_owned());

    args
}

fn push_video_codec_args(
    args: &mut Vec<String>,
    codec: ExportCodec,
    crf: u8,
    size_plan: Option<&TargetSizePlan>,
) {
    let cpu_threads = detected_cpu_threads();
    args.push("-c:v".into());
    args.push(codec.ffmpeg_name().into());
    if let Some(plan) = size_plan {
        match codec {
            ExportCodec::H264Cpu => {
                args.push("-preset".into());
                args.push(cpu_preset_for_threads(cpu_threads, true).into());
                args.push("-b:v".into());
                args.push(format!("{}k", plan.video_kbps));
                args.push("-maxrate".into());
                args.push(format!("{}k", plan.maxrate_kbps));
                args.push("-bufsize".into());
                args.push(format!("{}k", plan.bufsize_kbps));
            }
            ExportCodec::H264Nvenc => {
                args.push("-preset".into());
                args.push("p5".into());
                args.push("-rc".into());
                args.push("vbr".into());
                args.push("-b:v".into());
                args.push(format!("{}k", plan.video_kbps));
                args.push("-maxrate".into());
                args.push(format!("{}k", plan.maxrate_kbps));
                args.push("-bufsize".into());
                args.push(format!("{}k", plan.bufsize_kbps));
            }
            ExportCodec::H264Amf => {
                args.push("-rc".into());
                args.push("vbr_peak".into());
                args.push("-b:v".into());
                args.push(format!("{}k", plan.video_kbps));
                args.push("-maxrate".into());
                args.push(format!("{}k", plan.maxrate_kbps));
                args.push("-bufsize".into());
                args.push(format!("{}k", plan.bufsize_kbps));
            }
            ExportCodec::H264VideoToolbox => {
                args.push("-b:v".into());
                args.push(format!("{}k", plan.video_kbps));
                args.push("-maxrate".into());
                args.push(format!("{}k", plan.maxrate_kbps));
            }
            ExportCodec::H264Mf => {
                args.push("-hw_encoding".into());
                args.push("true".into());
                args.push("-b:v".into());
                args.push(format!("{}k", plan.video_kbps));
                args.push("-maxrate".into());
                args.push(format!("{}k", plan.maxrate_kbps));
            }
            ExportCodec::H264Qsv | ExportCodec::H264Vaapi => {
                args.push("-b:v".into());
                args.push(format!("{}k", plan.video_kbps));
                args.push("-maxrate".into());
                args.push(format!("{}k", plan.maxrate_kbps));
                args.push("-bufsize".into());
                args.push(format!("{}k", plan.bufsize_kbps));
            }
        }
    } else {
        match codec {
            ExportCodec::H264Cpu => {
                args.push("-preset".into());
                args.push(cpu_preset_for_threads(cpu_threads, false).into());
                args.push("-crf".into());
                args.push(crf.to_string());
            }
            ExportCodec::H264Nvenc => {
                args.push("-preset".into());
                args.push("p4".into());
                args.push("-cq".into());
                args.push(crf.to_string());
            }
            ExportCodec::H264Amf => {
                args.push("-rc".into());
                args.push("cqp".into());
                args.push("-qp_i".into());
                args.push(crf.to_string());
                args.push("-qp_p".into());
                args.push(crf.to_string());
            }
            ExportCodec::H264VideoToolbox => {
                let q = 100u8.saturating_sub(crf).clamp(45, 90);
                args.push("-q:v".into());
                args.push(q.to_string());
            }
            ExportCodec::H264Mf => {
                let q = 100u8.saturating_sub(crf).clamp(55, 95);
                args.push("-hw_encoding".into());
                args.push("true".into());
                args.push("-rate_control".into());
                args.push("quality".into());
                args.push("-quality".into());
                args.push(q.to_string());
            }
            ExportCodec::H264Qsv => {
                let q = crf.clamp(18, 32);
                args.push("-global_quality".into());
                args.push(q.to_string());
            }
            ExportCodec::H264Vaapi => {
                let q = crf.clamp(18, 34);
                args.push("-qp".into());
                args.push(q.to_string());
            }
        }
    }
}

/// Builds FFmpeg arguments to decode and mix real-time timeline audio starting at `start_us`
/// as raw 48 kHz 16-bit stereo little-endian PCM (`s16le`) to `pipe:1`.
/// Returns `None` if there is no audible clip after `start_us`.
pub fn build_audio_preview_command_args(project: &Project, start_us: TimeUs) -> Option<Vec<String>> {
    let total_us = project.total_duration_us();
    let start_us = start_us.max(0);
    if start_us >= total_us {
        return None;
    }

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
    ];
    let mut filter_parts: Vec<String> = Vec::new();
    let mut audio_labels: Vec<String> = Vec::new();
    let mut input_idx: usize = 0;

    for track in &project.tracks {
        if track.muted || !matches!(track.kind, TrackKind::Video | TrackKind::Audio) {
            continue;
        }
        for clip in &track.clips {
            if clip.timeline_end_us() <= start_us
                || clip.volume <= 0.001
                || (track.kind == TrackKind::Video && clip.audio_detached)
            {
                continue;
            }
            let Some(asset_id) = clip.asset_id() else {
                continue;
            };
            let Some(asset) = project.find_asset(asset_id) else {
                continue;
            };
            if !asset.has_audio {
                continue;
            }

            let speed = clip.effective_speed();
            let (clip_offset_us, delay_ms, src_seek_us, play_dur_us) =
                if clip.timeline_start_us >= start_us {
                    let delay = ((clip.timeline_start_us - start_us) as f64 / 1000.0).round() as i64;
                    (0_i64, delay, clip.source_in_us, clip.duration_us)
                } else {
                    let offset = start_us - clip.timeline_start_us;
                    let src_offset = (offset as f64 * speed as f64).round() as TimeUs;
                    (
                        offset,
                        0_i64,
                        clip.source_in_us + src_offset,
                        clip.duration_us - offset,
                    )
                };

            if play_dur_us < 10_000 {
                continue;
            }

            let src_seek_s = us_to_secs(src_seek_us);
            let play_dur_s = us_to_secs(play_dur_us);
            let src_play_dur_s = play_dur_s * speed as f64;

            args.push("-ss".into());
            args.push(format!("{src_seek_s:.4}"));
            args.push("-t".into());
            args.push(format!("{src_play_dur_s:.4}"));
            args.push("-i".into());
            args.push(asset.path.to_string_lossy().into_owned());

            let idx = input_idx;
            input_idx += 1;

            let atempo = build_atempo_chain(speed);
            let mut chain = format!("[{idx}:a]atrim=0:{src_play_dur_s:.4},asetpts=PTS-STARTPTS");
            if !atempo.is_empty() {
                chain.push(',');
                chain.push_str(&atempo);
                chain.push_str(&format!(",atrim=0:{play_dur_s:.4},asetpts=PTS-STARTPTS"));
            }
            chain.push_str(&format!(
                ",aresample=48000,aformat=sample_fmts=s16:channel_layouts=stereo,volume={:.3}",
                clip.volume
            ));

            let fi_clamped = clip.fade_in_us.min(clip.duration_us);
            if fi_clamped > clip_offset_us {
                let fi_s = us_to_secs(fi_clamped);
                if fi_s > 0.005 {
                    if clip_offset_us == 0 {
                        chain.push_str(&format!(",afade=t=in:st=0:d={fi_s:.4}:curve=qsin"));
                    } else {
                        let off_s = us_to_secs(clip_offset_us);
                        chain.push_str(&format!(
                            ",volume='sin(PI/2*min(1,max(0,(t+{off_s:.4})/{fi_s:.4})))':eval=frame"
                        ));
                    }
                }
            }

            let fo_clamped = clip.fade_out_us.min(clip.duration_us);
            if fo_clamped > 0 {
                let fo_start_local = clip.duration_us.saturating_sub(fo_clamped);
                if clip_offset_us <= fo_start_local {
                    let fo_start_in_played = us_to_secs(fo_start_local - clip_offset_us);
                    let fo_dur = (play_dur_s - fo_start_in_played).max(0.0);
                    if fo_dur > 0.005 {
                        chain.push_str(&format!(
                            ",afade=t=out:st={fo_start_in_played:.4}:d={fo_dur:.4}:curve=qsin"
                        ));
                    }
                } else {
                    let fo_s = us_to_secs(fo_clamped);
                    let clip_dur_s = us_to_secs(clip.duration_us);
                    let off_s = us_to_secs(clip_offset_us);
                    if fo_s > 0.005 {
                        chain.push_str(&format!(
                            ",volume='sin(PI/2*min(1,max(0,({clip_dur_s:.4}-(t+{off_s:.4}))/{fo_s:.4})))':eval=frame"
                        ));
                    }
                }
            }

            if delay_ms > 0 {
                chain.push_str(&format!(",adelay={delay_ms}|{delay_ms}"));
            }

            chain.push_str(&format!("[ac{idx}]"));
            filter_parts.push(chain);
            audio_labels.push(format!("[ac{idx}]"));
        }
    }

    if audio_labels.is_empty() {
        return None;
    }

    let remaining_total_s = us_to_secs(total_us - start_us).max(0.05);
    if audio_labels.len() == 1 {
        let single = audio_labels[0].trim_matches(|c| c == '[' || c == ']');
        filter_parts.push(format!(
            "[{single}]apad=whole_dur={remaining_total_s:.4},atrim=0:{remaining_total_s:.4}[aout]"
        ));
    } else {
        let joined = audio_labels.join("");
        let n = audio_labels.len();
        filter_parts.push(format!(
            "{joined}amix=inputs={n}:duration=longest:dropout_transition=0:normalize=0,\
             apad=whole_dur={remaining_total_s:.4},atrim=0:{remaining_total_s:.4}[aout]"
        ));
    }

    args.push("-filter_complex".into());
    args.push(filter_parts.join(";"));
    args.push("-map".into());
    args.push("[aout]".into());
    args.push("-vn".into());
    args.push("-f".into());
    args.push("s16le".into());
    args.push("-acodec".into());
    args.push("pcm_s16le".into());
    args.push("-ar".into());
    args.push("48000".into());
    args.push("-ac".into());
    args.push("2".into());
    args.push("pipe:1".into());

    Some(args)
}

#[allow(clippy::too_many_arguments)]
fn build_drawtext_filter(
    style: &TextStyle,
    start_s: f64,
    dur_s: f64,
    fi_s: f64,
    fo_s: f64,
    base_opacity: f32,
    export_height: u32,
    font_file: &str,
) -> String {
    let escaped_custom_font = style
        .font_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(escape_font_path);
    let resolved_font = escaped_custom_font.as_deref().unwrap_or(font_file);

    let end_s = start_s + dur_s;
    let escaped = escape_drawtext(&style.text);
    // Scale font size relative to 1080p reference height
    let scale_h = export_height as f32 / 1080.0;
    let scaled_font = ((style.font_size * scale_h).round() as u32).max(12);
    let font_hex = rgba_to_ffmpeg_hex(style.color);
    let max_alpha = (base_opacity * (style.color[3] as f32 / 255.0)).clamp(0.0, 1.0);

    // VEGAS Pro Smooth Cubic (3t^2 - 2t^3) Fade-in & Fade-out alpha expression for FFmpeg drawtext
    let smoothstep = |p: String| {
        format!("pow(min(1,max(0,{p})),2)*(3-2*min(1,max(0,{p})))")
    };
    let alpha_expr = if fi_s > 0.001 && fo_s > 0.001 {
        let fo_start = (end_s - fo_s).max(start_s);
        let in_expr = smoothstep(format!("(t-{start_s:.4})/{fi_s:.4}"));
        let out_expr = smoothstep(format!("({end_s:.4}-t)/{fo_s:.4}"));
        format!(
            "{max_alpha:.3}*if(lt(t,{start_s:.4}+{fi_s:.4}),{in_expr},if(gt(t,{fo_start:.4}),{out_expr},1))"
        )
    } else if fi_s > 0.001 {
        let in_expr = smoothstep(format!("(t-{start_s:.4})/{fi_s:.4}"));
        format!("{max_alpha:.3}*if(lt(t,{start_s:.4}+{fi_s:.4}),{in_expr},1)")
    } else if fo_s > 0.001 {
        let fo_start = (end_s - fo_s).max(start_s);
        let out_expr = smoothstep(format!("({end_s:.4}-t)/{fo_s:.4}"));
        format!("{max_alpha:.3}*if(gt(t,{fo_start:.4}),{out_expr},1)")
    } else {
        format!("{max_alpha:.3}")
    };

    let mut filter = format!(
        "drawtext=fontfile='{resolved_font}':text='{escaped}':fontsize={scaled_font}:\
         fontcolor={font_hex}:alpha='{alpha_expr}':\
         x=(w-text_w)*{:.4}:y=(h-text_h)*{:.4}:\
         enable='between(t,{start_s:.4},{end_s:.4})'",
        style.pos_x.clamp(0.0, 1.0),
        style.pos_y.clamp(0.0, 1.0)
    );

    if style.outline_width > 0.05 {
        let bw = (style.outline_width * scale_h).max(1.0);
        let b_hex = rgba_to_ffmpeg_hex(style.outline_color);
        let b_a = (style.outline_color[3] as f32 / 255.0) * max_alpha;
        filter.push_str(&format!(":borderw={bw:.2}:bordercolor={b_hex}@{b_a:.3}"));
    }

    if style.shadow_enabled {
        let sx = (style.shadow_offset[0] * scale_h).round() as i32;
        let sy = (style.shadow_offset[1] * scale_h).round() as i32;
        let s_hex = rgba_to_ffmpeg_hex(style.shadow_color);
        let s_a = (style.shadow_color[3] as f32 / 255.0) * max_alpha;
        filter.push_str(&format!(":shadowx={sx}:shadowy={sy}:shadowcolor={s_hex}@{s_a:.3}"));
    }

    if style.bg_enabled {
        let bg_hex = rgba_to_ffmpeg_hex(style.bg_color);
        let bg_a = (style.bg_color[3] as f32 / 255.0) * max_alpha;
        filter.push_str(&format!(":box=1:boxcolor={bg_hex}@{bg_a:.3}:boxborderw=14"));
    }

    filter
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;
    use yuicut_core::{add_text_clip_to_track, append_media_clip, secs_to_us, MediaAsset};

    #[test]
    fn test_filtergraph_includes_fades_and_drawtext() {
        let mut project = Project::new_default("ExportTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip1.mkv".into(),
            path: PathBuf::from("clip1.mkv"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(5.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        project.find_clip_mut(c1).unwrap().1.fade_in_us = secs_to_us(1.0);
        project.find_clip_mut(c1).unwrap().1.fade_out_us = secs_to_us(1.0);

        let t1 = project.first_track_index(TrackKind::Text).unwrap();
        add_text_clip_to_track(
            &mut project,
            t1,
            "Intro",
            TextStyle::title_center("Hola YuiCut"),
            secs_to_us(0.5),
            secs_to_us(3.0),
        )
        .unwrap();

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let args = build_export_command_args(&project, &settings);
        let joined = args.join(" ");

        assert!(joined.contains("fade=t=in"));
        assert!(joined.contains("fade=t=out"));
        assert!(joined.contains("lut=a="));
        assert!(joined.contains("afade=t=in"));
        assert!(joined.contains("curve=qsin"));
        assert!(joined.contains("drawtext="));
        assert!(joined.contains("Hola YuiCut"));
        assert!(joined.contains("libx264"));
    }

    #[test]
    fn test_filtergraph_clip_transform_rotate_and_transparent_overlay() {
        let mut project = Project::new_default("TransformTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "overlay.png".into(),
            path: PathBuf::from("overlay.png"),
            kind: MediaKind::Image,
            duration_us: secs_to_us(3.0),
            width: 800,
            height: 600,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        let tr = &mut project.find_clip_mut(c1).unwrap().1.transform;
        tr.scale = 0.5;
        tr.pos_x = 0.25;
        tr.pos_y = -0.15;
        tr.rotation_deg = 45.0;
        tr.flip_h = true;
        tr.flip_v = true;

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let args = build_export_command_args(&project, &settings);
        let joined = args.join(" ");

        // Must NOT use opaque black pad so lower tracks stay visible
        assert!(!joined.contains("pad="));
        // Scaled proportionally to fit 1920x1080 (1440x1080) * 0.5 = 720x540 (even)
        assert!(joined.contains("scale=720:540:flags=lanczos"));
        assert!(joined.contains(",hflip"));
        assert!(joined.contains(",vflip"));
        assert!(joined.contains("rotate="));
        assert!(joined.contains(":c=none:ow=rotw("));
        assert!(joined.contains(":oh=roth("));
        assert!(joined.contains("overlay=x=(W-w)/2+(0.2500*W):y=(H-h)/2+(-0.1500*H)"));
    }

    #[test]
    fn test_filtergraph_drawtext_font_outline_and_shadow() {
        let mut style = TextStyle::title_center("YuiCut");
        style.font_path = Some(r"C:\Windows\Fonts\impact.ttf".into());
        style.outline_width = 4.0;
        style.outline_color = [10, 20, 30, 255];
        style.shadow_enabled = true;
        style.shadow_offset = [5.0, -3.0];
        style.shadow_color = [0, 0, 0, 180];

        let filter = build_drawtext_filter(
            &style,
            0.0,
            3.0,
            0.0,
            0.0,
            1.0,
            1080,
            default_font_file(),
        );

        assert!(filter.contains(r"fontfile='C\:/Windows/Fonts/impact.ttf'"));
        assert!(filter.contains(":borderw=4.00:bordercolor=0x0A141E@1.000"));
        assert!(filter.contains(":shadowx=5:shadowy=-3:shadowcolor=0x000000@"));
    }

    #[test]
    fn test_build_atempo_chain() {
        assert_eq!(build_atempo_chain(1.0), "");
        assert_eq!(build_atempo_chain(0.5), "atempo=0.5000");
        assert_eq!(build_atempo_chain(2.0), "atempo=2.0000");
        assert_eq!(build_atempo_chain(4.0), "atempo=2.0,atempo=2.0000");
        assert_eq!(build_atempo_chain(8.0), "atempo=2.0,atempo=2.0,atempo=2.0000");
        assert_eq!(build_atempo_chain(0.25), "atempo=0.5,atempo=0.5000");

        for spd in [0.25_f32, 0.35, 0.5, 0.75, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0] {
            let chain = build_atempo_chain(spd);
            assert!(!chain.is_empty());
            for part in chain.split(',') {
                let val: f64 = part.strip_prefix("atempo=").unwrap().parse().unwrap();
                assert!((0.5..=2.0).contains(&val), "out-of-range atempo {val} for {spd}");
            }
        }
    }

    #[test]
    fn test_filtergraph_clip_speed_video_and_audio() {
        let mut project = Project::new_default("SpeedExport");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "fast.mp4".into(),
            path: PathBuf::from("fast.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(8.0),
            width: 1280,
            height: 720,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        let clip = project.find_clip_mut(c1).unwrap().1;
        clip.speed = 4.0;
        clip.duration_us = secs_to_us(2.0); // 2s * 4 = 8s source

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let args = build_export_command_args(&project, &settings);
        let joined = args.join(" ");

        assert!(joined.contains("-t 8.0000"));
        assert!(joined.contains("setpts=(PTS-STARTPTS)/4.0000"));
        assert!(joined.contains("atempo=2.0,atempo=2.0000"));

        let preview_args =
            build_audio_preview_command_args(&project, 0).expect("audio preview args");
        let preview_joined = preview_args.join(" ");
        assert!(preview_joined.contains("-t 8.0000"));
        assert!(preview_joined.contains("atempo=2.0,atempo=2.0000"));
    }

    #[test]
    fn test_target_size_plan_math() {
        // 10s @ 20 MB -> plenty of bitrate, keeps 1080p and 128 kbps audio, capped at 12000 kbps
        let short = compute_target_size_plan(20.0, 10.0, 1920, 1080);
        assert_eq!(short.audio_kbps, 128);
        assert_eq!((short.width, short.height), (1920, 1080));
        assert_eq!(short.video_kbps, 12_000);
        assert_eq!(short.bufsize_kbps, 24_000);

        // 150s @ 20 MB -> ~992 total kbps -> 96 kbps audio, ~896 kbps video -> auto 720p
        let medium = compute_target_size_plan(20.0, 150.0, 1920, 1080);
        assert_eq!(medium.audio_kbps, 96);
        assert_eq!((medium.width, medium.height), (1280, 720));
        assert!(medium.video_kbps >= 850 && medium.video_kbps <= 950);

        // 600s (10 min) @ 20 MB -> ~248 total kbps -> 48 kbps audio, ~200 kbps video -> auto 480p
        let long = compute_target_size_plan(20.0, 600.0, 1920, 1080);
        assert_eq!(long.audio_kbps, 48);
        assert_eq!((long.width, long.height), (854, 480));
        assert!(long.video_kbps >= 180 && long.video_kbps <= 220);
    }

    #[test]
    fn test_filtergraph_discord_20mb_mode() {
        let mut project = Project::new_default("DiscordTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip1.mkv".into(),
            path: PathBuf::from("clip1.mkv"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(150.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);
        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        append_media_clip(&mut project, v1, a1_id).unwrap();

        let mut cpu_settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        cpu_settings.target_size_mb = Some(20.0);
        let cpu_args = build_export_command_args(&project, &cpu_settings).join(" ");
        assert!(cpu_args.contains("-b:v "));
        assert!(cpu_args.contains("-maxrate "));
        assert!(cpu_args.contains("-bufsize "));
        assert!(cpu_args.contains("-b:a 96k"));
        assert!(cpu_args.contains("1280x720"));
        assert!(!cpu_args.contains("-crf"));

        let mut nvenc_settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), true);
        nvenc_settings.target_size_mb = Some(20.0);
        let nvenc_args = build_export_command_args(&project, &nvenc_settings).join(" ");
        assert!(nvenc_args.contains("-rc vbr"));
        assert!(nvenc_args.contains("-b:v "));
        assert!(nvenc_args.contains("-maxrate "));
        assert!(nvenc_args.contains("-bufsize "));
        assert!(!nvenc_args.contains("-cq"));
    }

    #[test]
    fn test_audio_preview_filtergraph_mid_clip_and_mute() {
        let mut project = Project::new_default("AudioPreviewTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip1.mkv".into(),
            path: PathBuf::from("clip1.mkv"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(6.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        project.find_clip_mut(c1).unwrap().1.source_in_us = secs_to_us(1.0);

        // Seeking at 2.0s into timeline -> source seek should be 1.0 + 2.0 = 3.0s
        let args = build_audio_preview_command_args(&project, secs_to_us(2.0))
            .expect("expected audio preview args")
            .join(" ");
        assert!(args.contains("-ss 3.0000"));
        assert!(args.contains("-vn"));
        assert!(args.contains("-f s16le"));
        assert!(args.contains("-ar 48000"));

        // Muting V1 should skip all clips and return None
        project.tracks[v1].muted = true;
        assert!(build_audio_preview_command_args(&project, secs_to_us(2.0)).is_none());
    }

    #[test]
    fn test_filtergraph_gpu_mf_and_qsv_codecs() {
        let mut project = Project::new_default("GpuCodecs");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip1.mkv".into(),
            path: PathBuf::from("clip1.mkv"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(10.0),
            width: 1920,
            height: 1080,
            fps: 60.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);
        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        append_media_clip(&mut project, v1, a1_id).unwrap();

        let mut mf_quality = ExportSettings::from_project(&project, PathBuf::from("out_mf.mp4"), false);
        mf_quality.codec = ExportCodec::H264Mf;
        let mf_args = build_export_command_args(&project, &mf_quality).join(" ");
        assert!(mf_args.contains("format=nv12[vout]"));
        assert!(mf_args.contains("-c:v h264_mf"));
        assert!(mf_args.contains("-hw_encoding true"));
        assert!(mf_args.contains("-rate_control quality"));
        assert!(mf_args.contains("-quality 80"));

        let mut qsv_settings =
            ExportSettings::from_project(&project, PathBuf::from("out_qsv.mp4"), false);
        qsv_settings.codec = ExportCodec::H264Qsv;
        let qsv_args = build_export_command_args(&project, &qsv_settings).join(" ");
        assert!(qsv_args.contains("format=nv12[vout]"));
        assert!(qsv_args.contains("-c:v h264_qsv"));
        assert!(qsv_args.contains("-global_quality 20"));

        mf_quality.target_size_mb = Some(20.0);
        let mf_bit_args = build_export_command_args(&project, &mf_quality).join(" ");
        assert!(mf_bit_args.contains("-hw_encoding true"));
        assert!(mf_bit_args.contains("-b:v "));
        assert!(mf_bit_args.contains("-maxrate "));
    }

    #[test]
    fn test_dynamic_gpu_ranking_by_pc_specs() {
        // 1. High-end NVIDIA PC with modern driver: NVENC outranks Media Foundation & QSV
        let mut rtx_pc = [
            DetectedGpuCodec {
                codec: ExportCodec::H264Qsv,
                display_label: ExportCodec::H264Qsv.display_name().into(),
                is_dedicated: false,
                probe_ms: 40,
            },
            DetectedGpuCodec {
                codec: ExportCodec::H264Mf,
                display_label: "NVIDIA H.264 Encoder MFT (Media Foundation HW)".into(),
                is_dedicated: true,
                probe_ms: 60,
            },
            DetectedGpuCodec {
                codec: ExportCodec::H264Nvenc,
                display_label: ExportCodec::H264Nvenc.display_name().into(),
                is_dedicated: true,
                probe_ms: 85,
            },
        ];
        rtx_pc.sort_by_key(|g| g.rank_key());
        assert_eq!(rtx_pc[0].codec, ExportCodec::H264Nvenc);

        // 2. Older/GTX NVIDIA PC where NVENC API mismatch occurs: dedicated MFT outranks iGPU QSV
        let mut gtx_older_driver = [
            DetectedGpuCodec {
                codec: ExportCodec::H264Qsv,
                display_label: ExportCodec::H264Qsv.display_name().into(),
                is_dedicated: false,
                probe_ms: 55,
            },
            DetectedGpuCodec {
                codec: ExportCodec::H264Mf,
                display_label: "NVIDIA H.264 Encoder MFT (Media Foundation HW)".into(),
                is_dedicated: true,
                probe_ms: 90,
            },
        ];
        gtx_older_driver.sort_by_key(|g| g.rank_key());
        assert_eq!(gtx_older_driver[0].codec, ExportCodec::H264Mf);

        // 3. Laptop with Intel iGPU only (integrated MFT): direct Intel QSV beats generic MFT
        let mut intel_laptop = [
            DetectedGpuCodec {
                codec: ExportCodec::H264Mf,
                display_label: "Intel Quick Sync Video H.264 Encoder MFT".into(),
                is_dedicated: false,
                probe_ms: 50,
            },
            DetectedGpuCodec {
                codec: ExportCodec::H264Qsv,
                display_label: ExportCodec::H264Qsv.display_name().into(),
                is_dedicated: false,
                probe_ms: 65,
            },
        ];
        intel_laptop.sort_by_key(|g| g.rank_key());
        assert_eq!(intel_laptop[0].codec, ExportCodec::H264Qsv);

        // 4. Modern AMD PC: direct AMF beats AMD MFT
        let mut amd_pc = [
            DetectedGpuCodec {
                codec: ExportCodec::H264Mf,
                display_label: "AMD H.264 Hardware MFT Encoder".into(),
                is_dedicated: true,
                probe_ms: 45,
            },
            DetectedGpuCodec {
                codec: ExportCodec::H264Amf,
                display_label: ExportCodec::H264Amf.display_name().into(),
                is_dedicated: true,
                probe_ms: 70,
            },
        ];
        amd_pc.sort_by_key(|g| g.rank_key());
        assert_eq!(amd_pc[0].codec, ExportCodec::H264Amf);

        // CPU preset adapts to logical core count
        assert_eq!(cpu_preset_for_threads(4, false), "superfast");
        assert_eq!(cpu_preset_for_threads(8, false), "veryfast");
        assert_eq!(cpu_preset_for_threads(16, false), "fast");
        assert_eq!(cpu_preset_for_threads(4, true), "veryfast");
        assert_eq!(cpu_preset_for_threads(16, true), "medium");
    }
}
