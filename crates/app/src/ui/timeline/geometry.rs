use crate::state::YuiCutApp;
use egui::{Pos2, Rect, Vec2};
use yuicut_core::*;
pub(super) const HEADER_WIDTH: f32 = 218.0;
pub(super) const TRACK_GRIP_WIDTH: f32 = 16.0;
pub(super) const RULER_HEIGHT: f32 = 26.0;
pub(super) const TRIM_HANDLE_PX: f32 = 8.0;
pub(super) const FADE_HANDLE_W: f32 = 11.0;
pub(super) const FADE_HANDLE_H: f32 = 12.0;
pub(super) const MIN_ZOOM: f32 = 2.0;
pub(super) const MAX_ZOOM: f32 = 1600.0;
pub(super) const MIN_TRACK_HEIGHT_TEXT: f32 = 28.0;
pub(super) const MIN_TRACK_HEIGHT_MEDIA: f32 = 32.0;
pub(super) const MAX_TRACK_HEIGHT: f32 = 220.0;
pub(super) const RESIZE_BORDER_HIT_PX: f32 = 4.5;

pub(super) fn toggle_track_collapse(track: &mut Track) {
    let min_h = min_track_height(track.kind);
    let effectively_collapsed = track.collapsed || track_height(track) <= min_h + 2.0;
    if effectively_collapsed {
        track.collapsed = false;
        if track.custom_height.is_some_and(|h| h <= min_h + 4.0) {
            track.custom_height = None;
        }
    } else {
        track.collapsed = true;
    }
}

pub(super) fn fade_in_handle_rect(fade_band: Rect, fade_in_us: TimeUs, px_per_us: f32) -> Rect {
    let max_offset = (fade_band.width() - FADE_HANDLE_W).max(0.0);
    let offset = (fade_in_us as f32 * px_per_us).clamp(0.0, max_offset);
    Rect::from_min_size(
        Pos2::new(fade_band.left() + offset, fade_band.top() + 1.0),
        Vec2::new(FADE_HANDLE_W, FADE_HANDLE_H),
    )
}

pub(super) fn fade_out_handle_rect(fade_band: Rect, fade_out_us: TimeUs, px_per_us: f32) -> Rect {
    let max_offset = (fade_band.width() - FADE_HANDLE_W).max(0.0);
    let offset = (fade_out_us as f32 * px_per_us).clamp(0.0, max_offset);
    Rect::from_min_size(
        Pos2::new(
            fade_band.right() - FADE_HANDLE_W - offset,
            fade_band.top() + 1.0,
        ),
        Vec2::new(FADE_HANDLE_W, FADE_HANDLE_H),
    )
}

pub(super) fn clip_fade_band_rect(clip_rect: Rect, track_kind: TrackKind, collapsed: bool) -> Rect {
    if !collapsed && clip_rect.height() >= 44.0 {
        match track_kind {
            TrackKind::Video => Rect::from_min_max(
                Pos2::new(clip_rect.left(), (clip_rect.top() + 18.0).min(clip_rect.bottom())),
                clip_rect.max,
            ),
            TrackKind::Audio => Rect::from_min_max(
                Pos2::new(clip_rect.left(), (clip_rect.top() + 16.0).min(clip_rect.bottom())),
                clip_rect.max,
            ),
            TrackKind::Text => clip_rect,
        }
    } else {
        clip_rect
    }
}

pub(super) fn format_fade_duration(us: TimeUs) -> String {
    let total_centis = ((us.max(0) as f64) / 10_000.0).round() as i64;
    let centis = total_centis % 100;
    let total_secs = total_centis / 100;
    let secs = total_secs % 60;
    let mins = total_secs / 60;
    format!("{mins:02}:{secs:02}.{centis:02}")
}

pub(super) fn default_track_height(kind: TrackKind) -> f32 {
    match kind {
        TrackKind::Text => 44.0,
        TrackKind::Video => 116.0,
        TrackKind::Audio => 56.0,
    }
}

pub(super) fn min_track_height(kind: TrackKind) -> f32 {
    match kind {
        TrackKind::Text => MIN_TRACK_HEIGHT_TEXT,
        TrackKind::Video | TrackKind::Audio => MIN_TRACK_HEIGHT_MEDIA,
    }
}

pub(super) fn track_height(track: &Track) -> f32 {
    let min_h = min_track_height(track.kind);
    if track.collapsed {
        min_h
    } else {
        track
            .custom_height
            .unwrap_or_else(|| default_track_height(track.kind))
            .clamp(min_h, MAX_TRACK_HEIGHT)
    }
}

