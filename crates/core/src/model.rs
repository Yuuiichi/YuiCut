use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// Microseconds (1 second = 1_000_000 us) for frame-accurate integer arithmetic.
pub type TimeUs = i64;

pub const US_PER_SEC: TimeUs = 1_000_000;
pub const MIN_CLIP_DURATION_US: TimeUs = 100_000; // 0.1s
pub const KEYFRAME_TIME_TOL_US: TimeUs = 10_000;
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

fn default_text_anim_in_us() -> TimeUs {
    350_000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BlurKind {
    #[default]
    None,
    Blur,
    Pixelate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextAnimation {
    #[default]
    None,
    Fade,
    SlideUp,
    SlideDown,
    Pop,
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
    #[serde(default)]
    pub animation_in: TextAnimation,
    #[serde(default = "default_text_anim_in_us")]
    pub anim_in_us: TimeUs,
}

impl TextStyle {
    pub fn effective_anim_in_us(&self) -> TimeUs {
        self.anim_in_us.clamp(50_000, 2_000_000)
    }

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
            animation_in: TextAnimation::None,
            anim_in_us: default_text_anim_in_us(),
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
            animation_in: TextAnimation::None,
            anim_in_us: default_text_anim_in_us(),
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
            animation_in: TextAnimation::None,
            anim_in_us: default_text_anim_in_us(),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Easing {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl Easing {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Self::EaseInOut => t * t * (3.0 - 2.0 * t),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyframeProperty {
    PosX,
    PosY,
    Scale,
    Rotation,
    Opacity,
    Volume,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub time_us: TimeUs,
    pub value: f32,
    #[serde(default)]
    pub easing: Easing,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClipKeyframes {
    #[serde(default)]
    pub pos_x: Vec<Keyframe>,
    #[serde(default)]
    pub pos_y: Vec<Keyframe>,
    #[serde(default)]
    pub scale: Vec<Keyframe>,
    #[serde(default)]
    pub rotation: Vec<Keyframe>,
    #[serde(default)]
    pub opacity: Vec<Keyframe>,
    #[serde(default)]
    pub volume: Vec<Keyframe>,
}

impl ClipKeyframes {
    pub const ALL_PROPS: [KeyframeProperty; 6] = [
        KeyframeProperty::PosX,
        KeyframeProperty::PosY,
        KeyframeProperty::Scale,
        KeyframeProperty::Rotation,
        KeyframeProperty::Opacity,
        KeyframeProperty::Volume,
    ];

    pub fn track(&self, prop: KeyframeProperty) -> &[Keyframe] {
        match prop {
            KeyframeProperty::PosX => &self.pos_x,
            KeyframeProperty::PosY => &self.pos_y,
            KeyframeProperty::Scale => &self.scale,
            KeyframeProperty::Rotation => &self.rotation,
            KeyframeProperty::Opacity => &self.opacity,
            KeyframeProperty::Volume => &self.volume,
        }
    }

    pub fn track_mut(&mut self, prop: KeyframeProperty) -> &mut Vec<Keyframe> {
        match prop {
            KeyframeProperty::PosX => &mut self.pos_x,
            KeyframeProperty::PosY => &mut self.pos_y,
            KeyframeProperty::Scale => &mut self.scale,
            KeyframeProperty::Rotation => &mut self.rotation,
            KeyframeProperty::Opacity => &mut self.opacity,
            KeyframeProperty::Volume => &mut self.volume,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pos_x.is_empty()
            && self.pos_y.is_empty()
            && self.scale.is_empty()
            && self.rotation.is_empty()
            && self.opacity.is_empty()
            && self.volume.is_empty()
    }

    pub fn has_keyframe_near(
        &self,
        prop: KeyframeProperty,
        time_us: TimeUs,
        tol_us: TimeUs,
    ) -> Option<usize> {
        let tol = tol_us.max(0);
        let mut best: Option<(TimeUs, usize)> = None;
        for (i, kf) in self.track(prop).iter().enumerate() {
            let dist = (kf.time_us - time_us).abs();
            if dist <= tol && best.is_none_or(|(best_dist, _)| dist < best_dist) {
                best = Some((dist, i));
            }
        }
        best.map(|(_, i)| i)
    }

    pub fn set_keyframe(
        &mut self,
        prop: KeyframeProperty,
        time_us: TimeUs,
        value: f32,
        easing: Easing,
    ) {
        let time_us = time_us.max(0);
        if let Some(idx) = self.has_keyframe_near(prop, time_us, KEYFRAME_TIME_TOL_US) {
            let kf = &mut self.track_mut(prop)[idx];
            kf.value = value;
            kf.easing = easing;
        } else {
            let track = self.track_mut(prop);
            track.push(Keyframe {
                time_us,
                value,
                easing,
            });
            track.sort_by_key(|kf| kf.time_us);
        }
    }

    pub fn remove_keyframe_near(
        &mut self,
        prop: KeyframeProperty,
        time_us: TimeUs,
        tol_us: TimeUs,
    ) -> bool {
        if let Some(idx) = self.has_keyframe_near(prop, time_us, tol_us) {
            self.track_mut(prop).remove(idx);
            true
        } else {
            false
        }
    }

    pub fn evaluate(&self, prop: KeyframeProperty, local_us: TimeUs, fallback: f32) -> f32 {
        let kfs = self.track(prop);
        if kfs.is_empty() {
            return fallback;
        }
        if kfs.len() == 1 || local_us <= kfs[0].time_us {
            return kfs[0].value;
        }
        let last = &kfs[kfs.len() - 1];
        if local_us >= last.time_us {
            return last.value;
        }
        let idx = kfs.partition_point(|kf| kf.time_us <= local_us);
        let a = &kfs[idx - 1];
        let b = &kfs[idx];
        let dt = (b.time_us - a.time_us).max(1) as f32;
        let t = ((local_us - a.time_us) as f32 / dt).clamp(0.0, 1.0);
        a.value + (b.value - a.value) * a.easing.apply(t)
    }

    pub fn all_keyframe_times(&self) -> Vec<TimeUs> {
        let mut raw: Vec<TimeUs> = Vec::new();
        for prop in Self::ALL_PROPS {
            for kf in self.track(prop) {
                raw.push(kf.time_us);
            }
        }
        raw.sort_unstable();
        let mut clustered: Vec<TimeUs> = Vec::with_capacity(raw.len());
        for t in raw {
            if let Some(&last) = clustered.last() {
                if (t - last).abs() <= KEYFRAME_TIME_TOL_US {
                    continue;
                }
            }
            clustered.push(t);
        }
        clustered
    }

    pub fn prev_keyframe_time(&self, prop: KeyframeProperty, local_us: TimeUs) -> Option<TimeUs> {
        let limit = local_us.saturating_sub(KEYFRAME_TIME_TOL_US);
        self.track(prop)
            .iter()
            .rev()
            .find(|kf| kf.time_us < limit)
            .map(|kf| kf.time_us)
    }

    pub fn next_keyframe_time(&self, prop: KeyframeProperty, local_us: TimeUs) -> Option<TimeUs> {
        let limit = local_us.saturating_add(KEYFRAME_TIME_TOL_US);
        self.track(prop)
            .iter()
            .find(|kf| kf.time_us > limit)
            .map(|kf| kf.time_us)
    }

    pub fn move_keyframes_from_snapshot(
        orig: &ClipKeyframes,
        orig_time_us: TimeUs,
        new_time_us: TimeUs,
        max_dur_us: TimeUs,
        tol_us: TimeUs,
    ) -> ClipKeyframes {
        let tol = tol_us.max(0);
        let clamped = new_time_us.clamp(0, max_dur_us.max(0));
        let mut out = ClipKeyframes::default();
        for prop in Self::ALL_PROPS {
            let orig_track = orig.track(prop);
            let moving_idx = orig.has_keyframe_near(prop, orig_time_us, tol);
            let mut stationary: Vec<Keyframe> = orig_track
                .iter()
                .enumerate()
                .filter_map(|(i, kf)| (Some(i) != moving_idx).then_some(*kf))
                .collect();
            if let Some(idx) = moving_idx {
                let mut moved_kf = orig_track[idx];
                stationary.retain(|kf| (kf.time_us - clamped).abs() > tol);
                moved_kf.time_us = clamped;
                stationary.push(moved_kf);
                stationary.sort_by_key(|kf| kf.time_us);
            }
            *out.track_mut(prop) = stationary;
        }
        out
    }

    pub fn move_keyframes_at(
        &mut self,
        orig_time_us: TimeUs,
        new_time_us: TimeUs,
        max_dur_us: TimeUs,
        tol_us: TimeUs,
    ) -> bool {
        let tol = tol_us.max(0);
        let clamped = new_time_us.clamp(0, max_dur_us.max(0));
        let mut any_moved = false;
        for prop in Self::ALL_PROPS {
            let track = self.track_mut(prop);
            let mut track_moved = false;
            for kf in track.iter_mut() {
                if (kf.time_us - orig_time_us).abs() <= tol {
                    kf.time_us = clamped;
                    track_moved = true;
                }
            }
            if track_moved {
                track.sort_by_key(|kf| kf.time_us);
                any_moved = true;
            }
        }
        any_moved
    }

    pub fn remove_all_keyframes_near(&mut self, time_us: TimeUs, tol_us: TimeUs) -> bool {
        let mut removed = false;
        for prop in Self::ALL_PROPS {
            if self.remove_keyframe_near(prop, time_us, tol_us) {
                removed = true;
            }
        }
        removed
    }

    pub fn set_easing_all_near(
        &mut self,
        time_us: TimeUs,
        tol_us: TimeUs,
        easing: Easing,
    ) -> bool {
        let mut updated = false;
        for prop in Self::ALL_PROPS {
            if let Some(idx) = self.has_keyframe_near(prop, time_us, tol_us) {
                self.track_mut(prop)[idx].easing = easing;
                updated = true;
            }
        }
        updated
    }

    pub fn easing_any_near(&self, time_us: TimeUs, tol_us: TimeUs) -> Option<Easing> {
        for prop in Self::ALL_PROPS {
            if let Some(idx) = self.has_keyframe_near(prop, time_us, tol_us) {
                return Some(self.track(prop)[idx].easing);
            }
        }
        None
    }

    pub fn shift_on_left_trim(&mut self, delta_us: TimeUs, new_duration_us: TimeUs) {
        let max_t = new_duration_us.max(0);
        let right_cut = delta_us.saturating_add(max_t);
        for prop in Self::ALL_PROPS {
            if self.track(prop).is_empty() {
                continue;
            }
            let (start_kf, end_kf) = {
                let kfs = self.track(prop);
                let has_before = kfs.iter().any(|k| k.time_us < delta_us);
                let has_at_start = kfs.iter().any(|k| (k.time_us - delta_us).abs() <= 1);
                let has_after_end = kfs.iter().any(|k| k.time_us > right_cut);
                let has_at_end = kfs.iter().any(|k| (k.time_us - right_cut).abs() <= 1);

                let start_kf = if has_before && !has_at_start {
                    let start_val = self.evaluate(prop, delta_us, 0.0);
                    let has_after_start = kfs.iter().any(|k| k.time_us > delta_us);
                    let start_easing = if has_after_start {
                        kfs.iter()
                            .rev()
                            .find(|k| k.time_us < delta_us)
                            .map(|k| k.easing)
                            .unwrap_or(Easing::Linear)
                    } else {
                        Easing::Linear
                    };
                    Some(Keyframe {
                        time_us: 0,
                        value: start_val,
                        easing: start_easing,
                    })
                } else {
                    None
                };

                let end_kf = if has_after_end && !has_at_end && (max_t > 0 || start_kf.is_none()) {
                    let end_val = self.evaluate(prop, right_cut, 0.0);
                    Some(Keyframe {
                        time_us: max_t,
                        value: end_val,
                        easing: Easing::Linear,
                    })
                } else {
                    None
                };

                (start_kf, end_kf)
            };

            let track = self.track_mut(prop);
            for kf in track.iter_mut() {
                kf.time_us -= delta_us;
                if kf.time_us == -1 {
                    kf.time_us = 0;
                } else if kf.time_us == max_t + 1 {
                    kf.time_us = max_t;
                }
            }
            track.retain(|kf| kf.time_us >= 0 && kf.time_us <= max_t);
            if let Some(skf) = start_kf {
                track.push(skf);
            }
            if let Some(ekf) = end_kf {
                track.push(ekf);
            }
            track.sort_by_key(|kf| kf.time_us);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipAttributes {
    pub transform: ClipTransform,
    pub color_adjust: ColorAdjust,
    pub opacity: f32,
    pub volume: f32,
    pub audio_denoise: bool,
    pub audio_normalize: bool,
    #[serde(default)]
    pub blur_kind: BlurKind,
    #[serde(default)]
    pub blur_strength: f32,
    #[serde(default)]
    pub keyframes: ClipKeyframes,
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
    #[serde(default)]
    pub blur_kind: BlurKind,
    #[serde(default)]
    pub blur_strength: f32,
    #[serde(default)]
    pub keyframes: ClipKeyframes,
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
            blur_kind: BlurKind::None,
            blur_strength: 0.0,
            keyframes: ClipKeyframes::default(),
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
            blur_kind: BlurKind::None,
            blur_strength: 0.0,
            keyframes: ClipKeyframes::default(),
        }
    }

    pub fn effective_blur(&self) -> (BlurKind, f32) {
        if self.blur_kind == BlurKind::None
            || !self.blur_strength.is_finite()
            || self.blur_strength <= 0.01
        {
            (BlurKind::None, 0.0)
        } else {
            (self.blur_kind, self.blur_strength.clamp(0.0, 1.0))
        }
    }

    pub fn blur_cache_key(&self) -> (u8, u16) {
        let (kind, strength) = self.effective_blur();
        (kind as u8, (strength * 1000.0).round() as u16)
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

        let fallback_opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let base_opacity = self
            .keyframes
            .evaluate(KeyframeProperty::Opacity, local, fallback_opacity)
            .clamp(0.0, 1.0);
        (base_opacity * factor).clamp(0.0, 1.0)
    }

    pub fn effective_transform_at(&self, timeline_time_us: TimeUs) -> ClipTransform {
        if self.keyframes.is_empty() {
            return self.transform;
        }
        let local_us =
            (timeline_time_us - self.timeline_start_us).clamp(0, self.duration_us.max(0));
        let mut t = self.transform;
        t.pos_x = self
            .keyframes
            .evaluate(KeyframeProperty::PosX, local_us, self.transform.pos_x)
            .clamp(-1.0, 1.0);
        t.pos_y = self
            .keyframes
            .evaluate(KeyframeProperty::PosY, local_us, self.transform.pos_y)
            .clamp(-1.0, 1.0);
        t.scale = self
            .keyframes
            .evaluate(KeyframeProperty::Scale, local_us, self.transform.scale)
            .clamp(0.1, 4.0);
        t.rotation_deg = self.keyframes.evaluate(
            KeyframeProperty::Rotation,
            local_us,
            self.transform.rotation_deg,
        );
        t
    }

    pub fn effective_volume_at(&self, timeline_time_us: TimeUs) -> f32 {
        let local_us =
            (timeline_time_us - self.timeline_start_us).clamp(0, self.duration_us.max(0));
        let fallback = if self.volume.is_finite() {
            self.volume
        } else {
            1.0
        };
        self.keyframes
            .evaluate(KeyframeProperty::Volume, local_us, fallback)
            .clamp(0.0, 2.0)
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

    pub fn extract_attributes(&self) -> ClipAttributes {
        ClipAttributes {
            transform: self.transform,
            color_adjust: self.color_adjust,
            opacity: self.opacity,
            volume: self.volume,
            audio_denoise: self.audio_denoise,
            audio_normalize: self.audio_normalize,
            blur_kind: self.blur_kind,
            blur_strength: self.blur_strength,
            keyframes: self.keyframes.clone(),
        }
    }

    pub fn apply_attributes(&mut self, attrs: &ClipAttributes) {
        self.transform = attrs.transform;
        self.color_adjust = attrs.color_adjust;
        self.opacity = attrs.opacity;
        self.volume = attrs.volume;
        self.audio_denoise = attrs.audio_denoise;
        self.audio_normalize = attrs.audio_normalize;
        self.blur_kind = attrs.blur_kind;
        self.blur_strength = attrs.blur_strength;
        self.keyframes = attrs.keyframes.clone();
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
    pub solo: bool,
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
            solo: false,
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

    pub fn is_track_visually_active(&self, track_idx: usize) -> bool {
        let Some(track) = self.tracks.get(track_idx) else {
            return false;
        };
        if track.kind == TrackKind::Audio || track.hidden {
            return false;
        }
        let any_solo_same_kind = self.tracks.iter().any(|t| t.kind == track.kind && t.solo);
        if any_solo_same_kind {
            track.solo
        } else {
            true
        }
    }

    pub fn is_track_audible(&self, track_idx: usize) -> bool {
        let Some(track) = self.tracks.get(track_idx) else {
            return false;
        };
        if !matches!(track.kind, TrackKind::Video | TrackKind::Audio) || track.muted {
            return false;
        }
        let any_audio_solo = self
            .tracks
            .iter()
            .any(|t| matches!(t.kind, TrackKind::Video | TrackKind::Audio) && t.solo);
        if any_audio_solo {
            track.solo
        } else {
            true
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

    #[test]
    fn test_blur_and_text_animation_serde_backward_compat() {
        let clip_id = Uuid::new_v4();
        let legacy_json = format!(
            r#"{{
                "id": "{clip_id}",
                "label": "Legacy Text",
                "content": {{
                    "Text": {{
                        "text": "Hello",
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
        assert_eq!(decoded.blur_kind, BlurKind::None);
        assert_eq!(decoded.blur_strength, 0.0);

        let ClipContent::Text(st) = &decoded.content else {
            panic!("expected Text clip");
        };
        assert_eq!(st.animation_in, TextAnimation::None);
        assert_eq!(st.anim_in_us, 350_000);

        let mut custom = decoded.clone();
        custom.blur_kind = BlurKind::Pixelate;
        custom.blur_strength = 0.65;
        if let ClipContent::Text(ref mut s) = custom.content {
            s.animation_in = TextAnimation::SlideUp;
            s.anim_in_us = 600_000;
        }
        let json = serde_json::to_string(&custom).expect("serialize custom clip");
        let rt: Clip = serde_json::from_str(&json).expect("deserialize custom clip");
        assert_eq!(rt, custom);
    }

    #[test]
    fn test_clip_effective_blur_and_cache_key() {
        let mut clip = Clip::new_text("T", TextStyle::title_center("T"), 0, 1_000_000);

        // Default None
        assert_eq!(clip.effective_blur(), (BlurKind::None, 0.0));
        assert_eq!(clip.blur_cache_key(), (0, 0));

        // Strength <= 0.01 treated as None
        clip.blur_kind = BlurKind::Blur;
        clip.blur_strength = 0.01;
        assert_eq!(clip.effective_blur(), (BlurKind::None, 0.0));
        assert_eq!(clip.blur_cache_key(), (0, 0));

        // NaN treated as None
        clip.blur_strength = f32::NAN;
        assert_eq!(clip.effective_blur(), (BlurKind::None, 0.0));
        assert_eq!(clip.blur_cache_key(), (0, 0));

        // Clamping > 1.0
        clip.blur_kind = BlurKind::Blur;
        clip.blur_strength = 2.5;
        assert_eq!(clip.effective_blur(), (BlurKind::Blur, 1.0));
        assert_eq!(clip.blur_cache_key(), (BlurKind::Blur as u8, 1000));

        // Valid Pixelate
        clip.blur_kind = BlurKind::Pixelate;
        clip.blur_strength = 0.425;
        assert_eq!(clip.effective_blur(), (BlurKind::Pixelate, 0.425));
        assert_eq!(clip.blur_cache_key(), (BlurKind::Pixelate as u8, 425));
    }

    #[test]
    fn test_text_style_effective_anim_in_us() {
        let mut style = TextStyle::title_center("Title");
        assert_eq!(style.effective_anim_in_us(), 350_000);

        style.anim_in_us = 0;
        assert_eq!(style.effective_anim_in_us(), 50_000);

        style.anim_in_us = -100_000;
        assert_eq!(style.effective_anim_in_us(), 50_000);

        style.anim_in_us = 5_000_000;
        assert_eq!(style.effective_anim_in_us(), 2_000_000);

        style.anim_in_us = 750_000;
        assert_eq!(style.effective_anim_in_us(), 750_000);
    }

    #[test]
    fn test_clip_attributes_copy_blur() {
        let mut src = Clip::new_text("Src", TextStyle::lower_third("A"), 0, 1_000_000);
        src.blur_kind = BlurKind::Blur;
        src.blur_strength = 0.75;

        let attrs = src.extract_attributes();
        assert_eq!(attrs.blur_kind, BlurKind::Blur);
        assert_eq!(attrs.blur_strength, 0.75);

        let mut dst = Clip::new_text("Dst", TextStyle::top_badge("B"), 0, 1_000_000);
        assert_eq!(dst.blur_kind, BlurKind::None);
        assert_eq!(dst.blur_strength, 0.0);

        dst.apply_attributes(&attrs);
        assert_eq!(dst.blur_kind, BlurKind::Blur);
        assert_eq!(dst.blur_strength, 0.75);
    }

    #[test]
    fn test_easing_and_keyframes_evaluate() {
        // Easing::apply curves at t = 0.0, 0.25, 0.5, 0.75, 1.0 and clamped out-of-range
        assert_eq!(Easing::Linear.apply(-0.5), 0.0);
        assert_eq!(Easing::Linear.apply(1.5), 1.0);
        assert!((Easing::Linear.apply(0.25) - 0.25).abs() < 1e-6);
        assert!((Easing::EaseIn.apply(0.5) - 0.25).abs() < 1e-6);
        assert!((Easing::EaseOut.apply(0.5) - 0.75).abs() < 1e-6);
        assert!((Easing::EaseInOut.apply(0.5) - 0.5).abs() < 1e-6);
        assert!((Easing::EaseInOut.apply(0.25) - 0.15625).abs() < 1e-6);

        let mut kfs = ClipKeyframes::default();
        assert!(kfs.is_empty());
        // Empty fallback
        assert_eq!(kfs.evaluate(KeyframeProperty::PosX, 500_000, 0.42), 0.42);

        // Single keyframe
        kfs.set_keyframe(KeyframeProperty::PosX, 1_000_000, 0.2, Easing::Linear);
        assert!(!kfs.is_empty());
        assert_eq!(kfs.evaluate(KeyframeProperty::PosX, 0, 0.99), 0.2);
        assert_eq!(kfs.evaluate(KeyframeProperty::PosX, 2_000_000, 0.99), 0.2);

        // Multi-keyframe with Linear, EaseIn, EaseOut, EaseInOut
        kfs.set_keyframe(KeyframeProperty::PosX, 2_000_000, 1.0, Easing::EaseIn);
        kfs.set_keyframe(KeyframeProperty::PosX, 3_000_000, 0.0, Easing::EaseOut);
        kfs.set_keyframe(KeyframeProperty::PosX, 4_000_000, 1.0, Easing::EaseInOut);
        kfs.set_keyframe(KeyframeProperty::PosX, 5_000_000, 0.0, Easing::Linear);

        // Before first & after last
        assert!((kfs.evaluate(KeyframeProperty::PosX, 500_000, 0.0) - 0.2).abs() < 1e-6);
        assert!((kfs.evaluate(KeyframeProperty::PosX, 6_000_000, 0.0) - 0.0).abs() < 1e-6);

        // Segment 0->1: Linear 0.2 -> 1.0 at midpoint 1.5s = 0.6
        assert!((kfs.evaluate(KeyframeProperty::PosX, 1_500_000, 0.0) - 0.6).abs() < 1e-5);
        // Segment 1->2: EaseIn 1.0 -> 0.0 at midpoint 2.5s = 1.0 + (-1.0) * 0.25 = 0.75
        assert!((kfs.evaluate(KeyframeProperty::PosX, 2_500_000, 0.0) - 0.75).abs() < 1e-5);
        // Segment 2->3: EaseOut 0.0 -> 1.0 at midpoint 3.5s = 0.75
        assert!((kfs.evaluate(KeyframeProperty::PosX, 3_500_000, 0.0) - 0.75).abs() < 1e-5);
        // Segment 3->4: EaseInOut 1.0 -> 0.0 at 4.25s (t=0.25, ease=0.15625) = 0.84375
        assert!((kfs.evaluate(KeyframeProperty::PosX, 4_250_000, 0.0) - 0.84375).abs() < 1e-5);

        // Navigation & clustering helpers
        kfs.set_keyframe(KeyframeProperty::PosY, 1_005_000, -0.5, Easing::Linear);
        let times = kfs.all_keyframe_times();
        assert_eq!(times.len(), 5); // 1_005_000 clustered with 1_000_000
        assert_eq!(
            kfs.prev_keyframe_time(KeyframeProperty::PosX, 2_000_000),
            Some(1_000_000)
        );
        assert_eq!(
            kfs.next_keyframe_time(KeyframeProperty::PosX, 2_000_000),
            Some(3_000_000)
        );
    }

    #[test]
    fn test_clip_and_attributes_keyframes_serde_backward_compat() {
        let clip_id = Uuid::new_v4();
        let asset_id = Uuid::new_v4();
        let legacy_clip_json = format!(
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
        let decoded_clip: Clip =
            serde_json::from_str(&legacy_clip_json).expect("legacy clip without keyframes");
        assert!(decoded_clip.keyframes.is_empty());

        let legacy_attrs_json = r#"{
            "transform": { "scale": 1.0, "pos_x": 0.0, "pos_y": 0.0, "rotation_deg": 0.0, "flip_h": false, "flip_v": false },
            "color_adjust": { "brightness": 0.0, "contrast": 1.0, "saturation": 1.0 },
            "opacity": 0.9,
            "volume": 0.8,
            "audio_denoise": false,
            "audio_normalize": false
        }"#;
        let decoded_attrs: ClipAttributes =
            serde_json::from_str(legacy_attrs_json).expect("legacy attrs without keyframes");
        assert!(decoded_attrs.keyframes.is_empty());

        // Round-trip clip & attributes with keyframes
        let mut custom = decoded_clip;
        custom
            .keyframes
            .set_keyframe(KeyframeProperty::Scale, 0, 1.0, Easing::EaseInOut);
        custom
            .keyframes
            .set_keyframe(KeyframeProperty::Scale, 1_000_000, 1.5, Easing::Linear);
        let attrs = custom.extract_attributes();
        assert_eq!(attrs.keyframes, custom.keyframes);

        let rt_clip: Clip =
            serde_json::from_str(&serde_json::to_string(&custom).unwrap()).unwrap();
        assert_eq!(rt_clip, custom);
        let rt_attrs: ClipAttributes =
            serde_json::from_str(&serde_json::to_string(&attrs).unwrap()).unwrap();
        assert_eq!(rt_attrs, attrs);
    }

    #[test]
    fn test_clip_effective_transform_opacity_and_volume_at() {
        let mut clip = Clip::new_text("Anim", TextStyle::title_center("A"), 1_000_000, 4_000_000);
        clip.transform.flip_h = true;
        clip.fade_in_us = 1_000_000;
        clip.keyframes
            .set_keyframe(KeyframeProperty::PosX, 0, -0.5, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::PosX, 2_000_000, 0.5, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::PosY, 0, 0.0, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::PosY, 2_000_000, 1.5, Easing::Linear); // clamps to 1.0
        clip.keyframes
            .set_keyframe(KeyframeProperty::Scale, 0, 1.0, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::Scale, 2_000_000, 2.0, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::Rotation, 0, 0.0, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::Rotation, 2_000_000, 90.0, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::Opacity, 0, 0.8, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::Opacity, 2_000_000, 0.4, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::Volume, 0, 0.5, Easing::Linear);
        clip.keyframes
            .set_keyframe(KeyframeProperty::Volume, 2_000_000, 1.5, Easing::Linear);

        // At timeline 2.0s (local 1.0s = midpoint of 0..2s)
        let t_mid = clip.effective_transform_at(2_000_000);
        assert!(t_mid.flip_h);
        assert!((t_mid.pos_x - 0.0).abs() < 1e-5);
        assert!((t_mid.pos_y - 0.75).abs() < 1e-5);
        assert!((t_mid.scale - 1.5).abs() < 1e-5);
        assert!((t_mid.rotation_deg - 45.0).abs() < 1e-5);

        // Clamping check at timeline 3.0s (local 2.0s): pos_y = 1.5 -> clamped to 1.0
        let t_end = clip.effective_transform_at(3_000_000);
        assert!((t_end.pos_y - 1.0).abs() < 1e-5);

        // Opacity combined with fade_in_us (1.0s):
        // At timeline 1.5s (local 0.5s): fade factor = vegas_video_fade_curve(0.5) = 0.5
        // Keyframed opacity at local 0.5s = 0.8 + (0.4 - 0.8) * 0.25 = 0.7
        // Effective = 0.7 * 0.5 = 0.35
        let op_fade = clip.effective_opacity_at(1_500_000);
        assert!((op_fade - 0.35).abs() < 1e-5);

        // After fade-in at timeline 2.0s (local 1.0s): keyframed opacity = 0.6
        let op_mid = clip.effective_opacity_at(2_000_000);
        assert!((op_mid - 0.6).abs() < 1e-5);

        // Volume at timeline 2.0s (local 1.0s): 1.0
        assert!((clip.effective_volume_at(2_000_000) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_move_keyframes_from_snapshot_no_weld_and_clean_replace() {
        let mut orig = ClipKeyframes::default();
        orig.set_keyframe(KeyframeProperty::PosX, 1_000_000, 0.1, Easing::Linear);
        orig.set_keyframe(KeyframeProperty::PosX, 2_000_000, 0.5, Easing::EaseIn);
        orig.set_keyframe(KeyframeProperty::PosX, 3_000_000, 0.9, Easing::EaseOut);

        // Drag keyframe at 1s past keyframe at 2s to 2.5s (computing from snapshot)
        let dragged_past = ClipKeyframes::move_keyframes_from_snapshot(
            &orig,
            1_000_000,
            2_500_000,
            5_000_000,
            KEYFRAME_TIME_TOL_US,
        );
        let px = dragged_past.track(KeyframeProperty::PosX);
        assert_eq!(px.len(), 3);
        assert_eq!(px[0].time_us, 2_000_000);
        assert!((px[0].value - 0.5).abs() < 1e-6);
        assert_eq!(px[1].time_us, 2_500_000);
        assert!((px[1].value - 0.1).abs() < 1e-6);
        assert_eq!(px[2].time_us, 3_000_000);
        assert!((px[2].value - 0.9).abs() < 1e-6);

        // Drop keyframe from 1s directly onto existing keyframe at 2s -> cleanly replaces without duplicate
        let dropped_on = ClipKeyframes::move_keyframes_from_snapshot(
            &orig,
            1_000_000,
            2_005_000,
            5_000_000,
            KEYFRAME_TIME_TOL_US,
        );
        let px2 = dropped_on.track(KeyframeProperty::PosX);
        assert_eq!(px2.len(), 2);
        assert_eq!(px2[0].time_us, 2_005_000);
        assert!((px2[0].value - 0.1).abs() < 1e-6);
        assert_eq!(px2[1].time_us, 3_000_000);
        assert!((px2[1].value - 0.9).abs() < 1e-6);
    }

    #[test]
    fn test_shift_on_left_trim_past_all_keyframes_preserves_held_value() {
        let mut kfs = ClipKeyframes::default();
        kfs.set_keyframe(KeyframeProperty::Opacity, 500_000, 0.2, Easing::EaseIn);
        kfs.set_keyframe(KeyframeProperty::Opacity, 1_500_000, 0.75, Easing::EaseOut);

        // Trim left by 2.0s (past all keyframes), remaining duration 2.0s
        kfs.shift_on_left_trim(2_000_000, 2_000_000);
        let op = kfs.track(KeyframeProperty::Opacity);
        assert_eq!(op.len(), 1);
        assert_eq!(op[0].time_us, 0);
        assert!((op[0].value - 0.75).abs() < 1e-6);
        assert_eq!(op[0].easing, Easing::Linear);
    }
}
