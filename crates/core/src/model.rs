use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// Microseconds (1 second = 1_000_000 us) for frame-accurate integer arithmetic.
pub type TimeUs = i64;

pub const US_PER_SEC: TimeUs = 1_000_000;
pub const MIN_CLIP_DURATION_US: TimeUs = 100_000; // 0.1s
pub const MIN_TRANSITION_DURATION_US: TimeUs = 100_000; // 0.1s
pub const MAX_TRANSITION_DURATION_US: TimeUs = 3_000_000; // 3.0s
pub const DEFAULT_TRANSITION_DURATION_US: TimeUs = 500_000; // 0.5s
pub const MIN_CLIP_SPEED: f32 = 0.25;
pub const MAX_CLIP_SPEED: f32 = 8.0;

pub fn secs_to_us(secs: f64) -> TimeUs {
    (secs * US_PER_SEC as f64).round() as TimeUs
}

pub fn us_to_secs(us: TimeUs) -> f64 {
    us as f64 / US_PER_SEC as f64
}

pub fn format_timecode(time_us: TimeUs, fps: f64) -> String {
    let clamped = time_us.max(0);
    let total_secs = clamped / US_PER_SEC;
    let rem_us = clamped % US_PER_SEC;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    let safe_fps = if fps.is_finite() && fps > 0.1 {
        fps
    } else {
        30.0
    };
    let frames = ((rem_us as f64 / US_PER_SEC as f64) * safe_fps).floor() as i64;
    format!("{hours:02}:{minutes:02}:{seconds:02}:{frames:02}")
}

