use std::path::{Path, PathBuf};
use yuicut_core::{
    us_to_secs, BlurKind, ClipContent, ClipKeyframes, Easing, Keyframe, KeyframeProperty,
    MediaKind, Project, TextAnimation, TextStyle, TimeUs, TrackKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Mp4H264,
    Mp4Hevc,
    AudioMp3,
    AudioWav,
}

impl ExportFormat {
    pub fn is_audio_only(self) -> bool {
        matches!(self, Self::AudioMp3 | Self::AudioWav)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4H264 | Self::Mp4Hevc => "mp4",
            Self::AudioMp3 => "mp3",
            Self::AudioWav => "wav",
        }
    }
}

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

    pub fn hevc_ffmpeg_name(self) -> &'static str {
        match self {
            ExportCodec::H264Nvenc => "hevc_nvenc",
            ExportCodec::H264Amf => "hevc_amf",
            ExportCodec::H264VideoToolbox => "hevc_videotoolbox",
            ExportCodec::H264Mf => "hevc_mf",
            ExportCodec::H264Qsv => "hevc_qsv",
            ExportCodec::H264Vaapi => "hevc_vaapi",
            ExportCodec::H264Cpu => "libx265",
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
    pub format: ExportFormat,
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
            format: ExportFormat::Mp4H264,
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
        .replace('\r', "")
}