pub(super) fn total_tracks_height(tracks: &[Track]) -> f32 {
    tracks.iter().map(track_height).sum()
}

pub(super) fn track_y_range(tracks: &[Track], target_ti: usize, base_y: f32) -> (f32, f32) {
    let mut y = base_y;
    for (i, t) in tracks.iter().enumerate() {
        let h = track_height(t);
        if i == target_ti {
            return (y, y + h);
        }
        y += h;
    }
    (y, y)
}

pub(crate) fn y_to_track_index(tracks: &[Track], y: f32, base_y: f32) -> Option<usize> {
    if y < base_y {
        return None;
    }
    let mut cur = base_y;
    for (i, t) in tracks.iter().enumerate() {
        let next = cur + track_height(t);
        if y >= cur && y < next {
            return Some(i);
        }
        cur = next;
    }
    None
}

pub(super) fn hit_track_resize_border(
    tracks: &[Track],
    pos: Pos2,
    full_rect: Rect,
    tracks_rect: Rect,
    base_y: f32,
) -> Option<usize> {
    if pos.x < full_rect.left()
        || pos.x > full_rect.left() + HEADER_WIDTH
        || pos.y < tracks_rect.top()
        || pos.y > tracks_rect.bottom() + RESIZE_BORDER_HIT_PX
    {
        return None;
    }
    for (ti, _) in tracks.iter().enumerate() {
        let (_, y1) = track_y_range(tracks, ti, base_y);
        if y1 >= tracks_rect.top()
            && y1 <= tracks_rect.bottom() + RESIZE_BORDER_HIT_PX
            && (pos.y - y1).abs() <= RESIZE_BORDER_HIT_PX
        {
            return Some(ti);
        }
    }
    None
}

pub(super) fn track_insert_slot_at_y(tracks: &[Track], y: f32, base_y: f32) -> usize {
    for (i, _) in tracks.iter().enumerate() {
        let (y0, y1) = track_y_range(tracks, i, base_y);
        if y < (y0 + y1) * 0.5 {
            return i;
        }
    }
    tracks.len()
}

pub(super) fn insert_slot_to_target_idx(from_idx: usize, insert_slot: usize) -> Option<usize> {
    if insert_slot == from_idx || insert_slot == from_idx + 1 {
        None
    } else if insert_slot < from_idx {
        Some(insert_slot)
    } else {
        Some(insert_slot - 1)
    }
}

pub(super) fn hit_track_drag_grip(
    tracks: &[Track],
    pos: Pos2,
    full_rect: Rect,
    tracks_rect: Rect,
    base_y: f32,
) -> Option<usize> {
    if pos.x < full_rect.left()
        || pos.x > full_rect.left() + TRACK_GRIP_WIDTH
        || pos.y < tracks_rect.top()
        || pos.y > tracks_rect.bottom()
    {
        return None;
    }
    for (ti, _) in tracks.iter().enumerate() {
        let (y0, y1) = track_y_range(tracks, ti, base_y);
        if pos.y >= y0 && pos.y < y1 {
            return Some(ti);
        }
    }
    None
}

pub(super) fn clip_has_audio(project: &Project, clip: &Clip, track_kind: TrackKind) -> bool {
    if track_kind == TrackKind::Video && clip.audio_detached {
        return false;
    }
    clip.asset_id()
        .and_then(|id| project.find_asset(id))
        .is_some_and(|a| a.has_audio)
}

pub(super) fn clip_audio_wave_rect(
    clip_rect: Rect,
    track_kind: TrackKind,
    has_audio: bool,
    collapsed: bool,
) -> Option<Rect> {
    if !has_audio || collapsed || clip_rect.height() < 46.0 {
        return None;
    }
    match track_kind {
        TrackKind::Video => {
            if clip_rect.height() < 56.0 {
                return None;
            }
            let wave_h = (clip_rect.height() * 0.44).clamp(32.0, 96.0);
            let top = (clip_rect.bottom() - wave_h).max(clip_rect.top() + 22.0);
            if clip_rect.bottom() - top >= 16.0 {
                Some(Rect::from_min_max(
                    Pos2::new(clip_rect.left(), top),
                    clip_rect.max,
                ))
            } else {
                None
            }
        }
        TrackKind::Audio => {
            let top = (clip_rect.top() + 16.0).min(clip_rect.bottom() - 12.0);
            Some(Rect::from_min_max(
                Pos2::new(clip_rect.left(), top),
                clip_rect.max,
            ))
        }
        TrackKind::Text => None,
    }
}