/// Formats a UNIX epoch timestamp (seconds) as `YYYY-MM-DD` in UTC using
/// Howard Hinnant's civil-from-days algorithm.
pub fn format_unix_date_short(epoch_secs: u64) -> String {
    let days = (epoch_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaAsset {
    pub id: Uuid,
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
    pub duration_us: TimeUs,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_video: bool,
    pub has_audio: bool,
    #[serde(default)]
    pub modified_at_secs: Option<u64>,
}

fn default_scale() -> f32 {
    1.0
}

fn default_speed() -> f32 {
    1.0
}

fn default_outline_color() -> [u8; 4] {
    [0, 0, 0, 255]
}

fn default_shadow_offset() -> [f32; 2] {
    [3.0, 3.0]
}

fn default_shadow_color() -> [u8; 4] {
    [0, 0, 0, 180]
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipTransform {
    pub scale: f32,
    pub pos_x: f32,
    pub pos_y: f32,
    pub rotation_deg: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub crop_left: f32,
    pub crop_right: f32,
    pub crop_top: f32,
    pub crop_bottom: f32,
}

impl Default for ClipTransform {
    fn default() -> Self {
        Self {
            scale: default_scale(),
            pos_x: 0.0,
            pos_y: 0.0,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            crop_left: 0.0,
            crop_right: 0.0,
            crop_top: 0.0,
            crop_bottom: 0.0,
        }
    }
}

impl ClipTransform {
    pub fn clamped_crop(&self) -> (f32, f32, f32, f32) {
        let clamp_edge = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 0.45)
            } else {
                0.0
            }
        };
        (
            clamp_edge(self.crop_left),
            clamp_edge(self.crop_right),
            clamp_edge(self.crop_top),
            clamp_edge(self.crop_bottom),
        )
    }

    pub fn has_crop(&self) -> bool {
        let (l, r, t, b) = self.clamped_crop();
        l > 0.001 || r > 0.001 || t > 0.001 || b > 0.001
    }

    pub fn is_identity(&self) -> bool {
        (self.scale - 1.0).abs() < 1e-4
            && self.pos_x.abs() < 1e-4
            && self.pos_y.abs() < 1e-4
            && self.rotation_deg.abs() < 1e-3
            && !self.flip_h
            && !self.flip_v
            && self.crop_left.abs() < 1e-4
            && self.crop_right.abs() < 1e-4
            && self.crop_top.abs() < 1e-4
            && self.crop_bottom.abs() < 1e-4
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorAdjust {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}

impl Default for ColorAdjust {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

impl ColorAdjust {
    pub fn is_identity(&self) -> bool {
        self.brightness.abs() < 1e-3
            && (self.contrast - 1.0).abs() < 1e-3
            && (self.saturation - 1.0).abs() < 1e-3
    }

    pub fn clamped(&self) -> Self {
        Self {
            brightness: if self.brightness.is_finite() {
                self.brightness.clamp(-0.5, 0.5)
            } else {
                0.0
            },
            contrast: if self.contrast.is_finite() {
                self.contrast.clamp(0.5, 2.0)
            } else {
                1.0
            },
            saturation: if self.saturation.is_finite() {
                self.saturation.clamp(0.0, 2.0)
            } else {
                1.0
            },
        }
    }

    pub fn cache_key(&self) -> (i16, i16, i16) {
        let c = self.clamped();
        (
            (c.brightness * 1000.0).round() as i16,
            (c.contrast * 1000.0).round() as i16,
            (c.saturation * 1000.0).round() as i16,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineMarker {
    pub id: Uuid,
    pub time_us: TimeUs,
    pub label: String,
    pub color: [u8; 4],
}

impl TimelineMarker {
    pub const DEFAULT_COLOR: [u8; 4] = [250, 204, 21, 255];

    pub fn new(time_us: TimeUs, label: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            time_us: time_us.max(0),
            label: label.into(),
            color: Self::DEFAULT_COLOR,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    pub text: String,
    pub font_size: f32,
    pub color: [u8; 4],
    pub bg_enabled: bool,
    pub bg_color: [u8; 4],
    /// Normalized horizontal center (0.0 = left, 0.5 = center, 1.0 = right).
    pub pos_x: f32,
    /// Normalized vertical center (0.0 = top, 0.5 = center, 1.0 = bottom).
    pub pos_y: f32,
    #[serde(default)]
    pub font_path: Option<String>,
    #[serde(default)]
    pub outline_width: f32,
    #[serde(default = "default_outline_color")]
    pub outline_color: [u8; 4],
    #[serde(default)]
    pub shadow_enabled: bool,
    #[serde(default = "default_shadow_offset")]
    pub shadow_offset: [f32; 2],
    #[serde(default = "default_shadow_color")]
    pub shadow_color: [u8; 4],
}

impl TextStyle {
    pub fn title_center(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font_size: 64.0,
            color: [255, 255, 255, 255],
            bg_enabled: false,
            bg_color: [0, 0, 0, 160],
            pos_x: 0.5,
            pos_y: 0.5,
            font_path: None,
            outline_width: 0.0,
            outline_color: default_outline_color(),
            shadow_enabled: false,
            shadow_offset: default_shadow_offset(),
            shadow_color: default_shadow_color(),
        }
    }

    pub fn lower_third(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font_size: 42.0,
            color: [255, 255, 255, 255],
            bg_enabled: true,
            bg_color: [16, 20, 26, 200],
            pos_x: 0.5,
            pos_y: 0.85,
            font_path: None,
            outline_width: 0.0,
            outline_color: default_outline_color(),
            shadow_enabled: false,
            shadow_offset: default_shadow_offset(),
            shadow_color: default_shadow_color(),
        }
    }

    pub fn top_badge(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font_size: 36.0,
            color: [184, 132, 255, 255],
            bg_enabled: true,
            bg_color: [12, 14, 18, 190],
            pos_x: 0.18,
            pos_y: 0.12,
            font_path: None,
            outline_width: 0.0,
            outline_color: default_outline_color(),
            shadow_enabled: false,
            shadow_offset: default_shadow_offset(),
            shadow_color: default_shadow_color(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    Crossfade,
    DipToBlack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipTransition {
    pub kind: TransitionKind,
    pub duration_us: TimeUs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClipContent {
    Media { asset_id: Uuid },
    Text(TextStyle),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Uuid,
    pub label: String,
    pub content: ClipContent,
    pub timeline_start_us: TimeUs,
    pub source_in_us: TimeUs,
    pub duration_us: TimeUs,
    pub volume: f32,
    pub opacity: f32,
    pub fade_in_us: TimeUs,
    pub fade_out_us: TimeUs,
    #[serde(default)]
    pub transition_in: Option<ClipTransition>,
    #[serde(default)]
    pub audio_detached: bool,
    #[serde(default)]
    pub transform: ClipTransform,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default)]
    pub audio_denoise: bool,
    #[serde(default)]
    pub audio_normalize: bool,
    #[serde(default)]
    pub color_adjust: ColorAdjust,
}

impl Clip {
    pub fn new_media(asset: &MediaAsset, timeline_start_us: TimeUs) -> Self {
        Self {
            id: Uuid::new_v4(),
            label: asset.name.clone(),
            content: ClipContent::Media { asset_id: asset.id },
            timeline_start_us: timeline_start_us.max(0),
            source_in_us: 0,
            duration_us: asset.duration_us.max(MIN_CLIP_DURATION_US),
            volume: 1.0,
            opacity: 1.0,
            fade_in_us: 0,
            fade_out_us: 0,
            transition_in: None,
            audio_detached: false,
            transform: ClipTransform::default(),
            speed: 1.0,
            audio_denoise: false,
            audio_normalize: false,
            color_adjust: ColorAdjust::default(),
        }
    }

    pub fn new_text(
        label: impl Into<String>,
        style: TextStyle,
        timeline_start_us: TimeUs,
        duration_us: TimeUs,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            label: label.into(),
            content: ClipContent::Text(style),
            timeline_start_us: timeline_start_us.max(0),
            source_in_us: 0,
            duration_us: duration_us.max(MIN_CLIP_DURATION_US),
            volume: 1.0,
            opacity: 1.0,
            fade_in_us: 0,
            fade_out_us: 0,
            transition_in: None,
            audio_detached: false,
            transform: ClipTransform::default(),
            speed: 1.0,
            audio_denoise: false,
            audio_normalize: false,
            color_adjust: ColorAdjust::default(),
        }
    }

    pub fn effective_speed(&self) -> f32 {
        if self.speed.is_finite() {
            self.speed.clamp(MIN_CLIP_SPEED, MAX_CLIP_SPEED)
        } else {
            1.0
        }
    }

    pub fn timeline_end_us(&self) -> TimeUs {
        self.timeline_start_us + self.duration_us
    }

    pub fn contains_time(&self, time_us: TimeUs) -> bool {
        time_us >= self.timeline_start_us && time_us < self.timeline_end_us()
    }

    pub fn source_time_at(&self, timeline_time_us: TimeUs) -> TimeUs {
        let local = (timeline_time_us - self.timeline_start_us).clamp(0, self.duration_us.max(0));
        self.source_in_us + (local as f64 * self.effective_speed() as f64).round() as TimeUs
    }

    /// VEGAS Pro default video/text fade curve: Smooth Cubic (S-curve, `3t^2 - 2t^3`).
    pub fn vegas_video_fade_curve(t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// VEGAS Pro default audio fade curve: Fast Logarithmic / equal-power quarter-sine (`sin(pi/2 * t)`).
    pub fn vegas_audio_fade_curve(t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        let t = t.clamp(0.0, 1.0);
        (t * std::f32::consts::FRAC_PI_2).sin()
    }

    /// Effective video/audio fade-in duration combining `fade_in_us` and `transition_in`.
    /// Crossfade fades clip B in over `duration_us`; DipToBlack fades clip B in over `duration_us / 2`.
    pub fn effective_fade_in_us(&self) -> TimeUs {
        let trans_fi = match self.transition_in {
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us,
            }) => duration_us.max(0),
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us,
            }) => (duration_us / 2).max(0),
            None => 0,
        };
        self.fade_in_us
            .max(trans_fi)
            .clamp(0, self.duration_us.max(0))
    }

    /// Computes effective opacity (0.0..=1.0) at a given timeline timestamp,
    /// applying VEGAS-style Smooth Cubic Fade-in and Fade-out animations.
    pub fn effective_opacity_at(&self, timeline_time_us: TimeUs) -> f32 {
        if !self.contains_time(timeline_time_us) {
            return 0.0;
        }
        let dur = self.duration_us.max(0);
        let local = timeline_time_us - self.timeline_start_us;
        let remaining = dur - local;

        let mut factor = 1.0_f32;

        let fi = self.effective_fade_in_us();
        if fi > 0 && local < fi {
            factor = factor.min(Self::vegas_video_fade_curve(local as f32 / fi as f32));
        }

        let fo = self.fade_out_us.clamp(0, dur);
        if fo > 0 && remaining < fo {
            factor = factor.min(Self::vegas_video_fade_curve(remaining as f32 / fo as f32));
        }

        let base_opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        (base_opacity * factor).clamp(0.0, 1.0)
    }

    pub fn is_text(&self) -> bool {
        matches!(self.content, ClipContent::Text(_))
    }

    pub fn asset_id(&self) -> Option<Uuid> {
        match self.content {
            ClipContent::Media { asset_id } => Some(asset_id),
            ClipContent::Text(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Text,
    Video,
    Audio,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Uuid,
    pub name: String,
    pub kind: TrackKind,
    pub muted: bool,
    pub hidden: bool,
    pub locked: bool,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub custom_height: Option<f32>,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn new(name: impl Into<String>, kind: TrackKind) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            kind,
            muted: false,
            hidden: false,
            locked: false,
            collapsed: false,
            custom_height: None,
            clips: Vec::new(),
        }
    }

    pub fn accepts_clip(&self, clip: &Clip, assets: &[MediaAsset]) -> bool {
        match (&self.kind, &clip.content) {
            (TrackKind::Text, ClipContent::Text(_)) => true,
            (TrackKind::Video, ClipContent::Media { asset_id }) => assets
                .iter()
                .find(|a| a.id == *asset_id)
                .map(|a| a.has_video || a.kind == MediaKind::Image)
                .unwrap_or(true),
            (TrackKind::Audio, ClipContent::Media { asset_id }) => assets
                .iter()
                .find(|a| a.id == *asset_id)
                .map(|a| a.has_audio || a.kind == MediaKind::Audio)
                .unwrap_or(true),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub schema_version: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub assets: Vec<MediaAsset>,
    /// Tracks ordered top-to-bottom as displayed in the timeline:
    /// e.g. [Text 1, Video 1, Audio 1]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub range_in_us: Option<TimeUs>,
    #[serde(default)]
    pub range_out_us: Option<TimeUs>,
    #[serde(default)]
    pub custom_canvas: bool,
    #[serde(default)]
    pub markers: Vec<TimelineMarker>,
}

impl Project {
    pub const CURRENT_SCHEMA: u32 = 1;

    pub fn new_default(name: impl Into<String>) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA,
            name: name.into(),
            width: 1920,
            height: 1080,
            fps: 30.0,
            assets: Vec::new(),
            tracks: vec![
                Track::new("Text 1", TrackKind::Text),
                Track::new("Video 1", TrackKind::Video),
                Track::new("Audio 1", TrackKind::Audio),
            ],
            range_in_us: None,
            range_out_us: None,
            custom_canvas: false,
            markers: Vec::new(),
        }
    }

    pub fn resolved_export_range(&self) -> Option<(TimeUs, TimeUs)> {
        if self.range_in_us.is_none() && self.range_out_us.is_none() {
            return None;
        }
        let start = self.range_in_us.unwrap_or(0).max(0);
        let end = self
            .range_out_us
            .unwrap_or_else(|| self.total_duration_us())
            .max(0);
        if end > start {
            Some((start, end))
        } else {
            None
        }
    }

    pub fn find_asset(&self, asset_id: Uuid) -> Option<&MediaAsset> {
        self.assets.iter().find(|a| a.id == asset_id)
    }

    pub fn find_clip(&self, clip_id: Uuid) -> Option<(usize, &Clip)> {
        for (ti, track) in self.tracks.iter().enumerate() {
            if let Some(clip) = track.clips.iter().find(|c| c.id == clip_id) {
                return Some((ti, clip));
            }
        }
        None
    }

    pub fn find_clip_mut(&mut self, clip_id: Uuid) -> Option<(usize, &mut Clip)> {
        for (ti, track) in self.tracks.iter_mut().enumerate() {
            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                return Some((ti, clip));
            }
        }
        None
    }

    pub fn total_duration_us(&self) -> TimeUs {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.timeline_end_us())
            .max()
            .unwrap_or(0)
    }

    pub fn first_track_index(&self, kind: TrackKind) -> Option<usize> {
        // For Video tracks, prefer the bottom-most video track (V1) as primary
        match kind {
            TrackKind::Video => self.tracks.iter().rposition(|t| t.kind == TrackKind::Video),
            _ => self.tracks.iter().position(|t| t.kind == kind),
        }
    }

    /// Returns the base even `(width, height, fps)` of the primary edited video clip
    /// on the timeline (earliest clip on a Video track, preferring Video over Image),
    /// falling back to the first Video asset in the library if the timeline has none.
    pub fn primary_video_specs(&self) -> Option<(u32, u32, f64)> {
        let mut video_timeline_clips: Vec<(TimeUs, &MediaAsset)> = Vec::new();
        let mut image_timeline_clips: Vec<(TimeUs, &MediaAsset)> = Vec::new();

        for track in &self.tracks {
            if track.kind != TrackKind::Video {
                continue;
            }
            for clip in &track.clips {
                let Some(asset_id) = clip.asset_id() else {
                    continue;
                };
                let Some(asset) = self.find_asset(asset_id) else {
                    continue;
                };
                if asset.width == 0 || asset.height == 0 {
                    continue;
                }
                match asset.kind {
                    MediaKind::Video => video_timeline_clips.push((clip.timeline_start_us, asset)),
                    MediaKind::Image => image_timeline_clips.push((clip.timeline_start_us, asset)),
                    MediaKind::Audio => {}
                }
            }
        }

        let chosen = if !video_timeline_clips.is_empty() {
            video_timeline_clips
                .into_iter()
                .min_by_key(|(start, _)| *start)
                .map(|(_, asset)| asset)
        } else if !image_timeline_clips.is_empty() {
            image_timeline_clips
                .into_iter()
                .min_by_key(|(start, _)| *start)
                .map(|(_, asset)| asset)
        } else {
            self.assets
                .iter()
                .find(|a| a.kind == MediaKind::Video && a.width > 0 && a.height > 0)
        }?;

        let w = (chosen.width / 2 * 2).max(2);
        let h = (chosen.height / 2 * 2).max(2);
        let fps = if chosen.kind == MediaKind::Video && chosen.fps > 1.0 && chosen.fps <= 240.0 {
            chosen.fps
        } else {
            30.0
        };
        Some((w, h, fps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clip_transform_and_text_style_serde_backward_compat() {
        let clip_id = Uuid::new_v4();
        let legacy_json = format!(
            r#"{{
                "id": "{clip_id}",
                "label": "Legacy Title",
                "content": {{
                    "Text": {{
                        "text": "Hola",
                        "font_size": 48.0,
                        "color": [255, 255, 255, 255],
                        "bg_enabled": false,
                        "bg_color": [0, 0, 0, 160],
                        "pos_x": 0.5,
                        "pos_y": 0.5
                    }}
                }},
                "timeline_start_us": 0,
                "source_in_us": 0,
                "duration_us": 2000000,
                "volume": 1.0,
                "opacity": 1.0,
                "fade_in_us": 0,
                "fade_out_us": 0
            }}"#
        );

        let decoded: Clip = serde_json::from_str(&legacy_json).expect("legacy clip must decode");
        assert!(decoded.transform.is_identity());
        assert_eq!(decoded.transform.scale, 1.0);
        assert_eq!(decoded.transform.pos_x, 0.0);
        assert_eq!(decoded.transform.pos_y, 0.0);
        assert_eq!(decoded.transform.rotation_deg, 0.0);
        assert!(!decoded.transform.flip_h);
        assert!(!decoded.transform.flip_v);

        let ClipContent::Text(st) = &decoded.content else {
            panic!("expected Text clip");
        };
        assert_eq!(st.font_path, None);
        assert_eq!(st.outline_width, 0.0);
        assert_eq!(st.outline_color, [0, 0, 0, 255]);
        assert!(!st.shadow_enabled);
        assert_eq!(st.shadow_offset, [3.0, 3.0]);
        assert_eq!(st.shadow_color, [0, 0, 0, 180]);

        // Round-trip non-default transform & text styling
        let mut custom = decoded.clone();
        custom.transform = ClipTransform {
            scale: 1.75,
            pos_x: -0.25,
            pos_y: 0.3,
            rotation_deg: -15.5,
            flip_h: true,
            flip_v: false,
            ..ClipTransform::default()
        };
        if let ClipContent::Text(ref mut s) = custom.content {
            s.font_path = Some("C:\\Windows\\Fonts\\impact.ttf".into());
            s.outline_width = 3.5;
            s.outline_color = [10, 20, 30, 255];
            s.shadow_enabled = true;
            s.shadow_offset = [4.0, -2.0];
            s.shadow_color = [5, 5, 5, 200];
        }

        let json = serde_json::to_string(&custom).expect("serialize custom clip");
        let rt: Clip = serde_json::from_str(&json).expect("deserialize custom clip");
        assert_eq!(rt, custom);
        assert!(!rt.transform.is_identity());
    }

    #[test]
    fn test_color_adjust_and_audio_fx_serde_backward_compat() {
        let clip_id = Uuid::new_v4();
        let asset_id = Uuid::new_v4();
        let legacy_json = format!(
            r#"{{
                "id": "{clip_id}",
                "label": "Legacy Video",
                "content": {{ "Media": {{ "asset_id": "{asset_id}" }} }},
                "timeline_start_us": 0,
                "source_in_us": 0,
                "duration_us": 2000000,
                "volume": 1.0,
                "opacity": 1.0,
                "fade_in_us": 0,
                "fade_out_us": 0
            }}"#
        );

        let decoded: Clip = serde_json::from_str(&legacy_json).expect("legacy clip must decode");
        assert!(!decoded.audio_denoise);
        assert!(!decoded.audio_normalize);
        assert!(decoded.color_adjust.is_identity());
        assert_eq!(decoded.color_adjust, ColorAdjust::default());

        let mut custom = decoded.clone();
        custom.audio_denoise = true;
        custom.audio_normalize = true;
        custom.color_adjust = ColorAdjust {
            brightness: 0.15,
            contrast: 1.25,
            saturation: 0.8,
        };
        assert!(!custom.color_adjust.is_identity());

        let json = serde_json::to_string(&custom).expect("serialize custom clip");
        let rt: Clip = serde_json::from_str(&json).expect("deserialize custom clip");
        assert_eq!(rt, custom);
        assert!(rt.audio_denoise);
        assert!(rt.audio_normalize);
        assert!(!rt.color_adjust.is_identity());
    }

    #[test]
    fn test_project_custom_canvas_and_markers_serde_backward_compat() {
        let legacy_json = r#"{
            "schema_version": 1,
            "name": "Legacy",
            "width": 1920,
            "height": 1080,
            "fps": 30.0,
            "assets": [],
            "tracks": []
        }"#;

        let decoded: Project =
            serde_json::from_str(legacy_json).expect("legacy project must decode");
        assert!(!decoded.custom_canvas);
        assert!(decoded.markers.is_empty());

        let mut custom = decoded.clone();
        custom.custom_canvas = true;
        custom.width = 1080;
        custom.height = 1920;
        custom
            .markers
            .push(TimelineMarker::new(secs_to_us(3.5), "M1"));

        let json = serde_json::to_string(&custom).expect("serialize custom project");
        let rt: Project = serde_json::from_str(&json).expect("deserialize custom project");
        assert_eq!(rt, custom);
        assert!(rt.custom_canvas);
        assert_eq!(rt.markers.len(), 1);
        assert_eq!(rt.markers[0].label, "M1");
        assert_eq!(rt.markers[0].time_us, secs_to_us(3.5));
    }

    #[test]
    fn test_clip_transition_serde_backward_compat() {
        let clip_id = Uuid::new_v4();
        let asset_id = Uuid::new_v4();
        let legacy_json = format!(
            r#"{{
                "id": "{clip_id}",
                "label": "Legacy Video",
                "content": {{ "Media": {{ "asset_id": "{asset_id}" }} }},
                "timeline_start_us": 0,
                "source_in_us": 0,
                "duration_us": 4000000,
                "volume": 1.0,
                "opacity": 1.0,
                "fade_in_us": 0,
                "fade_out_us": 0
            }}"#
        );

        let decoded: Clip = serde_json::from_str(&legacy_json).expect("legacy clip must decode");
        assert_eq!(decoded.transition_in, None);

        // Round-trip Crossfade and check Smooth Cubic midpoint opacity (0.5)
        let mut crossfade_clip = decoded.clone();
        crossfade_clip.transition_in = Some(ClipTransition {
            kind: TransitionKind::Crossfade,
            duration_us: secs_to_us(1.0),
        });
        let json_cf = serde_json::to_string(&crossfade_clip).expect("serialize crossfade clip");
        let rt_cf: Clip = serde_json::from_str(&json_cf).expect("deserialize crossfade clip");
        assert_eq!(rt_cf, crossfade_clip);
        assert_eq!(rt_cf.effective_fade_in_us(), secs_to_us(1.0));
        assert!((rt_cf.effective_opacity_at(secs_to_us(0.5)) - 0.5).abs() < 0.001);

        // Round-trip DipToBlack and check Smooth Cubic midpoint opacity of fade-in half (0.5)
        let mut dip_clip = decoded.clone();
        dip_clip.transition_in = Some(ClipTransition {
            kind: TransitionKind::DipToBlack,
            duration_us: secs_to_us(1.0),
        });
        let json_dip = serde_json::to_string(&dip_clip).expect("serialize dip clip");
        let rt_dip: Clip = serde_json::from_str(&json_dip).expect("deserialize dip clip");
        assert_eq!(rt_dip, dip_clip);
        assert_eq!(rt_dip.effective_fade_in_us(), secs_to_us(0.5));
        assert!((rt_dip.effective_opacity_at(secs_to_us(0.25)) - 0.5).abs() < 0.001);
    }

    #[test]
    fn test_clip_transform_crop_serde_backward_compat() {
        let clip_id = Uuid::new_v4();
        let asset_id = Uuid::new_v4();
        let legacy_json = format!(
            r#"{{
                "id": "{clip_id}",
                "label": "Legacy Video",
                "content": {{ "Media": {{ "asset_id": "{asset_id}" }} }},
                "timeline_start_us": 0,
                "source_in_us": 0,
                "duration_us": 2000000,
                "transform": {{
                    "scale": 1.0,
                    "pos_x": 0.0,
                    "pos_y": 0.0,
                    "rotation_deg": 0.0,
                    "flip_h": false,
                    "flip_v": false
                }},
                "volume": 1.0,
                "opacity": 1.0,
                "fade_in_us": 0,
                "fade_out_us": 0
            }}"#
        );

        let decoded: Clip = serde_json::from_str(&legacy_json).expect("legacy clip must decode");
        assert_eq!(decoded.transform.crop_left, 0.0);
        assert_eq!(decoded.transform.crop_right, 0.0);
        assert_eq!(decoded.transform.crop_top, 0.0);
        assert_eq!(decoded.transform.crop_bottom, 0.0);
        assert!(decoded.transform.is_identity());
        assert!(!decoded.transform.has_crop());

        // Round-trip custom crop values
        let mut custom = decoded.clone();
        custom.transform = ClipTransform {
            crop_left: 0.1,
            crop_right: 0.15,
            crop_top: 0.05,
            crop_bottom: 0.2,
            ..ClipTransform::default()
        };
        assert!(!custom.transform.is_identity());
        assert!(custom.transform.has_crop());

        let json = serde_json::to_string(&custom).expect("serialize cropped clip");
        let rt: Clip = serde_json::from_str(&json).expect("deserialize cropped clip");
        assert_eq!(rt.transform.crop_left, 0.1);
        assert_eq!(rt.transform.crop_right, 0.15);
        assert_eq!(rt.transform.crop_top, 0.05);
        assert_eq!(rt.transform.crop_bottom, 0.2);
        assert!(!rt.transform.is_identity());
        assert!(rt.transform.has_crop());

        // Verify clamped_crop() clamps values > 0.45 to 0.45 and < 0.0 to 0.0
        let out_of_range = ClipTransform {
            crop_left: -0.1,
            crop_right: 0.8,
            crop_top: 0.2,
            crop_bottom: 0.5,
            ..ClipTransform::default()
        };
        assert_eq!(out_of_range.clamped_crop(), (0.0, 0.45, 0.2, 0.45));
    }
}