fn escape_font_path(path: &str) -> String {
    path.replace('\\', "/")
        .replace(':', "\\:")
        .replace(',', "\\,")
        .replace(';', "\\;")
        .replace('\'', "'\\\\\\''")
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

/// Builds an FFmpeg `eq=...` filter string when `color` is non-identity.
pub fn build_color_eq_filter(color: &yuicut_core::ColorAdjust) -> Option<String> {
    let c = color.clamped();
    if c.is_identity() {
        return None;
    }
    Some(format!(
        "eq=brightness={:.3}:contrast={:.3}:saturation={:.3}",
        c.brightness, c.contrast, c.saturation
    ))
}

/// Builds an FFmpeg blur or pixelate filter string for a given resolution.
pub fn build_blur_filter(
    blur_kind: BlurKind,
    blur_strength: f32,
    target_w: u32,
    target_h: u32,
) -> Option<String> {
    if blur_kind == BlurKind::None || !blur_strength.is_finite() || blur_strength <= 0.01 {
        return None;
    }
    let s = blur_strength.clamp(0.0, 1.0);
    match blur_kind {
        BlurKind::None => None,
        BlurKind::Blur => {
            let scale_ref = (target_w.max(target_h) as f32 / 1920.0).clamp(0.25, 2.0);
            let raw_r = ((2.0 + s * 22.0) * scale_ref).round() as u32;
            let max_r = (target_w.min(target_h) / 4).max(1);
            let r = raw_r.clamp(1, max_r);
            Some(format!("boxblur=lr={r}:lp=2"))
        }
        BlurKind::Pixelate => {
            let f = (4.0 + s * 36.0).round() as u32;
            let down_w = (target_w / f).max(2);
            let down_h = (target_h / f).max(2);
            Some(format!(
                "scale={down_w}:{down_h}:flags=neighbor,scale={target_w}:{target_h}:flags=neighbor"
            ))
        }
    }
}

fn build_keyframe_expr_with_var(
    kfs: &[Keyframe],
    clip_start_s: f64,
    fallback: f32,
    time_var: &str,
) -> String {
    if kfs.is_empty() {
        return format!("{fallback:.4}");
    }
    if kfs.len() == 1 {
        return format!("{:.4}", kfs[0].value);
    }

    let lt = if clip_start_s.abs() < 1e-6 {
        time_var.to_string()
    } else if clip_start_s > 0.0 {
        format!("({time_var}-{clip_start_s:.4})")
    } else {
        format!("({time_var}+{:.4})", -clip_start_s)
    };

    let mut expr = format!("{:.4}", kfs[kfs.len() - 1].value);
    for i in (0..kfs.len() - 1).rev() {
        let t0 = kfs[i].time_us as f64 / 1_000_000.0;
        let t1 = kfs[i + 1].time_us as f64 / 1_000_000.0;
        let dt = (t1 - t0).max(0.0001);
        let v0 = kfs[i].value as f64;
        let dv = kfs[i + 1].value as f64 - v0;
        let seg = if dv.abs() < 1e-6 {
            format!("{v0:.4}")
        } else {
            let p = format!("(({lt}-{t0:.4})/{dt:.4})");
            let eased = match kfs[i].easing {
                Easing::Linear => p,
                Easing::EaseIn => format!("({p}*{p})"),
                Easing::EaseOut => format!("(1-(1-{p})*(1-{p}))"),
                Easing::EaseInOut => format!("({p}*{p}*(3-2*{p}))"),
            };
            format!("({v0:.4}+({dv:.4})*{eased})")
        };
        expr = format!("if(lte({lt},{t1:.4}),{seg},{expr})");
    }

    let t_first = kfs[0].time_us as f64 / 1_000_000.0;
    let v_first = kfs[0].value as f64;
    format!("if(lte({lt},{t_first:.4}),{v_first:.4},{expr})")
}

/// Builds an FFmpeg expression string evaluating a sorted slice of `Keyframe`s.
///
/// `clip_start_s` offsets `t` into clip-local time:
/// - `0.0`: `lt = t` (filters running before `setpts` / `adelay`)
/// - `> 0.0`: `lt = (t - clip_start_s)` (filters running in timeline time, e.g. `overlay`)
/// - `< 0.0`: `lt = (t + |clip_start_s|)` (trimmed mid-clip audio preview)
pub fn build_keyframe_expr(kfs: &[Keyframe], clip_start_s: f64, fallback: f32) -> String {
    build_keyframe_expr_with_var(kfs, clip_start_s, fallback, "t")
}

fn clip_has_audible_volume(clip: &yuicut_core::Clip) -> bool {
    clip.volume > 0.001 || clip.keyframes.volume.iter().any(|k| k.value > 0.001)
}

fn append_audio_fx_filters(chain: &mut String, clip: &yuicut_core::Clip, is_export: bool) {
    if clip.audio_denoise {
        chain.push_str(",highpass=f=80,afftdn=nf=-25");
    }
    if clip.audio_normalize {
        if is_export {
            chain.push_str(",loudnorm=I=-16:TP=-1.5:LRA=11,aresample=48000");
        } else {
            chain.push_str(",dynaudnorm");
        }
    }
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

/// If `clip` is immediately followed on `track` by an overlapping `Crossfade` clip,
/// returns the crossfade overlap duration (clamped to `clip.duration_us`) to apply as
/// an equal-power audio fade-out (`afade=t=out:...:curve=qsin`) on the outgoing clip.
fn crossfade_out_duration_for_clip(track: &yuicut_core::Track, clip: &yuicut_core::Clip) -> TimeUs {
    let mut out_us: TimeUs = 0;
    for other in &track.clips {
        if other.id == clip.id {
            continue;
        }
        if let Some(yuicut_core::ClipTransition {
            kind: yuicut_core::TransitionKind::Crossfade,
            duration_us,
        }) = other.transition_in
        {
            if yuicut_core::find_previous_adjacent_or_overlapping_clip(track, other.id)
                .is_some_and(|prev_idx| track.clips[prev_idx].id == clip.id)
            {
                let overlap = (clip.timeline_end_us() - other.timeline_start_us).max(0);
                let eff = duration_us.min(overlap).min(clip.duration_us);
                out_us = out_us.max(eff);
            }
        }
    }
    out_us
}

#[allow(clippy::too_many_arguments)]
fn append_audio_clip_chain(
    idx: usize,
    track: &yuicut_core::Track,
    clip: &yuicut_core::Clip,
    start_s: f64,
    dur_s: f64,
    src_dur_s: f64,
    speed: f32,
    filter_parts: &mut Vec<String>,
    audio_labels: &mut Vec<String>,
) {
    let a_fi_s = us_to_secs(clip.effective_fade_in_us());
    let a_fo_s = us_to_secs(
        clip.fade_out_us
            .max(crossfade_out_duration_for_clip(track, clip))
            .min(clip.duration_us),
    );
    let delay_ms = (start_s * 1000.0).round() as i64;
    let atempo = build_atempo_chain(speed);
    let mut a_chain = format!("[{idx}:a]atrim=0:{src_dur_s:.4},asetpts=PTS-STARTPTS");
    if !atempo.is_empty() {
        a_chain.push(',');
        a_chain.push_str(&atempo);
        a_chain.push_str(&format!(",atrim=0:{dur_s:.4},asetpts=PTS-STARTPTS"));
    }
    append_audio_fx_filters(&mut a_chain, clip, true);
    if clip.keyframes.volume.len() >= 2 {
        let vol_expr = build_keyframe_expr(&clip.keyframes.volume, 0.0, clip.volume);
        a_chain.push_str(&format!(",volume='{vol_expr}':eval=frame"));
    } else {
        let eff_vol = clip
            .keyframes
            .evaluate(KeyframeProperty::Volume, 0, clip.volume);
        a_chain.push_str(&format!(",volume={eff_vol:.3}"));
    }
    if a_fi_s > 0.001 {
        a_chain.push_str(&format!(",afade=t=in:st=0:d={a_fi_s:.4}:curve=qsin"));
    }
    if a_fo_s > 0.001 {
        let fo_start = (dur_s - a_fo_s).max(0.0);
        a_chain.push_str(&format!(
            ",afade=t=out:st={fo_start:.4}:d={a_fo_s:.4}:curve=qsin"
        ));
    }
    a_chain.push_str(&format!(",adelay={delay_ms}:all=1[ac{idx}]"));
    filter_parts.push(a_chain);
    audio_labels.push(format!("[ac{idx}]"));
}

fn finalize_audio_mix(
    total_dur_secs: f64,
    audio_labels: &[String],
    filter_parts: &mut Vec<String>,
) -> &'static str {
    if audio_labels.is_empty() {
        filter_parts.push(format!(
            "anullsrc=channel_layout=stereo:sample_rate=48000,atrim=0:{total_dur_secs:.4}[aout]"
        ));
    } else if audio_labels.len() == 1 {
        let single = audio_labels[0].trim_matches(|c| c == '[' || c == ']');
        filter_parts.push(format!(
            "[{single}]apad=whole_dur={total_dur_secs:.4},atrim=0:{total_dur_secs:.4}[aout]"
        ));
    } else {
        let joined = audio_labels.join("");
        let n = audio_labels.len();
        filter_parts.push(format!(
            "{joined}amix=inputs={n}:duration=longest:dropout_transition=0:normalize=0,\
             apad=whole_dur={total_dur_secs:.4},atrim=0:{total_dur_secs:.4}[aout]"
        ));
    }
    "[aout]"
}

#[allow(clippy::too_many_arguments)]
fn append_video_and_text_filtergraph(
    project: &Project,
    w: u32,
    h: u32,
    fps: f64,
    total_dur_secs: f64,
    out_pix_fmt: &str,
    include_video_audio: bool,
    args: &mut Vec<String>,
    filter_parts: &mut Vec<String>,
    input_idx: &mut usize,
    audio_labels: &mut Vec<String>,
) {
    // Base black canvas for the entire timeline duration
    filter_parts.push(format!(
        "color=c=black:s={w}x{h}:d={total_dur_secs:.4}:r={fps:.3},format=rgba[vbase]"
    ));
    let mut current_v = "vbase".to_string();

    // 1. Visual media clips (bottom-to-top: V1, then V2, etc.)
    for (ti, track) in project.tracks.iter().enumerate().rev() {
        if track.kind != TrackKind::Video {
            continue;
        }
        let visual_active = project.is_track_visually_active(ti);
        let collect_audio = include_video_audio && project.is_track_audible(ti);
        if !visual_active && !collect_audio {
            continue;
        }
        let mut sorted_clips: Vec<&yuicut_core::Clip> = track.clips.iter().collect();
        sorted_clips.sort_by_key(|c| c.timeline_start_us);
        for clip in sorted_clips {
            let Some(asset_id) = clip.asset_id() else {
                continue;
            };
            let Some(asset) = project.find_asset(asset_id) else {
                continue;
            };
            let needs_audio = collect_audio
                && asset.has_audio
                && !clip.audio_detached
                && clip_has_audible_volume(clip);
            if !visual_active && !needs_audio {
                continue;
            }

            let start_s = us_to_secs(clip.timeline_start_us);
            let dur_s = us_to_secs(clip.duration_us);
            let src_in_s = us_to_secs(clip.source_in_us);
            let speed = clip.effective_speed();
            let src_dur_s = dur_s * speed as f64;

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

            let idx = *input_idx;
            *input_idx += 1;

            if visual_active {
                let end_s = start_s + dur_s;
                let v_fi_s = us_to_secs(clip.effective_fade_in_us());
                let v_fo_s = us_to_secs(clip.fade_out_us.min(clip.duration_us));

                // Video chain for this clip (transparent overlay with speed, crop, transform, flip & rotation)
                let tr = clip.transform;
                let has_anim_scale = clip.keyframes.scale.len() >= 2;
                let scale_factor = if has_anim_scale {
                    1.0
                } else {
                    clip.keyframes
                        .evaluate(KeyframeProperty::Scale, 0, tr.scale)
                        .clamp(0.1, 4.0) as f64
                };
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
                let (cl, cr, ct, cb) = tr.clamped_crop();
                let vis_w = (1.0 - cl - cr) as f64;
                let vis_h = (1.0 - ct - cb) as f64;
                let fit = (w as f64 / src_w).min(h as f64 / src_h);
                let target_w = (((src_w * vis_w * fit * scale_factor).round() as u32) / 2 * 2).max(2);
                let target_h = (((src_h * vis_h * fit * scale_factor).round() as u32) / 2 * 2).max(2);

                let speed_prefix = if asset.kind != MediaKind::Image {
                    if (speed - 1.0).abs() > 0.005 {
                        format!("setpts=(PTS-STARTPTS)/{speed:.4},")
                    } else {
                        "setpts=PTS-STARTPTS,".to_string()
                    }
                } else {
                    String::new()
                };
                let crop_prefix = if tr.has_crop() {
                    format!(
                        "crop='max(2,iw*{vis_w:.4})':'max(2,ih*{vis_h:.4})':iw*{cl:.4}:ih*{ct:.4},"
                    )
                } else {
                    String::new()
                };
                let eq_part = build_color_eq_filter(&clip.color_adjust)
                    .map(|f| format!(",{f}"))
                    .unwrap_or_default();
                let mut v_chain = format!(
                    "[{idx}:v]{speed_prefix}{crop_prefix}scale={target_w}:{target_h}:flags=lanczos,setsar=1,fps={fps:.3}{eq_part},format=rgba"
                );

                let (blur_kind, blur_strength) = clip.effective_blur();
                if let Some(blur_f) =
                    build_blur_filter(blur_kind, blur_strength, target_w, target_h)
                {
                    v_chain.push(',');
                    v_chain.push_str(&blur_f);
                }

                if tr.flip_h {
                    v_chain.push_str(",hflip");
                }
                if tr.flip_v {
                    v_chain.push_str(",vflip");
                }
                if clip.keyframes.rotation.len() >= 2 {
                    let rot_expr =
                        build_keyframe_expr(&clip.keyframes.rotation, 0.0, tr.rotation_deg);
                    v_chain.push_str(&format!(
                        ",rotate='({rot_expr})*PI/180':c=none:ow='hypot(iw,ih)':oh='hypot(iw,ih)'"
                    ));
                } else {
                    let eff_rot =
                        clip.keyframes
                            .evaluate(KeyframeProperty::Rotation, 0, tr.rotation_deg);
                    if eff_rot.abs() > 0.01 {
                        let rad = (eff_rot as f64).to_radians();
                        v_chain.push_str(&format!(
                            ",rotate={rad:.6}:c=none:ow=rotw({rad:.6}):oh=roth({rad:.6})"
                        ));
                    }
                }

                if v_fi_s > 0.001 {
                    v_chain.push_str(&format!(",fade=t=in:st=0:d={v_fi_s:.4}:alpha=1"));
                }
                if v_fo_s > 0.001 {
                    let fo_start = (dur_s - v_fo_s).max(0.0);
                    v_chain.push_str(&format!(",fade=t=out:st={fo_start:.4}:d={v_fo_s:.4}:alpha=1"));
                }
                if v_fi_s > 0.001 || v_fo_s > 0.001 {
                    // VEGAS Pro Smooth Cubic (3t^2 - 2t^3) on 8-bit alpha channel via LUT
                    v_chain.push_str(",lut=a='clip(val*val*(765-2*val)/65025,0,255)'");
                }
                if clip.keyframes.opacity.len() >= 2 {
                    let op_expr =
                        build_keyframe_expr_with_var(&clip.keyframes.opacity, 0.0, clip.opacity, "T");
                    v_chain.push_str(&format!(
                        ",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*clip({op_expr},0,1)'"
                    ));
                } else {
                    let eff_op = clip
                        .keyframes
                        .evaluate(KeyframeProperty::Opacity, 0, clip.opacity)
                        .clamp(0.0, 1.0);
                    if eff_op < 0.999 {
                        v_chain.push_str(&format!(",colorchannelmixer=aa={eff_op:.3}"));
                    }
                }

                if has_anim_scale {
                    let s_expr = build_keyframe_expr(&clip.keyframes.scale, 0.0, tr.scale);
                    v_chain.push_str(&format!(
                        ",scale=w='max(2,trunc((iw*{s_expr})/2)*2)':h='max(2,trunc((ih*{s_expr})/2)*2)':eval=frame:flags=bilinear"
                    ));
                }

                v_chain.push_str(&format!(",setpts=PTS-STARTPTS+{start_s:.4}/TB[vc{idx}]"));
                filter_parts.push(v_chain);

                let x_param = if clip.keyframes.pos_x.len() >= 2 {
                    let px_expr = build_keyframe_expr(&clip.keyframes.pos_x, start_s, tr.pos_x);
                    format!("x='(W-w)/2+(({px_expr})*W)'")
                } else {
                    let px = clip
                        .keyframes
                        .evaluate(KeyframeProperty::PosX, 0, tr.pos_x)
                        .clamp(-1.0, 1.0);
                    format!("x=(W-w)/2+({px:.4}*W)")
                };
                let y_param = if clip.keyframes.pos_y.len() >= 2 {
                    let py_expr = build_keyframe_expr(&clip.keyframes.pos_y, start_s, tr.pos_y);
                    format!("y='(H-h)/2+(({py_expr})*H)'")
                } else {
                    let py = clip
                        .keyframes
                        .evaluate(KeyframeProperty::PosY, 0, tr.pos_y)
                        .clamp(-1.0, 1.0);
                    format!("y=(H-h)/2+({py:.4}*H)")
                };
                let next_v = format!("vmix{idx}");
                filter_parts.push(format!(
                    "[{current_v}][vc{idx}]overlay={x_param}:{y_param}:eof_action=pass:shortest=0:enable='between(t,{start_s:.4},{end_s:.4})'[{next_v}]"
                ));
                current_v = next_v;
            }

            // Audio from video clip (if present, track not muted & not detached)
            if needs_audio {
                append_audio_clip_chain(
                    idx,
                    track,
                    clip,
                    start_s,
                    dur_s,
                    src_dur_s,
                    speed,
                    filter_parts,
                    audio_labels,
                );
            }
        }
    }

    // 2. Text / Title overlays (drawn on top of all video tracks, with Fade-in & Fade-out)
    let mut text_idx = 0usize;
    let font_file = default_font_file();
    for (ti, track) in project.tracks.iter().enumerate().rev() {
        if track.kind != TrackKind::Text || !project.is_track_visually_active(ti) {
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
                us_to_secs(clip.effective_fade_in_us()),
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

    // Final video format conversion matching encoder / snapshot pixel format requirement
    filter_parts.push(format!("[{current_v}]format={out_pix_fmt}[vout]"));
}

fn append_standalone_audio_tracks(
    project: &Project,
    args: &mut Vec<String>,
    filter_parts: &mut Vec<String>,
    input_idx: &mut usize,
    audio_labels: &mut Vec<String>,
) {
    for (ti, track) in project.tracks.iter().enumerate() {
        if track.kind != TrackKind::Audio || !project.is_track_audible(ti) {
            continue;
        }
        for clip in &track.clips {
            let Some(asset_id) = clip.asset_id() else {
                continue;
            };
            let Some(asset) = project.find_asset(asset_id) else {
                continue;
            };
            if !asset.has_audio || !clip_has_audible_volume(clip) {
                continue;
            }

            let start_s = us_to_secs(clip.timeline_start_us);
            let dur_s = us_to_secs(clip.duration_us);
            let src_in_s = us_to_secs(clip.source_in_us);
            let speed = clip.effective_speed();
            let src_dur_s = dur_s * speed as f64;

            args.push("-ss".into());
            args.push(format!("{src_in_s:.4}"));
            args.push("-t".into());
            args.push(format!("{src_dur_s:.4}"));
            args.push("-i".into());
            args.push(asset.path.to_string_lossy().into_owned());

            let idx = *input_idx;
            *input_idx += 1;

            append_audio_clip_chain(
                idx,
                track,
                clip,
                start_s,
                dur_s,
                src_dur_s,
                speed,
                filter_parts,
                audio_labels,
            );
        }
    }
}

/// Builds the complete FFmpeg CLI argument list for exporting a multi-track project
/// with video joining, cuts, Fade-in/Fade-out (video, audio, text), and Text overlays.
/// When `settings.format.is_audio_only()`, omits all video filtergraph chains.
pub fn build_export_command_args(project: &Project, settings: &ExportSettings) -> Vec<String> {
    let total_dur_secs = us_to_secs(project.total_duration_us()).max(0.1);

    if settings.format.is_audio_only() {
        let mut args: Vec<String> = vec![
            "-y".into(),
            "-hide_banner".into(),
            "-loglevel".into(),
            "error".into(),
            "-progress".into(),
            "pipe:1".into(),
            "-nostats".into(),
        ];
        let mut filter_parts: Vec<String> = Vec::new();
        let mut audio_labels: Vec<String> = Vec::new();
        let mut input_idx: usize = 0;

        for (ti, track) in project.tracks.iter().enumerate().rev() {
            if track.kind != TrackKind::Video || !project.is_track_audible(ti) {
                continue;
            }
            let mut sorted_clips: Vec<&yuicut_core::Clip> = track.clips.iter().collect();
            sorted_clips.sort_by_key(|c| c.timeline_start_us);
            for clip in sorted_clips {
                let Some(asset_id) = clip.asset_id() else {
                    continue;
                };
                let Some(asset) = project.find_asset(asset_id) else {
                    continue;
                };
                if !asset.has_audio || clip.audio_detached || !clip_has_audible_volume(clip) {
                    continue;
                }

                let start_s = us_to_secs(clip.timeline_start_us);
                let dur_s = us_to_secs(clip.duration_us);
                let src_in_s = us_to_secs(clip.source_in_us);
                let speed = clip.effective_speed();
                let src_dur_s = dur_s * speed as f64;

                args.push("-ss".into());
                args.push(format!("{src_in_s:.4}"));
                args.push("-t".into());
                args.push(format!("{src_dur_s:.4}"));
                args.push("-i".into());
                args.push(asset.path.to_string_lossy().into_owned());

                let idx = input_idx;
                input_idx += 1;

                append_audio_clip_chain(
                    idx,
                    track,
                    clip,
                    start_s,
                    dur_s,
                    src_dur_s,
                    speed,
                    &mut filter_parts,
                    &mut audio_labels,
                );
            }
        }

        append_standalone_audio_tracks(
            project,
            &mut args,
            &mut filter_parts,
            &mut input_idx,
            &mut audio_labels,
        );

        let audio_map = finalize_audio_mix(total_dur_secs, &audio_labels, &mut filter_parts);
        args.push("-filter_complex".into());
        args.push(filter_parts.join(";"));
        args.push("-map".into());
        args.push(audio_map.into());
        args.push("-vn".into());

        match settings.format {
            ExportFormat::AudioMp3 => {
                args.push("-c:a".into());
                args.push("libmp3lame".into());
                args.push("-b:a".into());
                args.push("192k".into());
            }
            ExportFormat::AudioWav => {
                args.push("-c:a".into());
                args.push("pcm_s16le".into());
            }
            ExportFormat::Mp4H264 | ExportFormat::Mp4Hevc => unreachable!(),
        }

        args.push(settings.output_path.to_string_lossy().into_owned());
        return args;
    }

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
    let mut audio_labels: Vec<String> = Vec::new();

    append_video_and_text_filtergraph(
        project,
        w,
        h,
        fps,
        total_dur_secs,
        settings.codec.pixel_format(),
        true,
        &mut args,
        &mut filter_parts,
        &mut input_idx,
        &mut audio_labels,
    );

    append_standalone_audio_tracks(
        project,
        &mut args,
        &mut filter_parts,
        &mut input_idx,
        &mut audio_labels,
    );

    let audio_map = finalize_audio_mix(total_dur_secs, &audio_labels, &mut filter_parts);

    args.push("-filter_complex".into());
    args.push(filter_parts.join(";"));
    args.push("-map".into());
    args.push("[vout]".into());
    args.push("-map".into());
    args.push(audio_map.into());

    // Video encoder settings
    args.push("-fps_mode".into());
    args.push("cfr".into());
    push_video_codec_args(
        &mut args,
        settings.codec,
        settings.format,
        settings.crf,
        size_plan.as_ref(),
    );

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

/// Builds FFmpeg CLI arguments to render a single composited frame (PNG/JPEG) at `time_us`.
pub fn build_snapshot_command_args(
    project: &Project,
    time_us: TimeUs,
    output_path: &Path,
) -> Vec<String> {
    let t = time_us.max(0);
    let mut sliced = project.sliced_for_range(t, t + 100_000);
    for track in &mut sliced.tracks {
        for clip in &mut track.clips {
            if let Some((_, orig)) = project.find_clip(clip.id) {
                clip.transform = orig.effective_transform_at(t);
                clip.opacity = orig.effective_opacity_at(t);
                if let ClipContent::Text(ref mut style) = clip.content {
                    if style.animation_in != TextAnimation::None {
                        let local_us = (t - orig.timeline_start_us).max(0);
                        let anim_us = style.effective_anim_in_us();
                        if local_us < anim_us {
                            let p = (local_us as f32 / anim_us as f32).clamp(0.0, 1.0);
                            let ease = 1.0 - (1.0 - p).powi(2);
                            let anim_alpha = match style.animation_in {
                                TextAnimation::Pop => ease,
                                TextAnimation::Fade
                                | TextAnimation::SlideUp
                                | TextAnimation::SlideDown => p,
                                TextAnimation::None => 1.0,
                            };
                            clip.opacity = (clip.opacity * anim_alpha).clamp(0.0, 1.0);
                            let y_offset_norm = match style.animation_in {
                                TextAnimation::SlideUp => (60.0 / 1080.0) * (1.0 - ease),
                                TextAnimation::SlideDown => -(60.0 / 1080.0) * (1.0 - ease),
                                TextAnimation::Pop => (18.0 / 1080.0) * (1.0 - ease),
                                TextAnimation::Fade | TextAnimation::None => 0.0,
                            };
                            style.pos_y = (style.pos_y + y_offset_norm).clamp(0.0, 1.0);
                        }
                        style.animation_in = TextAnimation::None;
                    }
                }
            }
            clip.keyframes = ClipKeyframes::default();
            clip.fade_in_us = 0;
            clip.fade_out_us = 0;
            clip.transition_in = None;
        }
    }
    let w = sliced.width.max(2);
    let h = sliced.height.max(2);
    let fps = if sliced.fps > 0.1 { sliced.fps } else { 30.0 };

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
    ];
    let mut filter_parts: Vec<String> = Vec::new();
    let mut input_idx: usize = 0;
    let mut audio_labels: Vec<String> = Vec::new();

    append_video_and_text_filtergraph(
        &sliced,
        w,
        h,
        fps,
        0.1,
        "rgb24",
        false,
        &mut args,
        &mut filter_parts,
        &mut input_idx,
        &mut audio_labels,
    );

    args.push("-filter_complex".into());
    args.push(filter_parts.join(";"));
    args.push("-map".into());
    args.push("[vout]".into());
    args.push("-an".into());
    args.push("-frames:v".into());
    args.push("1".into());

    let is_jpeg = output_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
    if is_jpeg {
        args.push("-q:v".into());
        args.push("2".into());
    }

    args.push(output_path.to_string_lossy().into_owned());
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
    push_video_codec_args(
        &mut args,
        settings.codec,
        settings.format,
        settings.crf,
        Some(&plan),
    );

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
    format: ExportFormat,
    crf: u8,
    size_plan: Option<&TargetSizePlan>,
) {
    let cpu_threads = detected_cpu_threads();
    let ffmpeg_name = if format == ExportFormat::Mp4Hevc {
        codec.hevc_ffmpeg_name()
    } else {
        codec.ffmpeg_name()
    };
    args.push("-c:v".into());
    args.push(ffmpeg_name.into());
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
    if format == ExportFormat::Mp4Hevc {
        args.push("-tag:v".into());
        args.push("hvc1".into());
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

    for (ti, track) in project.tracks.iter().enumerate() {
        if !project.is_track_audible(ti)
            || !matches!(track.kind, TrackKind::Video | TrackKind::Audio)
        {
            continue;
        }
        for clip in &track.clips {
            if clip.timeline_end_us() <= start_us
                || !clip_has_audible_volume(clip)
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
            append_audio_fx_filters(&mut chain, clip, false);
            chain.push_str(",aresample=48000,aformat=sample_fmts=s16:channel_layouts=stereo");
            if clip.keyframes.volume.len() >= 2 {
                let skip_s = us_to_secs(clip_offset_us);
                let vol_expr = build_keyframe_expr(&clip.keyframes.volume, -skip_s, clip.volume);
                chain.push_str(&format!(",volume='{vol_expr}':eval=frame"));
            } else {
                let eff_vol = clip
                    .keyframes
                    .evaluate(KeyframeProperty::Volume, 0, clip.volume);
                chain.push_str(&format!(",volume={eff_vol:.3}"));
            }

            let fi_clamped = clip.effective_fade_in_us();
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

            let fo_clamped = clip
                .fade_out_us
                .max(crossfade_out_duration_for_clip(track, clip))
                .min(clip.duration_us);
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
                chain.push_str(&format!(",adelay={delay_ms}:all=1"));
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
    let font_alpha = (style.color[3] as f32 / 255.0).clamp(0.0, 1.0);
    let clip_alpha = base_opacity.clamp(0.0, 1.0);

    // VEGAS Pro Smooth Cubic (3t^2 - 2t^3) Fade-in & Fade-out alpha expression for FFmpeg drawtext
    let smoothstep = |p: String| {
        format!("pow(min(1,max(0,{p})),2)*(3-2*min(1,max(0,{p})))")
    };
    let alpha_expr = if fi_s > 0.001 && fo_s > 0.001 {
        let fo_start = (end_s - fo_s).max(start_s);
        let in_expr = smoothstep(format!("(t-{start_s:.4})/{fi_s:.4}"));
        let out_expr = smoothstep(format!("({end_s:.4}-t)/{fo_s:.4}"));
        if fi_s + fo_s > dur_s {
            format!("{clip_alpha:.3}*min({in_expr},{out_expr})")
        } else {
            format!(
                "{clip_alpha:.3}*if(lt(t,{start_s:.4}+{fi_s:.4}),{in_expr},if(gt(t,{fo_start:.4}),{out_expr},1))"
            )
        }
    } else if fi_s > 0.001 {
        let in_expr = smoothstep(format!("(t-{start_s:.4})/{fi_s:.4}"));
        format!("{clip_alpha:.3}*if(lt(t,{start_s:.4}+{fi_s:.4}),{in_expr},1)")
    } else if fo_s > 0.001 {
        let fo_start = (end_s - fo_s).max(start_s);
        let out_expr = smoothstep(format!("({end_s:.4}-t)/{fo_s:.4}"));
        format!("{clip_alpha:.3}*if(gt(t,{fo_start:.4}),{out_expr},1)")
    } else {
        format!("{clip_alpha:.3}")
    };

    let pos_x = style.pos_x.clamp(0.0, 1.0);
    let pos_y = style.pos_y.clamp(0.0, 1.0);
    let y_base = format!("(h-text_h)*{pos_y:.4}");

    let (final_alpha_expr, y_param) = if style.animation_in != TextAnimation::None {
        let anim_d = (style.effective_anim_in_us() as f64 / 1_000_000.0).max(0.05);
        let p_expr = format!("min(1,max(0,(t-{start_s:.4})/{anim_d:.4}))");
        let ease_expr = format!("(1-pow(1-{p_expr},2))");
        let anim_alpha = match style.animation_in {
            TextAnimation::Pop => format!("{alpha_expr}*{ease_expr}"),
            TextAnimation::Fade | TextAnimation::SlideUp | TextAnimation::SlideDown => {
                format!("{alpha_expr}*{p_expr}")
            }
            TextAnimation::None => unreachable!(),
        };
        let slide_px = (60.0 * scale_h).round().max(8.0);
        let pop_px = (18.0 * scale_h).round().max(4.0);
        let y_expr = match style.animation_in {
            TextAnimation::SlideUp => format!("y='{y_base}+{slide_px:.1}*(1-{ease_expr})'"),
            TextAnimation::SlideDown => format!("y='{y_base}-{slide_px:.1}*(1-{ease_expr})'"),
            TextAnimation::Pop => format!("y='{y_base}+{pop_px:.1}*(1-{ease_expr})'"),
            TextAnimation::Fade | TextAnimation::None => format!("y={y_base}"),
        };
        (anim_alpha, y_expr)
    } else {
        (alpha_expr, format!("y={y_base}"))
    };

    let mut filter = format!(
        "drawtext=fontfile='{resolved_font}':text='{escaped}':expansion=none:fontsize={scaled_font}:\
         fontcolor={font_hex}@{font_alpha:.3}:alpha='{final_alpha_expr}':\
         x=(w-text_w)*{pos_x:.4}:{y_param}:\
         enable='between(t,{start_s:.4},{end_s:.4})'"
    );

    if style.outline_width > 0.05 {
        let bw = (style.outline_width * scale_h).max(1.0);
        let b_hex = rgba_to_ffmpeg_hex(style.outline_color);
        let b_a = (style.outline_color[3] as f32 / 255.0).clamp(0.0, 1.0);
        filter.push_str(&format!(":borderw={bw:.2}:bordercolor={b_hex}@{b_a:.3}"));
    }

    if style.shadow_enabled {
        let sx = (style.shadow_offset[0] * scale_h).round() as i32;
        let sy = (style.shadow_offset[1] * scale_h).round() as i32;
        let s_hex = rgba_to_ffmpeg_hex(style.shadow_color);
        let s_a = (style.shadow_color[3] as f32 / 255.0).clamp(0.0, 1.0);
        filter.push_str(&format!(":shadowx={sx}:shadowy={sy}:shadowcolor={s_hex}@{s_a:.3}"));
    }

    if style.bg_enabled {
        let bg_hex = rgba_to_ffmpeg_hex(style.bg_color);
        let bg_a = (style.bg_color[3] as f32 / 255.0).clamp(0.0, 1.0);
        let box_bw = ((14.0 * scale_h).round() as u32).max(2);
        filter.push_str(&format!(":box=1:boxcolor={bg_hex}@{bg_a:.3}:boxborderw={box_bw}"));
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

    #[test]
    fn test_filtergraph_color_adjust_and_audio_fx() {
        let mut project = Project::new_default("FxTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "video.mp4".into(),
            path: PathBuf::from("video.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(5.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a2 = MediaAsset {
            id: Uuid::new_v4(),
            name: "voice.wav".into(),
            path: PathBuf::from("voice.wav"),
            kind: MediaKind::Audio,
            duration_us: secs_to_us(5.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        let au1 = project.first_track_index(TrackKind::Audio).unwrap();
        let c2 = append_media_clip(&mut project, au1, a2_id).unwrap();

        // Identity defaults emit none of the FX filters
        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let default_export = build_export_command_args(&project, &settings).join(" ");
        assert!(!default_export.contains("eq="));
        assert!(!default_export.contains("afftdn"));
        assert!(!default_export.contains("loudnorm"));
        assert!(!default_export.contains("dynaudnorm"));

        let default_preview = build_audio_preview_command_args(&project, 0)
            .expect("preview args")
            .join(" ");
        assert!(!default_preview.contains("afftdn"));
        assert!(!default_preview.contains("dynaudnorm"));

        // Enable color adjust & audio FX
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.color_adjust = yuicut_core::ColorAdjust {
                brightness: 0.12,
                contrast: 1.3,
                saturation: 1.4,
            };
            clip.audio_denoise = true;
            clip.audio_normalize = true;
        }
        {
            let clip = project.find_clip_mut(c2).unwrap().1;
            clip.audio_denoise = true;
            clip.audio_normalize = true;
        }

        let fx_export = build_export_command_args(&project, &settings).join(" ");
        assert!(fx_export.contains("eq=brightness=0.120:contrast=1.300:saturation=1.400"));
        assert!(fx_export.contains("highpass=f=80,afftdn=nf=-25"));
        assert!(fx_export.contains("loudnorm=I=-16:TP=-1.5:LRA=11"));
        assert!(!fx_export.contains("dynaudnorm"));

        let fx_preview = build_audio_preview_command_args(&project, 0)
            .expect("preview args with fx")
            .join(" ");
        assert!(fx_preview.contains("highpass=f=80,afftdn=nf=-25"));
        assert!(fx_preview.contains("dynaudnorm"));
        assert!(!fx_preview.contains("loudnorm"));
    }

    #[test]
    fn test_filtergraph_crossfade_video_and_audio() {
        let mut project = Project::new_default("CrossfadeTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip_a.mp4".into(),
            path: PathBuf::from("clip_a.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(4.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a2 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip_b.mp4".into(),
            path: PathBuf::from("clip_b.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(4.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let _a_id = append_media_clip(&mut project, v1, a1_id).unwrap();
        let b_id = append_media_clip(&mut project, v1, a2_id).unwrap();

        yuicut_core::set_clip_transition(
            &mut project,
            b_id,
            Some(yuicut_core::ClipTransition {
                kind: yuicut_core::TransitionKind::Crossfade,
                duration_us: 1_000_000,
            }),
        )
        .unwrap();

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let export_args = build_export_command_args(&project, &settings);
        let fc_idx = export_args
            .iter()
            .position(|a| a == "-filter_complex")
            .expect("-filter_complex arg");
        let fc_parts: Vec<&str> = export_args[fc_idx + 1].split(';').collect();

        let v0 = fc_parts
            .iter()
            .find(|p| p.starts_with("[0:v]"))
            .expect("[0:v] chain");
        let v1_chain = fc_parts
            .iter()
            .find(|p| p.starts_with("[1:v]"))
            .expect("[1:v] chain");
        let a0 = fc_parts
            .iter()
            .find(|p| p.starts_with("[0:a]"))
            .expect("[0:a] chain");
        let a1_chain = fc_parts
            .iter()
            .find(|p| p.starts_with("[1:a]"))
            .expect("[1:a] chain");

        assert!(v1_chain.contains("fade=t=in:st=0:d=1.0000:alpha=1"));
        assert!(v1_chain.contains("lut=a="));
        assert!(!v0.contains("fade=t=out"));
        assert!(a0.contains("afade=t=out:st=3.0000:d=1.0000:curve=qsin"));
        assert!(a1_chain.contains("afade=t=in:st=0:d=1.0000:curve=qsin"));

        let preview_args =
            build_audio_preview_command_args(&project, 0).expect("audio preview args");
        let p_fc_idx = preview_args
            .iter()
            .position(|a| a == "-filter_complex")
            .expect("preview -filter_complex arg");
        let p_fc = &preview_args[p_fc_idx + 1];
        assert!(p_fc.contains("afade=t=out:st=3.0000:d=1.0000:curve=qsin"));
        assert!(p_fc.contains("afade=t=in:st=0:d=1.0000:curve=qsin"));
    }

    #[test]
    fn test_filtergraph_crop_hevc_audio_formats_and_snapshot() {
        let mut project = Project::new_default("Wave1MediaTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip.mp4".into(),
            path: PathBuf::from("clip.mp4"),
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
        {
            let tr = &mut project.find_clip_mut(c1).unwrap().1.transform;
            tr.crop_left = 0.1;
            tr.crop_right = 0.1;
            tr.crop_top = 0.05;
            tr.crop_bottom = 0.05;
        }

        // Crop filter appears right before scale=
        let h264_settings =
            ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let h264_joined = build_export_command_args(&project, &h264_settings).join(" ");
        let crop_pos = h264_joined
            .find("crop='max(2,iw*")
            .expect("expected crop filter");
        let scale_pos = h264_joined[crop_pos..]
            .find("scale=")
            .expect("expected scale filter after crop");
        assert!(scale_pos > 0);

        // HEVC CPU & NVENC
        let mut hevc_cpu = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        hevc_cpu.format = ExportFormat::Mp4Hevc;
        let hevc_cpu_joined = build_export_command_args(&project, &hevc_cpu).join(" ");
        assert!(hevc_cpu_joined.contains("libx265"));
        assert!(hevc_cpu_joined.contains("-tag:v hvc1"));

        let mut hevc_nvenc =
            ExportSettings::from_project(&project, PathBuf::from("out.mp4"), true);
        hevc_nvenc.format = ExportFormat::Mp4Hevc;
        let hevc_nvenc_joined = build_export_command_args(&project, &hevc_nvenc).join(" ");
        assert!(hevc_nvenc_joined.contains("hevc_nvenc"));
        assert!(hevc_nvenc_joined.contains("-tag:v hvc1"));

        // Audio MP3
        let mut mp3_settings =
            ExportSettings::from_project(&project, PathBuf::from("out.mp3"), false);
        mp3_settings.format = ExportFormat::AudioMp3;
        let mp3_joined = build_export_command_args(&project, &mp3_settings).join(" ");
        assert!(!mp3_joined.contains("[vout]"));
        assert!(!mp3_joined.contains("vbase"));
        assert!(mp3_joined.contains("-vn"));
        assert!(mp3_joined.contains("libmp3lame"));
        assert!(mp3_joined.contains("192k"));
        assert!(mp3_joined.contains("-map [aout]"));

        // Audio WAV
        let mut wav_settings =
            ExportSettings::from_project(&project, PathBuf::from("out.wav"), false);
        wav_settings.format = ExportFormat::AudioWav;
        let wav_joined = build_export_command_args(&project, &wav_settings).join(" ");
        assert!(!wav_joined.contains("[vout]"));
        assert!(!wav_joined.contains("vbase"));
        assert!(wav_joined.contains("-vn"));
        assert!(wav_joined.contains("pcm_s16le"));
        assert!(wav_joined.contains("-map [aout]"));

        // Snapshot (PNG & JPEG)
        let snap_png =
            build_snapshot_command_args(&project, secs_to_us(1.0), Path::new("snap.png")).join(" ");
        assert!(snap_png.contains("-frames:v 1"));
        assert!(snap_png.contains("-an"));
        assert!(snap_png.contains("-map [vout]"));
        assert!(snap_png.contains("-filter_complex"));
        assert!(!snap_png.contains("-q:v 2"));

        let snap_jpg =
            build_snapshot_command_args(&project, secs_to_us(1.0), Path::new("snap.jpg")).join(" ");
        assert!(snap_jpg.contains("-frames:v 1"));
        assert!(snap_jpg.contains("-an"));
        assert!(snap_jpg.contains("-map [vout]"));
        assert!(snap_jpg.contains("-filter_complex"));
        assert!(snap_jpg.contains("-q:v 2"));
    }

    #[test]
    fn test_filtergraph_fps_mode_cfr_and_fontfile_escaping() {
        let mut project = Project::new_default("CfrAndEscapeTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip.mp4".into(),
            path: PathBuf::from("clip.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(3.0),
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

        let h264 = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let h264_args = build_export_command_args(&project, &h264);
        assert!(
            h264_args.windows(2).any(|w| w[0] == "-fps_mode" && w[1] == "cfr"),
            "Mp4H264 export should include -fps_mode cfr"
        );

        let mut hevc = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        hevc.format = ExportFormat::Mp4Hevc;
        let hevc_args = build_export_command_args(&project, &hevc);
        assert!(
            hevc_args.windows(2).any(|w| w[0] == "-fps_mode" && w[1] == "cfr"),
            "Mp4Hevc export should include -fps_mode cfr"
        );

        let mut mp3 = ExportSettings::from_project(&project, PathBuf::from("out.mp3"), false);
        mp3.format = ExportFormat::AudioMp3;
        let mp3_args = build_export_command_args(&project, &mp3);
        assert!(
            !mp3_args.iter().any(|a| a == "-fps_mode"),
            "AudioMp3 export should omit -fps_mode"
        );

        let mut style = TextStyle::title_center("Escape");
        style.font_path = Some(r"C:\My Fonts\Bob's,Bold;v2.ttf".into());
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
        assert!(
            filter.contains(r"fontfile='C\:/My Fonts/Bob'\\\''s\,Bold\;v2.ttf'"),
            "unexpected fontfile escaping in: {filter}"
        );
    }

    #[test]
    fn test_filtergraph_drawtext_percent_newline_alpha_and_boxborderw() {
        let mut style = TextStyle::title_center("100% Ready\r\nLine 2");
        style.color = [255, 255, 255, 128]; // ~0.502 text alpha
        style.outline_width = 3.0;
        style.outline_color = [10, 20, 30, 255]; // independent of style.color[3]
        style.shadow_enabled = true;
        style.shadow_offset = [4.0, 2.0];
        style.shadow_color = [0, 0, 0, 204]; // 0.800 independent of style.color[3]
        style.bg_enabled = true;
        style.bg_color = [0, 0, 0, 128]; // ~0.502 independent of style.color[3]

        // base_opacity = 0.5, overlapping fades (fi + fo > dur)
        let filter = build_drawtext_filter(
            &style,
            1.0,
            2.0,
            1.5,
            1.5,
            0.5,
            2160,
            default_font_file(),
        );

        assert!(filter.contains(":expansion=none:"), "missing expansion=none: {filter}");
        assert!(filter.contains("text='100% Ready\nLine 2'"), "unexpected text escaping: {filter}");
        assert!(!filter.contains(r"\%"), "must not escape percent with expansion=none: {filter}");
        assert!(!filter.contains("\\n"), "must keep literal newline: {filter}");
        assert!(!filter.contains('\r'), "must strip CR: {filter}");

        // fontcolor carries style.color[3], alpha carries only clip_alpha * fade expr
        assert!(filter.contains("fontcolor=0xFFFFFF@0.502:"), "unexpected fontcolor: {filter}");
        assert!(filter.contains("alpha='0.500*min("), "expected overlapping min() fade expr: {filter}");
        // outline/shadow/box carry only their own color alpha (no bleed from color[3] or double clip_alpha)
        assert!(filter.contains(":bordercolor=0x0A141E@1.000"), "unexpected bordercolor: {filter}");
        assert!(filter.contains(":shadowcolor=0x000000@0.800"), "unexpected shadowcolor: {filter}");
        assert!(filter.contains(":boxcolor=0x000000@0.502:boxborderw=28"), "expected scaled boxborderw=28: {filter}");

        // At 720p (scale_h = 720/1080 = 0.6667), boxborderw = round(14 * 0.6667) = 9
        let filter_720 = build_drawtext_filter(
            &style,
            0.0,
            3.0,
            0.0,
            0.0,
            1.0,
            720,
            default_font_file(),
        );
        assert!(filter_720.contains(":boxborderw=9"), "expected scaled boxborderw=9: {filter_720}");
    }

    #[test]
    fn test_filtergraph_snapshot_preserves_mid_fade_opacity() {
        let mut project = Project::new_default("SnapshotFadeTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip.mp4".into(),
            path: PathBuf::from("clip.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(4.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.fade_in_us = secs_to_us(2.0);
            clip.fade_out_us = secs_to_us(2.0);
        }
        let t1 = project.first_track_index(TrackKind::Text).unwrap();
        let txt_id = add_text_clip_to_track(
            &mut project,
            t1,
            "MidFade",
            TextStyle::title_center("Hello"),
            0,
            secs_to_us(4.0),
        )
        .unwrap();
        {
            let txt = project.find_clip_mut(txt_id).unwrap().1;
            txt.fade_in_us = secs_to_us(2.0);
        }

        // At t = 1.0s (halfway through 2.0s fade-in), smoothstep(0.5) = 0.5
        let snap_in =
            build_snapshot_command_args(&project, secs_to_us(1.0), Path::new("snap_in.png"))
                .join(" ");
        assert!(
            snap_in.contains("colorchannelmixer=aa=0.500"),
            "expected baked video opacity 0.500 mid-fade-in: {snap_in}"
        );
        assert!(
            snap_in.contains("alpha='0.500'"),
            "expected baked text opacity 0.500 mid-fade-in: {snap_in}"
        );
        assert!(!snap_in.contains("fade=t=in"), "snapshot must zero fade_in_us: {snap_in}");
        assert!(!snap_in.contains("fade=t=out"), "snapshot must zero fade_out_us: {snap_in}");

        // At t = 3.0s (halfway through 2.0s fade-out), smoothstep(0.5) = 0.5
        let snap_out =
            build_snapshot_command_args(&project, secs_to_us(3.0), Path::new("snap_out.png"))
                .join(" ");
        assert!(
            snap_out.contains("colorchannelmixer=aa=0.500"),
            "expected baked video opacity 0.500 mid-fade-out: {snap_out}"
        );
        assert!(
            snap_out.contains("alpha='1.000'"),
            "expected full text opacity 1.000 after fade-in: {snap_out}"
        );
        assert!(!snap_out.contains("fade=t=out"), "snapshot must zero fade_out_us: {snap_out}");
    }

    #[test]
    fn test_filtergraph_audio_loudnorm_resample_multichannel_and_hidden_video_audio() {
        let mut project = Project::new_default("AudioFixesTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "hidden_video.mp4".into(),
            path: PathBuf::from("hidden_video.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(4.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a2 = MediaAsset {
            id: Uuid::new_v4(),
            name: "bgm.wav".into(),
            path: PathBuf::from("bgm.wav"),
            kind: MediaKind::Audio,
            duration_us: secs_to_us(2.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let vc1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(vc1).unwrap().1;
            clip.audio_normalize = true;
            clip.timeline_start_us = secs_to_us(1.0);
        }
        // Hide video track while leaving it unmuted: audio must still be exported!
        project.tracks[v1].hidden = true;
        project.tracks[v1].muted = false;

        let au1 = project.first_track_index(TrackKind::Audio).unwrap();
        let ac1 = append_media_clip(&mut project, au1, a2_id).unwrap();
        project.find_clip_mut(ac1).unwrap().1.timeline_start_us = secs_to_us(0.5);

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let args = build_export_command_args(&project, &settings);
        let fc_idx = args
            .iter()
            .position(|a| a == "-filter_complex")
            .expect("-filter_complex arg");
        let fc = &args[fc_idx + 1];

        // Hidden video track must NOT emit a video overlay chain, but MUST emit audio chain
        assert!(!fc.contains("[0:v]"), "hidden track must skip video chain: {fc}");
        assert!(fc.contains("[0:a]"), "hidden unmuted video track must keep embedded audio: {fc}");
        assert!(
            fc.contains("loudnorm=I=-16:TP=-1.5:LRA=11,aresample=48000"),
            "loudnorm must resample back to 48kHz: {fc}"
        );
        assert!(
            fc.contains("adelay=1000:all=1"),
            "adelay must delay all channels: {fc}"
        );
        assert!(
            fc.contains("adelay=500:all=1"),
            "adelay must delay all channels on audio tracks: {fc}"
        );
        assert!(
            fc.contains("amix=inputs=2:duration=longest:dropout_transition=0:normalize=0,apad=whole_dur=5.0000,atrim=0:5.0000[aout]"),
            "multi-clip mix must apad to total timeline duration: {fc}"
        );

        // If hidden video track is ALSO muted, its input should be skipped entirely
        project.tracks[v1].muted = true;
        let muted_args = build_export_command_args(&project, &settings).join(" ");
        assert!(
            !muted_args.contains("hidden_video.mp4"),
            "hidden AND muted video track should skip input completely: {muted_args}"
        );

        // Audio preview also uses adelay=...:all=1
        project.tracks[v1].muted = false;
        let preview_args = build_audio_preview_command_args(&project, 0)
            .expect("preview args")
            .join(" ");
        assert!(preview_args.contains("adelay=1000:all=1"), "preview adelay mismatch: {preview_args}");
    }

    #[test]
    fn test_filtergraph_track_solo_video_text_and_audio() {
        let mut project = Project::new_default("SoloTest");
        let a_v1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "v1.mp4".into(),
            path: PathBuf::from("v1.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(2.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a_v2 = MediaAsset {
            id: Uuid::new_v4(),
            name: "v2.mp4".into(),
            path: PathBuf::from("v2.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(2.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let a_au1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "au1.wav".into(),
            path: PathBuf::from("au1.wav"),
            kind: MediaKind::Audio,
            duration_us: secs_to_us(2.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            modified_at_secs: None,
        };
        let a_au2 = MediaAsset {
            id: Uuid::new_v4(),
            name: "au2.wav".into(),
            path: PathBuf::from("au2.wav"),
            kind: MediaKind::Audio,
            duration_us: secs_to_us(2.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            modified_at_secs: None,
        };
        let (v1_asset, v2_asset, au1_asset, au2_asset) = (a_v1.id, a_v2.id, a_au1.id, a_au2.id);
        project.assets.extend([a_v1, a_v2, a_au1, a_au2]);

        let v1_idx = project.first_track_index(TrackKind::Video).unwrap();
        let v2_idx = project.tracks.len();
        project.tracks.push(yuicut_core::Track::new("V2", TrackKind::Video));
        let t1_idx = project.first_track_index(TrackKind::Text).unwrap();
        let t2_idx = project.tracks.len();
        project.tracks.push(yuicut_core::Track::new("T2", TrackKind::Text));
        let au1_idx = project.first_track_index(TrackKind::Audio).unwrap();
        let au2_idx = project.tracks.len();
        project.tracks.push(yuicut_core::Track::new("A2", TrackKind::Audio));

        append_media_clip(&mut project, v1_idx, v1_asset).unwrap();
        append_media_clip(&mut project, v2_idx, v2_asset).unwrap();
        add_text_clip_to_track(
            &mut project,
            t1_idx,
            "T1",
            TextStyle::title_center("SoloAlpha"),
            0,
            secs_to_us(2.0),
        )
        .unwrap();
        add_text_clip_to_track(
            &mut project,
            t2_idx,
            "T2",
            TextStyle::title_center("SoloBeta"),
            0,
            secs_to_us(2.0),
        )
        .unwrap();
        append_media_clip(&mut project, au1_idx, au1_asset).unwrap();
        append_media_clip(&mut project, au2_idx, au2_asset).unwrap();

        let video_settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let audio_settings = ExportSettings {
            format: ExportFormat::AudioWav,
            ..video_settings.clone()
        };

        // 1. Solo Video track V2: only V2 video/audio kept; V1, T1, T2, AU1, AU2?
        // Note: visual solo and audio solo are independent domains or track-level per core rules.
        project.tracks[v2_idx].solo = true;
        let args = build_export_command_args(&project, &video_settings).join(" ");
        assert!(args.contains("v2.mp4"), "soloed V2 must be included: {args}");
        assert!(!args.contains("v1.mp4"), "non-solo V1 must be excluded: {args}");
        assert!(!args.contains("au1.wav"), "non-solo AU1 must be excluded: {args}");
        assert!(!args.contains("au2.wav"), "non-solo AU2 must be excluded: {args}");

        let ao_args = build_export_command_args(&project, &audio_settings).join(" ");
        assert!(ao_args.contains("v2.mp4"), "audio-only export must include soloed V2: {ao_args}");
        assert!(!ao_args.contains("v1.mp4"), "audio-only export must exclude non-solo V1: {ao_args}");
        assert!(!ao_args.contains("au1.wav"), "audio-only export must exclude non-solo AU1: {ao_args}");

        let prev = build_audio_preview_command_args(&project, 0)
            .expect("preview args")
            .join(" ");
        assert!(prev.contains("v2.mp4"), "preview must include soloed V2: {prev}");
        assert!(!prev.contains("v1.mp4"), "preview must exclude non-solo V1: {prev}");
        assert!(!prev.contains("au1.wav"), "preview must exclude non-solo AU1: {prev}");

        // hidden/muted are still respected even on a soloed Video track
        project.tracks[v2_idx].hidden = true;
        let hidden_args = build_export_command_args(&project, &video_settings).join(" ");
        assert!(!hidden_args.contains("[0:v]"), "soloed+hidden V2 must skip video chain: {hidden_args}");
        assert!(hidden_args.contains("[0:a]"), "soloed+hidden+unmuted V2 must keep audio: {hidden_args}");

        project.tracks[v2_idx].muted = true;
        let hm_args = build_export_command_args(&project, &video_settings).join(" ");
        assert!(!hm_args.contains("v2.mp4"), "soloed+hidden+muted V2 must be excluded: {hm_args}");
        assert!(
            build_audio_preview_command_args(&project, 0).is_none(),
            "soloed+muted V2 with no other soloed audible track must yield no audio preview"
        );
        project.tracks[v2_idx].hidden = false;
        project.tracks[v2_idx].muted = false;
        project.tracks[v2_idx].solo = false;

        // 2. Solo Text track T2: only T2 text drawn; hidden still respected on soloed text track
        project.tracks[t2_idx].solo = true;
        let txt_args = build_export_command_args(&project, &video_settings).join(" ");
        assert!(txt_args.contains("SoloBeta"), "soloed T2 must be rendered: {txt_args}");
        assert!(!txt_args.contains("SoloAlpha"), "non-solo T1 must be excluded: {txt_args}");

        project.tracks[t2_idx].hidden = true;
        let txt_hidden = build_export_command_args(&project, &video_settings).join(" ");
        assert!(!txt_hidden.contains("SoloBeta"), "soloed+hidden T2 must be excluded: {txt_hidden}");
        project.tracks[t2_idx].hidden = false;
        project.tracks[t2_idx].solo = false;

        // 3. Solo Audio track AU2: only AU2 audible in export and preview; muted still respected
        project.tracks[au2_idx].solo = true;
        let au_export = build_export_command_args(&project, &audio_settings).join(" ");
        assert!(au_export.contains("au2.wav"), "soloed AU2 must be exported: {au_export}");
        assert!(!au_export.contains("au1.wav"), "non-solo AU1 must be excluded: {au_export}");
        assert!(!au_export.contains("v1.mp4"), "non-solo V1 must be excluded: {au_export}");

        let au_prev = build_audio_preview_command_args(&project, 0)
            .expect("preview args")
            .join(" ");
        assert!(au_prev.contains("au2.wav"), "preview must include soloed AU2: {au_prev}");
        assert!(!au_prev.contains("au1.wav"), "preview must exclude non-solo AU1: {au_prev}");
        assert!(!au_prev.contains("v1.mp4"), "preview must exclude non-solo V1: {au_prev}");

        project.tracks[au2_idx].muted = true;
        assert!(
            build_audio_preview_command_args(&project, 0).is_none(),
            "soloed+muted AU2 must yield no audio preview"
        );
        let au_muted = build_export_command_args(&project, &audio_settings).join(" ");
        assert!(!au_muted.contains("au2.wav"), "soloed+muted AU2 must be excluded: {au_muted}");
    }

    #[test]
    fn test_build_blur_filter_blur_pixelate_and_clamping() {
        assert!(build_blur_filter(BlurKind::None, 0.8, 1920, 1080).is_none());
        assert!(build_blur_filter(BlurKind::Blur, 0.0, 1920, 1080).is_none());
        assert!(build_blur_filter(BlurKind::Blur, 0.01, 1920, 1080).is_none());
        assert!(build_blur_filter(BlurKind::Blur, f32::NAN, 1920, 1080).is_none());

        // Normal 1080p blur at 50%: scale_ref = 1.0, raw_r = round(2 + 11) = 13, max_r = 270 -> 13
        let blur_hd = build_blur_filter(BlurKind::Blur, 0.5, 1920, 1080).unwrap();
        assert_eq!(blur_hd, "boxblur=lr=13:lp=2");

        // Preview-scaled 960x540 blur at 50%: scale_ref = 0.5, raw_r = round(13 * 0.5) = 7
        let blur_preview = build_blur_filter(BlurKind::Blur, 0.5, 960, 540).unwrap();
        assert_eq!(blur_preview, "boxblur=lr=7:lp=2");

        // Small 16x16 clip at 100%: scale_ref clamped to 0.25, raw_r = 6, max_r = (16 / 4) = 4 -> clamped to 4
        let blur_small = build_blur_filter(BlurKind::Blur, 1.0, 16, 16).unwrap();
        assert_eq!(blur_small, "boxblur=lr=4:lp=2");

        // Pixelate at 50% on 1280x720: f = round(4 + 18) = 22 -> down 58x32, up 1280x720
        let pix = build_blur_filter(BlurKind::Pixelate, 0.5, 1280, 720).unwrap();
        assert_eq!(
            pix,
            "scale=58:32:flags=neighbor,scale=1280:720:flags=neighbor"
        );
    }

    #[test]
    fn test_filtergraph_clip_blur_placement() {
        let mut project = Project::new_default("BlurExportTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip.mp4".into(),
            path: PathBuf::from("clip.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(3.0),
            width: 1280,
            height: 720,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.blur_kind = BlurKind::Blur;
            clip.blur_strength = 0.5;
            clip.transform.flip_h = true;
        }

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let joined = build_export_command_args(&project, &settings).join(" ");
        assert!(
            joined.contains(",format=rgba,boxblur=lr=13:lp=2,hflip"),
            "expected blur right after format=rgba and before hflip: {joined}"
        );
    }

    #[test]
    fn test_filtergraph_drawtext_animations() {
        let base_style = TextStyle::title_center("Animated");

        // Fade: animated alpha, static y
        let mut fade_style = base_style.clone();
        fade_style.animation_in = TextAnimation::Fade;
        fade_style.anim_in_us = secs_to_us(0.5);
        let fade_f = build_drawtext_filter(
            &fade_style,
            1.0,
            3.0,
            0.0,
            0.0,
            1.0,
            1080,
            default_font_file(),
        );
        assert!(
            fade_f.contains("alpha='1.000*min(1,max(0,(t-1.0000)/0.5000))'"),
            "unexpected Fade alpha: {fade_f}"
        );
        assert!(
            fade_f.contains(":y=(h-text_h)*0.5000:"),
            "Fade should keep static y: {fade_f}"
        );

        // SlideUp: animated alpha and y with +60.0*(1-ease)
        let mut up_style = base_style.clone();
        up_style.animation_in = TextAnimation::SlideUp;
        up_style.anim_in_us = secs_to_us(0.5);
        let up_f = build_drawtext_filter(
            &up_style,
            1.0,
            3.0,
            0.0,
            0.0,
            1.0,
            1080,
            default_font_file(),
        );
        assert!(
            up_f.contains("alpha='1.000*min(1,max(0,(t-1.0000)/0.5000))'"),
            "unexpected SlideUp alpha: {up_f}"
        );
        assert!(
            up_f.contains(
                ":y='(h-text_h)*0.5000+60.0*(1-(1-pow(1-min(1,max(0,(t-1.0000)/0.5000)),2)))':"
            ),
            "unexpected SlideUp y: {up_f}"
        );

        // SlideDown: animated alpha and y with -60.0*(1-ease)
        let mut down_style = base_style.clone();
        down_style.animation_in = TextAnimation::SlideDown;
        down_style.anim_in_us = secs_to_us(0.5);
        let down_f = build_drawtext_filter(
            &down_style,
            1.0,
            3.0,
            0.0,
            0.0,
            1.0,
            1080,
            default_font_file(),
        );
        assert!(
            down_f.contains("alpha='1.000*min(1,max(0,(t-1.0000)/0.5000))'"),
            "unexpected SlideDown alpha: {down_f}"
        );
        assert!(
            down_f.contains(
                ":y='(h-text_h)*0.5000-60.0*(1-(1-pow(1-min(1,max(0,(t-1.0000)/0.5000)),2)))':"
            ),
            "unexpected SlideDown y: {down_f}"
        );

        // Pop: eased alpha and y with +18.0*(1-ease)
        let mut pop_style = base_style;
        pop_style.animation_in = TextAnimation::Pop;
        pop_style.anim_in_us = secs_to_us(0.4);
        let pop_f = build_drawtext_filter(
            &pop_style,
            2.0,
            3.0,
            0.5,
            0.0,
            0.8,
            1080,
            default_font_file(),
        );
        assert!(
            pop_f.contains("*(1-pow(1-min(1,max(0,(t-2.0000)/0.4000)),2))'"),
            "unexpected Pop alpha: {pop_f}"
        );
        assert!(
            pop_f.contains(
                ":y='(h-text_h)*0.5000+18.0*(1-(1-pow(1-min(1,max(0,(t-2.0000)/0.4000)),2)))':"
            ),
            "unexpected Pop y: {pop_f}"
        );
    }

    #[test]
    fn test_build_keyframe_expr_all_easings_and_offsets() {
        // 0 keyframes -> fallback
        assert_eq!(build_keyframe_expr(&[], 0.0, 0.75), "0.7500");

        // 1 keyframe -> constant keyframe value
        let single = [Keyframe {
            time_us: secs_to_us(1.0),
            value: 1.5,
            easing: Easing::Linear,
        }];
        assert_eq!(build_keyframe_expr(&single, 0.0, 0.25), "1.5000");

        // 2 keyframes: Linear with clip_start_s = 0.0
        let linear = [
            Keyframe {
                time_us: secs_to_us(0.0),
                value: 0.0,
                easing: Easing::Linear,
            },
            Keyframe {
                time_us: secs_to_us(2.0),
                value: 1.0,
                easing: Easing::Linear,
            },
        ];
        assert_eq!(
            build_keyframe_expr(&linear, 0.0, 0.0),
            "if(lte(t,0.0000),0.0000,if(lte(t,2.0000),(0.0000+(1.0000)*((t-0.0000)/2.0000)),1.0000))"
        );

        // Positive clip_start_s -> (t-start)
        let shifted_pos = build_keyframe_expr(&linear, 3.0, 0.0);
        assert!(shifted_pos.contains("(t-3.0000)"), "expected (t-3.0000) in: {shifted_pos}");

        // Negative clip_start_s -> (t+skip)
        let shifted_neg = build_keyframe_expr(&linear, -1.5, 0.0);
        assert!(shifted_neg.contains("(t+1.5000)"), "expected (t+1.5000) in: {shifted_neg}");

        // 4 keyframes covering EaseIn, EaseOut, EaseInOut
        let multi = [
            Keyframe {
                time_us: secs_to_us(0.0),
                value: 0.0,
                easing: Easing::EaseIn,
            },
            Keyframe {
                time_us: secs_to_us(1.0),
                value: 1.0,
                easing: Easing::EaseOut,
            },
            Keyframe {
                time_us: secs_to_us(2.0),
                value: 0.5,
                easing: Easing::EaseInOut,
            },
            Keyframe {
                time_us: secs_to_us(4.0),
                value: 2.0,
                easing: Easing::Linear,
            },
        ];
        let expr = build_keyframe_expr(&multi, 0.0, 0.0);
        // EaseIn: (p*p)
        assert!(
            expr.contains("(((t-0.0000)/1.0000)*((t-0.0000)/1.0000))"),
            "missing EaseIn segment: {expr}"
        );
        // EaseOut: (1-(1-p)*(1-p))
        assert!(
            expr.contains("(1-(1-((t-1.0000)/1.0000))*(1-((t-1.0000)/1.0000)))"),
            "missing EaseOut segment: {expr}"
        );
        // EaseInOut: (p*p*(3-2*p))
        assert!(
            expr.contains("(((t-2.0000)/2.0000)*((t-2.0000)/2.0000)*(3-2*((t-2.0000)/2.0000)))"),
            "missing EaseInOut segment: {expr}"
        );
    }

    #[test]
    fn test_filtergraph_export_with_all_animated_keyframes() {
        let mut project = Project::new_default("KeyframeExportTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "kf_clip.mp4".into(),
            path: PathBuf::from("kf_clip.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(4.0),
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
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.timeline_start_us = secs_to_us(1.0);
            // Base volume 0.0 must NOT cause clip audio to be skipped when keyframes animate up
            clip.volume = 0.0;
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosX, 0, -0.2, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosX, secs_to_us(2.0), 0.2, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosY, 0, -0.1, Easing::EaseIn);
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosY, secs_to_us(2.0), 0.1, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, 0, 0.5, Easing::EaseOut);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, secs_to_us(2.0), 1.5, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Rotation, 0, 0.0, Easing::EaseInOut);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Rotation, secs_to_us(2.0), 90.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, 0, 0.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, secs_to_us(2.0), 1.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, 0, 0.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, secs_to_us(2.0), 1.0, Easing::Linear);
        }

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let args = build_export_command_args(&project, &settings);
        let fc_idx = args
            .iter()
            .position(|a| a == "-filter_complex")
            .expect("-filter_complex arg");
        let fc = &args[fc_idx + 1];

        // Scale: base 1.0x lanczos + animated eval=frame bilinear at end of v_chain
        assert!(
            fc.contains("scale=1920:1080:flags=lanczos,setsar=1"),
            "expected base lanczos scale: {fc}"
        );
        assert!(
            fc.contains(",scale=w='max(2,trunc((iw*if(")
                && fc.contains(":eval=frame:flags=bilinear,setpts=PTS-STARTPTS+1.0000/TB[vc0]"),
            "expected animated scale filter at end of v_chain right before setpts: {fc}"
        );
        // Rotation: hypot(iw,ih)
        assert!(
            fc.contains("rotate='(if(lte(t,0.0000),0.0000,") && fc.contains(":c=none:ow='hypot(iw,ih)':oh='hypot(iw,ih)'"),
            "expected animated rotate filter: {fc}"
        );
        // Opacity: geq uses uppercase T instead of lowercase t
        assert!(
            fc.contains(",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*clip(if(lte(T,0.0000),0.0000,"),
            "expected animated opacity geq filter with uppercase T: {fc}"
        );
        assert!(!fc.contains("colorchannelmixer"), "should not use colorchannelmixer with animated opacity: {fc}");
        // PosX / PosY in overlay (timeline time -> t-1.0000)
        assert!(
            fc.contains("overlay=x='(W-w)/2+((if(lte((t-1.0000),0.0000),-0.2000,"),
            "expected animated overlay x: {fc}"
        );
        assert!(
            fc.contains(":y='(H-h)/2+((if(lte((t-1.0000),0.0000),-0.1000,"),
            "expected animated overlay y: {fc}"
        );
        // Volume: eval=frame in audio chain
        assert!(
            fc.contains(",volume='if(lte(t,0.0000),0.0000,") && fc.contains("':eval=frame"),
            "expected animated volume filter: {fc}"
        );
    }

    #[test]
    fn test_audio_preview_filtergraph_with_volume_keyframes_and_mid_clip_offset() {
        let mut project = Project::new_default("KeyframeAudioPreviewTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "bgm.wav".into(),
            path: PathBuf::from("bgm.wav"),
            kind: MediaKind::Audio,
            duration_us: secs_to_us(6.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let au1 = project.first_track_index(TrackKind::Audio).unwrap();
        let c1 = append_media_clip(&mut project, au1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.volume = 0.0; // must still be included because keyframes animate up
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, 0, 0.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, secs_to_us(4.0), 1.0, Easing::Linear);
        }

        // From start (offset = 0)
        let start_args = build_audio_preview_command_args(&project, 0)
            .expect("audio preview from start")
            .join(" ");
        assert!(
            start_args.contains(",volume='if(lte(t,0.0000),0.0000,")
                && start_args.contains("':eval=frame"),
            "expected animated volume from start: {start_args}"
        );

        // Mid-clip seek at 2.0s -> lt = (t+2.0000)
        let mid_args = build_audio_preview_command_args(&project, secs_to_us(2.0))
            .expect("audio preview mid-clip")
            .join(" ");
        assert!(
            mid_args.contains(",volume='if(lte((t+2.0000),0.0000),0.0000,")
                && mid_args.contains("':eval=frame"),
            "expected animated volume with mid-clip offset (t+2.0000): {mid_args}"
        );
    }

    #[test]
    fn test_filtergraph_without_keyframes_preserves_static_filters() {
        let mut project = Project::new_default("StaticFastPathTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "static.mp4".into(),
            path: PathBuf::from("static.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(3.0),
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
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.transform.scale = 0.5;
            clip.transform.rotation_deg = 30.0;
            clip.transform.pos_x = 0.1;
            clip.transform.pos_y = -0.2;
            clip.opacity = 0.8;
            clip.volume = 0.7;
        }

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let export_joined = build_export_command_args(&project, &settings).join(" ");
        assert!(!export_joined.contains("eval=frame"), "static export must not emit eval=frame: {export_joined}");
        assert!(!export_joined.contains("geq="), "static export must not emit geq=: {export_joined}");
        assert!(!export_joined.contains("hypot(iw,ih)"), "static export must not emit hypot(iw,ih): {export_joined}");
        assert!(export_joined.contains("scale=960:540:flags=lanczos"));
        assert!(export_joined.contains("colorchannelmixer=aa=0.800"));
        assert!(export_joined.contains("volume=0.700"));
        assert!(export_joined.contains("overlay=x=(W-w)/2+(0.1000*W):y=(H-h)/2+(-0.2000*H)"));

        let preview_joined = build_audio_preview_command_args(&project, 0)
            .expect("static audio preview")
            .join(" ");
        assert!(!preview_joined.contains("eval=frame"), "static audio preview must not emit eval=frame: {preview_joined}");
        assert!(preview_joined.contains("volume=0.700"));
    }

    #[test]
    fn test_filtergraph_geq_opacity_uses_uppercase_t() {
        let mut project = Project::new_default("GeqUppercaseTTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip.mp4".into(),
            path: PathBuf::from("clip.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(4.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, 0, 0.2, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, secs_to_us(2.0), 1.0, Easing::Linear);
        }

        let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
        let args = build_export_command_args(&project, &settings);
        let fc_idx = args
            .iter()
            .position(|a| a == "-filter_complex")
            .expect("-filter_complex arg");
        let fc = &args[fc_idx + 1];

        let geq_start = fc.find(",geq=").expect("expected geq filter");
        let geq_rest = &fc[geq_start..];
        let geq_end = geq_rest[1..]
            .find(",setpts=")
            .map(|i| i + 1)
            .unwrap_or(geq_rest.len());
        let geq_slice = &geq_rest[..geq_end];

        assert!(
            geq_slice.contains("lte(T,0.0000)") && geq_slice.contains("(T-0.0000)"),
            "geq must use uppercase T timestamp variable: {geq_slice}"
        );
        assert!(
            !geq_slice.contains("lte(t,") && !geq_slice.contains("(t-"),
            "geq must NOT use lowercase t timestamp variable: {geq_slice}"
        );
        // Also verify video clip resets PTS at start of v_chain
        assert!(
            fc.contains("[0:v]setpts=PTS-STARTPTS,"),
            "video clip should reset PTS at start of v_chain: {fc}"
        );
    }

    #[test]
    fn test_filtergraph_anim_scale_after_effects_and_pixelate() {
        for blur_kind in [BlurKind::Blur, BlurKind::Pixelate] {
            let mut project = Project::new_default("AnimScaleOrderTest");
            let a1 = MediaAsset {
                id: Uuid::new_v4(),
                name: "clip.mp4".into(),
                path: PathBuf::from("clip.mp4"),
                kind: MediaKind::Video,
                duration_us: secs_to_us(4.0),
                width: 1920,
                height: 1080,
                fps: 30.0,
                has_video: true,
                has_audio: false,
                modified_at_secs: None,
            };
            let a1_id = a1.id;
            project.assets.push(a1);

            let v1 = project.first_track_index(TrackKind::Video).unwrap();
            let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
            {
                let clip = project.find_clip_mut(c1).unwrap().1;
                clip.color_adjust.brightness = 0.2;
                clip.blur_kind = blur_kind;
                clip.blur_strength = 0.5;
                clip.transform.rotation_deg = 15.0;
                clip.fade_in_us = secs_to_us(0.5);
                clip.keyframes
                    .set_keyframe(KeyframeProperty::Scale, 0, 0.8, Easing::Linear);
                clip.keyframes
                    .set_keyframe(KeyframeProperty::Scale, secs_to_us(2.0), 1.2, Easing::Linear);
            }

            let settings = ExportSettings::from_project(&project, PathBuf::from("out.mp4"), false);
            let args = build_export_command_args(&project, &settings);
            let fc_idx = args
                .iter()
                .position(|a| a == "-filter_complex")
                .expect("-filter_complex arg");
            let fc = &args[fc_idx + 1];

            let eq_pos = fc.find("eq=").expect("expected eq=");
            let blur_pos = match blur_kind {
                BlurKind::Blur => fc.find("boxblur=").expect("expected boxblur="),
                BlurKind::Pixelate => fc.find("flags=neighbor").expect("expected flags=neighbor"),
                BlurKind::None => unreachable!(),
            };
            let rotate_pos = fc.find("rotate=").expect("expected rotate=");
            let fade_pos = fc.find("fade=t=in").expect("expected fade=t=in");
            let anim_scale_pos = fc
                .find(":eval=frame:flags=bilinear")
                .expect("expected animated scale eval=frame");
            let final_setpts_pos = fc
                .find(",setpts=PTS-STARTPTS+0.0000/TB[vc0]")
                .expect("expected final setpts");

            assert!(anim_scale_pos > eq_pos, "anim scale must come after eq=: {fc}");
            assert!(anim_scale_pos > blur_pos, "anim scale must come after blur/pixelate: {fc}");
            assert!(anim_scale_pos > rotate_pos, "anim scale must come after rotate=: {fc}");
            assert!(anim_scale_pos > fade_pos, "anim scale must come after fade=: {fc}");
            assert!(
                anim_scale_pos < final_setpts_pos,
                "anim scale must come right before final setpts: {fc}"
            );
        }
    }

    #[test]
    fn test_filtergraph_snapshot_bakes_animated_text_and_clears_keyframes() {
        let mut project = Project::new_default("SnapshotAnimTextTest");
        let a1 = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip.mp4".into(),
            path: PathBuf::from("clip.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(4.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            modified_at_secs: None,
        };
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, 0, 0.2, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, secs_to_us(2.0), 0.8, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, 0, 0.5, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, secs_to_us(2.0), 1.5, Easing::Linear);
        }

        let t1 = project.first_track_index(TrackKind::Text).unwrap();
        let mut slide_style = TextStyle::title_center("SlideTitle");
        slide_style.animation_in = TextAnimation::SlideUp;
        slide_style.anim_in_us = secs_to_us(0.5);
        add_text_clip_to_track(
            &mut project,
            t1,
            "Slide",
            slide_style,
            0,
            secs_to_us(4.0),
        )
        .unwrap();

        let mut fade_style = TextStyle::title_center("FadeTitle");
        fade_style.animation_in = TextAnimation::Fade;
        fade_style.anim_in_us = secs_to_us(0.5);
        add_text_clip_to_track(
            &mut project,
            t1,
            "Fade",
            fade_style,
            0,
            secs_to_us(4.0),
        )
        .unwrap();

        // Mid-clip after anim_in_us (t = 1.0s): text must be fully visible (alpha='1.000'),
        // animation_in baked out (no min(1,max(0,(t- zero-alpha trap)), and keyframes cleared.
        let snap_after =
            build_snapshot_command_args(&project, secs_to_us(1.0), Path::new("snap_after.png"))
                .join(" ");
        assert!(
            !snap_after.contains("min(1,max(0,(t-"),
            "snapshot must bake out text animation_in expression: {snap_after}"
        );
        assert!(
            snap_after.contains("alpha='1.000'"),
            "snapshot after anim_in_us must have full text alpha: {snap_after}"
        );
        assert!(
            !snap_after.contains("geq=") && !snap_after.contains("eval=frame"),
            "snapshot must clear keyframes so geq/eval=frame are not emitted: {snap_after}"
        );
        assert!(
            snap_after.contains("colorchannelmixer=aa=0.500"),
            "snapshot at t=1.0s must bake opacity keyframe midpoint (0.500): {snap_after}"
        );

        // Mid-animation at t = 0.25s (p = 0.5): alpha baked to 0.500, no animation expression
        let snap_mid_anim =
            build_snapshot_command_args(&project, secs_to_us(0.25), Path::new("snap_mid.png"))
                .join(" ");
        assert!(
            !snap_mid_anim.contains("min(1,max(0,(t-"),
            "mid-animation snapshot must bake out animation_in expression: {snap_mid_anim}"
        );
        assert!(
            snap_mid_anim.contains("alpha='0.500'"),
            "mid-animation snapshot at p=0.5 must bake text alpha to 0.500: {snap_mid_anim}"
        );
    }
}