/// Maps clip volume (`0.0..=2.0`) to a Y coordinate inside `wave_rect`:
/// `0.0..=1.0` spans bottom -> 65% height; `1.0..=2.0` spans 65% -> top.
pub(super) fn volume_to_y(volume: f32, wave_rect: Rect) -> f32 {
    let v = volume.clamp(0.0, 2.0);
    let frac = if v <= 1.0 {
        v * 0.65
    } else {
        0.65 + (v - 1.0) * 0.35
    };
    let usable_h = (wave_rect.height() - 6.0).max(4.0);
    wave_rect.bottom() - 3.0 - frac * usable_h
}

/// Inverse of `volume_to_y`, snapping gently to 100% (`1.0`).
pub(super) fn y_to_volume(y: f32, wave_rect: Rect) -> f32 {
    let usable_h = (wave_rect.height() - 6.0).max(4.0);
    let frac = ((wave_rect.bottom() - 3.0 - y) / usable_h).clamp(0.0, 1.0);
    let raw = if frac <= 0.65 {
        frac / 0.65
    } else {
        1.0 + (frac - 0.65) / 0.35
    };
    if (raw - 1.0).abs() < 0.03 {
        1.0
    } else {
        raw.clamp(0.0, 2.0)
    }
}

pub(super) fn hit_test_keyframe(
    app: &YuiCutApp,
    pos: Pos2,
    tracks_rect: Rect,
    base_y: f32,
    time_to_x: impl Fn(TimeUs) -> f32,
) -> Option<(uuid::Uuid, TimeUs)> {
    if !tracks_rect.contains(pos) {
        return None;
    }
    let ti = y_to_track_index(&app.project.tracks, pos.y, base_y)?;
    let track = &app.project.tracks[ti];
    if track.collapsed {
        return None;
    }
    let (y0, y1) = track_y_range(&app.project.tracks, ti, base_y);
    for clip in track.clips.iter().rev() {
        if clip.keyframes.is_empty() {
            continue;
        }
        let x0 = time_to_x(clip.timeline_start_us);
        let x1 = time_to_x(clip.timeline_end_us()).max(x0 + 6.0);
        let clip_rect = Rect::from_min_max(Pos2::new(x0, y0 + 3.0), Pos2::new(x1, y1 - 3.0));
        let ky = clip_rect.bottom() - 8.0;
        for kf_t in clip.keyframes.all_keyframe_times() {
            let kx = time_to_x(clip.timeline_start_us + kf_t);
            if kx < clip_rect.left() || kx > clip_rect.right() {
                continue;
            }
            if (pos - Pos2::new(kx, ky)).length() <= 7.0 {
                return Some((clip.id, kf_t));
            }
        }
    }
    None
}

pub(super) enum HitKind {
    FadeIn,
    FadeOut,
    LeftEdge,
    RightEdge,
    VolumeLine,
    Body,
}

pub(super) fn hit_test_clip(
    app: &YuiCutApp,
    pos: Pos2,
    tracks_rect: Rect,
    base_y: f32,
    time_to_x: impl Fn(TimeUs) -> f32,
    px_per_us: f32,
) -> Option<(uuid::Uuid, HitKind)> {
    if !tracks_rect.contains(pos) {
        return None;
    }
    let ti = y_to_track_index(&app.project.tracks, pos.y, base_y)?;
    let (y0, y1) = track_y_range(&app.project.tracks, ti, base_y);
    let track = &app.project.tracks[ti];
    for clip in track.clips.iter().rev() {
        let x0 = time_to_x(clip.timeline_start_us);
        let x1 = time_to_x(clip.timeline_end_us()).max(x0 + 6.0);
        if pos.x >= x0 && pos.x <= x1 {
            let clip_rect =
                Rect::from_min_max(Pos2::new(x0, y0 + 3.0), Pos2::new(x1, y1 - 3.0));
            let fade_band = clip_fade_band_rect(clip_rect, track.kind, track.collapsed);
            if fade_band.width() >= 28.0 && fade_band.height() >= 14.0 {
                let has_incoming_xfade = clip
                    .transition_in
                    .filter(|t| t.kind == yuicut_core::TransitionKind::Crossfade)
                    .and_then(|_| {
                        yuicut_core::find_previous_adjacent_or_overlapping_clip(track, clip.id)
                    })
                    .is_some_and(|pi| {
                        let ov_end = track.clips[pi]
                            .timeline_end_us()
                            .min(clip.timeline_end_us());
                        ov_end > clip.timeline_start_us
                    });
                if !has_incoming_xfade
                    && fade_in_handle_rect(fade_band, clip.fade_in_us, px_per_us)
                        .expand(3.0)
                        .contains(pos)
                {
                    return Some((clip.id, HitKind::FadeIn));
                }
                if fade_out_handle_rect(fade_band, clip.fade_out_us, px_per_us)
                    .expand(3.0)
                    .contains(pos)
                {
                    return Some((clip.id, HitKind::FadeOut));
                }
            }
            if (pos.x - x0).abs() <= TRIM_HANDLE_PX && (x1 - x0) > TRIM_HANDLE_PX * 2.5 {
                return Some((clip.id, HitKind::LeftEdge));
            }
            if (x1 - pos.x).abs() <= TRIM_HANDLE_PX && (x1 - x0) > TRIM_HANDLE_PX * 2.5 {
                return Some((clip.id, HitKind::RightEdge));
            }
            let has_audio = clip_has_audio(&app.project, clip, track.kind);
            if let Some(wave_rect) =
                clip_audio_wave_rect(clip_rect, track.kind, has_audio, track.collapsed)
            {
                let vol_y = volume_to_y(clip.volume, wave_rect);
                if (pos.y - vol_y).abs() <= 5.0 {
                    return Some((clip.id, HitKind::VolumeLine));
                }
            }
            return Some((clip.id, HitKind::Body));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_track_resize_restricted_to_header() {
        let proj = Project::new_default("Resize");
        let full_rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(1000.0, 300.0));
        let tracks_rect = Rect::from_min_max(
            Pos2::new(HEADER_WIDTH, RULER_HEIGHT),
            Pos2::new(1000.0, 300.0),
        );
        let base_y = tracks_rect.top();
        let (_, y1) = track_y_range(&proj.tracks, 0, base_y);

        assert_eq!(
            hit_track_resize_border(
                &proj.tracks,
                Pos2::new(HEADER_WIDTH * 0.5, y1),
                full_rect,
                tracks_rect,
                base_y,
            ),
            Some(0)
        );

        assert_eq!(
            hit_track_resize_border(
                &proj.tracks,
                Pos2::new(HEADER_WIDTH + 40.0, y1),
                full_rect,
                tracks_rect,
                base_y,
            ),
            None
        );
    }

    #[test]
    fn test_track_reorder_slot_mapping() {
        assert_eq!(insert_slot_to_target_idx(0, 0), None);
        assert_eq!(insert_slot_to_target_idx(0, 1), None);
        assert_eq!(insert_slot_to_target_idx(0, 2), Some(1));
        assert_eq!(insert_slot_to_target_idx(0, 3), Some(2));
        assert_eq!(insert_slot_to_target_idx(2, 0), Some(0));
        assert_eq!(insert_slot_to_target_idx(2, 1), Some(1));
        assert_eq!(insert_slot_to_target_idx(2, 2), None);
        assert_eq!(insert_slot_to_target_idx(2, 3), None);
    }

    #[test]
    fn test_track_drag_grip_restricted_to_left_dots() {
        let proj = Project::new_default("Grip");
        let full_rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(1000.0, 300.0));
        let tracks_rect = Rect::from_min_max(
            Pos2::new(HEADER_WIDTH, RULER_HEIGHT),
            Pos2::new(1000.0, 300.0),
        );
        let base_y = tracks_rect.top();
        let (y0, y1) = track_y_range(&proj.tracks, 0, base_y);
        let mid_y = (y0 + y1) * 0.5;

        // Inside the 6-dot grip on the left edge -> matches track 0
        assert_eq!(
            hit_track_drag_grip(
                &proj.tracks,
                Pos2::new(10.0, mid_y),
                full_rect,
                tracks_rect,
                base_y,
            ),
            Some(0)
        );

        // Over the track name text -> does NOT initiate reorder
        assert_eq!(
            hit_track_drag_grip(
                &proj.tracks,
                Pos2::new(50.0, mid_y),
                full_rect,
                tracks_rect,
                base_y,
            ),
            None
        );
    }
}
