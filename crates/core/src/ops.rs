use crate::model::*;
use std::collections::HashSet;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Track index {0} out of bounds")]
    InvalidTrack(usize),
    #[error("Track '{0}' is locked")]
    TrackLocked(String),
    #[error("Track '{0}' does not accept this clip type")]
    IncompatibleTrack(String),
    #[error("Media asset {0} not found")]
    AssetNotFound(Uuid),
    #[error("Clip {0} not found")]
    ClipNotFound(Uuid),
    #[error("Split position is outside the clip bounds")]
    InvalidSplitPosition,
    #[error("no previous adjacent or overlapping clip")]
    NoPreviousClip,
}

#[derive(Debug, Clone)]
pub struct ActiveVisualClip {
    pub track_index: usize,
    pub track_kind: TrackKind,
    pub clip: Clip,
    pub effective_opacity: f32,
}

/// Snaps `candidate_us` to nearby clip edges, 0, markers, or the playhead within `threshold_us`,
/// ignoring any clips whose IDs are in `exclude_clip_ids`.
pub fn snap_time_excluding(
    project: &Project,
    candidate_us: TimeUs,
    exclude_clip_ids: &[Uuid],
    playhead_us: TimeUs,
    threshold_us: TimeUs,
) -> (TimeUs, Option<TimeUs>) {
    let mut best_target: Option<TimeUs> = None;
    let mut best_dist = threshold_us.saturating_add(1);

    let mut check = |target: TimeUs| {
        let dist = (candidate_us - target).abs();
        if dist <= threshold_us && dist < best_dist {
            best_dist = dist;
            best_target = Some(target);
        }
    };

    check(0);
    check(playhead_us);

    for marker in &project.markers {
        check(marker.time_us);
    }

    for track in &project.tracks {
        for clip in &track.clips {
            if exclude_clip_ids.contains(&clip.id) {
                continue;
            }
            check(clip.timeline_start_us);
            check(clip.timeline_end_us());
        }
    }

    match best_target {
        Some(t) => (t, Some(t)),
        None => (candidate_us.max(0), None),
    }
}

/// Snaps `candidate_us` to nearby clip edges, 0, or the playhead within `threshold_us`.
pub fn snap_time(
    project: &Project,
    candidate_us: TimeUs,
    exclude_clip_id: Option<Uuid>,
    playhead_us: TimeUs,
    threshold_us: TimeUs,
) -> (TimeUs, Option<TimeUs>) {
    match exclude_clip_id {
        Some(id) => snap_time_excluding(project, candidate_us, &[id], playhead_us, threshold_us),
        None => snap_time_excluding(project, candidate_us, &[], playhead_us, threshold_us),
    }
}

fn clamp_clip_fades(clip: &mut Clip) {
    let dur = clip.duration_us.max(0);
    clip.fade_in_us = clip.fade_in_us.clamp(0, dur);
    clip.fade_out_us = clip.fade_out_us.clamp(0, dur);
    let sum = clip.fade_in_us.saturating_add(clip.fade_out_us);
    if sum > dur {
        if dur == 0 {
            clip.fade_in_us = 0;
            clip.fade_out_us = 0;
        } else {
            let fi = ((clip.fade_in_us as i128 * dur as i128) / sum as i128) as TimeUs;
            clip.fade_in_us = fi.clamp(0, dur);
            clip.fade_out_us = (dur - clip.fade_in_us).max(0);
        }
    }
}

/// Snaps `candidate_us` to 0 or nearby clip start/end edges across all tracks within `threshold_us`.
pub fn snap_playhead_time(
    project: &Project,
    candidate_us: TimeUs,
    threshold_us: TimeUs,
) -> (TimeUs, Option<TimeUs>) {
    let mut best_target: Option<TimeUs> = None;
    let mut best_dist = threshold_us + 1;

    let mut check = |target: TimeUs| {
        let dist = (candidate_us - target).abs();
        if dist <= threshold_us && dist < best_dist {
            best_dist = dist;
            best_target = Some(target);
        }
    };

    check(0);
    for marker in &project.markers {
        check(marker.time_us);
    }
    for track in &project.tracks {
        for clip in &track.clips {
            check(clip.timeline_start_us);
            check(clip.timeline_end_us());
        }
    }

    match best_target {
        Some(t) => (t, Some(t)),
        None => (candidate_us.max(0), None),
    }
}

pub fn add_marker(project: &mut Project, time_us: TimeUs, label: impl Into<String>) -> Uuid {
    let marker = TimelineMarker::new(time_us, label);
    let id = marker.id;
    project.markers.push(marker);
    project.markers.sort_by_key(|m| m.time_us);
    id
}

pub fn remove_marker(project: &mut Project, marker_id: Uuid) -> Option<TimelineMarker> {
    let pos = project.markers.iter().position(|m| m.id == marker_id)?;
    Some(project.markers.remove(pos))
}

pub fn add_media_clip_to_track(
    project: &mut Project,
    track_idx: usize,
    asset_id: Uuid,
    timeline_start_us: TimeUs,
) -> Result<Uuid, CoreError> {
    let asset = project
        .find_asset(asset_id)
        .cloned()
        .ok_or(CoreError::AssetNotFound(asset_id))?;

    let clip = Clip::new_media(&asset, timeline_start_us);
    let track = project
        .tracks
        .get(track_idx)
        .ok_or(CoreError::InvalidTrack(track_idx))?;

    if track.locked {
        return Err(CoreError::TrackLocked(track.name.clone()));
    }
    if !track.accepts_clip(&clip, &project.assets) {
        return Err(CoreError::IncompatibleTrack(track.name.clone()));
    }

    let id = clip.id;
    let track = &mut project.tracks[track_idx];
    track.clips.push(clip);
    track.clips.sort_by_key(|c| c.timeline_start_us);
    Ok(id)
}

/// Appends a media asset right after the last clip on the target track (ideal for joining videos).
pub fn append_media_clip(
    project: &mut Project,
    track_idx: usize,
    asset_id: Uuid,
) -> Result<Uuid, CoreError> {
    let end_us = project
        .tracks
        .get(track_idx)
        .ok_or(CoreError::InvalidTrack(track_idx))?
        .clips
        .iter()
        .map(|c| c.timeline_end_us())
        .max()
        .unwrap_or(0);
    add_media_clip_to_track(project, track_idx, asset_id, end_us)
}

pub fn add_text_clip_to_track(
    project: &mut Project,
    track_idx: usize,
    label: impl Into<String>,
    style: TextStyle,
    timeline_start_us: TimeUs,
    duration_us: TimeUs,
) -> Result<Uuid, CoreError> {
    let clip = Clip::new_text(label, style, timeline_start_us, duration_us);
    let track = project
        .tracks
        .get(track_idx)
        .ok_or(CoreError::InvalidTrack(track_idx))?;

    if track.locked {
        return Err(CoreError::TrackLocked(track.name.clone()));
    }
    if !track.accepts_clip(&clip, &project.assets) {
        return Err(CoreError::IncompatibleTrack(track.name.clone()));
    }

    let id = clip.id;
    let track = &mut project.tracks[track_idx];
    track.clips.push(clip);
    track.clips.sort_by_key(|c| c.timeline_start_us);
    Ok(id)
}

/// Splits a clip at `split_time_us`, returning `(left_clip_id, right_clip_id)`.
pub fn split_clip_at(
    project: &mut Project,
    clip_id: Uuid,
    split_time_us: TimeUs,
) -> Result<(Uuid, Uuid), CoreError> {
    let (track_idx, clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[track_idx].name.clone(),
        ));
    }

    let clip = &project.tracks[track_idx].clips[clip_idx];
    let left_dur = split_time_us - clip.timeline_start_us;
    let right_dur = clip.timeline_end_us() - split_time_us;

    if left_dur < MIN_CLIP_DURATION_US || right_dur < MIN_CLIP_DURATION_US {
        return Err(CoreError::InvalidSplitPosition);
    }

    let original = project.tracks[track_idx].clips[clip_idx].clone();
    let mut left = original.clone();
    left.duration_us = left_dur;
    left.fade_in_us = original.fade_in_us.min(left_dur);
    left.fade_out_us = 0;
    left.transition_in = if left_dur <= 0 {
        None
    } else {
        original.transition_in.and_then(|tr| {
            let clamped = tr.duration_us.min(left_dur);
            (clamped > 0).then_some(ClipTransition {
                kind: tr.kind,
                duration_us: clamped,
            })
        })
    };

    let mut right = original.clone();
    right.id = Uuid::new_v4();
    right.timeline_start_us = split_time_us;
    right.source_in_us = original.source_in_us
        + (left_dur as f64 * original.effective_speed() as f64).round() as TimeUs;
    right.duration_us = right_dur;
    right.fade_in_us = 0;
    right.fade_out_us = original.fade_out_us.min(right_dur);
    right.transition_in = None;

    let split_local_us = left_dur;
    left.keyframes = ClipKeyframes::default();
    right.keyframes = ClipKeyframes::default();
    for prop in ClipKeyframes::ALL_PROPS {
        let orig_track = original.keyframes.track(prop);
        if orig_track.is_empty() {
            continue;
        }
        let mut left_kfs: Vec<Keyframe> = orig_track
            .iter()
            .copied()
            .filter(|kf| kf.time_us <= split_local_us)
            .collect();
        let mut right_kfs: Vec<Keyframe> = orig_track
            .iter()
            .copied()
            .filter(|kf| kf.time_us >= split_local_us)
            .map(|kf| Keyframe {
                time_us: kf.time_us - split_local_us,
                value: kf.value,
                easing: kf.easing,
            })
            .collect();

        let has_before = orig_track.iter().any(|kf| kf.time_us < split_local_us);
        let has_after = orig_track.iter().any(|kf| kf.time_us > split_local_us);
        if has_before && has_after {
            let val = original.keyframes.evaluate(prop, split_local_us, 0.0);
            let prev_easing = orig_track
                .iter()
                .rev()
                .find(|kf| kf.time_us < split_local_us)
                .map(|kf| kf.easing)
                .unwrap_or(Easing::Linear);
            if !left_kfs
                .iter()
                .any(|kf| (kf.time_us - split_local_us).abs() <= 1)
            {
                left_kfs.push(Keyframe {
                    time_us: split_local_us,
                    value: val,
                    easing: Easing::Linear,
                });
            }
            if !right_kfs.iter().any(|kf| kf.time_us.abs() <= 1) {
                right_kfs.insert(
                    0,
                    Keyframe {
                        time_us: 0,
                        value: val,
                        easing: prev_easing,
                    },
                );
            }
        }
        if left_kfs.is_empty() {
            left_kfs.push(Keyframe {
                time_us: 0,
                value: orig_track[0].value,
                easing: Easing::Linear,
            });
        }
        if right_kfs.is_empty() {
            right_kfs.push(Keyframe {
                time_us: 0,
                value: orig_track.last().unwrap().value,
                easing: Easing::Linear,
            });
        }

        *left.keyframes.track_mut(prop) = left_kfs;
        *right.keyframes.track_mut(prop) = right_kfs;
    }

    let left_id = left.id;
    let right_id = right.id;

    let track = &mut project.tracks[track_idx];
    track.clips[clip_idx] = left;
    track.clips.insert(clip_idx + 1, right);

    Ok((left_id, right_id))
}

pub fn trim_clip_left(
    project: &mut Project,
    clip_id: Uuid,
    new_start_us: TimeUs,
) -> Result<(), CoreError> {
    let (track_idx, clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[track_idx].name.clone(),
        ));
    }

    let is_extensible = project.tracks[track_idx].clips[clip_idx].is_text()
        || project.tracks[track_idx].clips[clip_idx]
            .asset_id()
            .and_then(|aid| project.find_asset(aid))
            .is_some_and(|a| a.kind == MediaKind::Image);

    let clip = &mut project.tracks[track_idx].clips[clip_idx];
    let old_start = clip.timeline_start_us;
    let old_end = clip.timeline_end_us();
    let max_start = old_end.saturating_sub(MIN_CLIP_DURATION_US).max(0);
    let clamped_start = new_start_us.clamp(0, max_start);
    let delta = clamped_start - old_start;
    let spd = clip.effective_speed() as f64;

    // For video/audio media clips, scale delta by clip speed and never trim before source_in_us == 0
    if !is_extensible {
        let src_delta = (delta as f64 * spd).round() as TimeUs;
        if clip.source_in_us + src_delta < 0 {
            let effective_delta = -((clip.source_in_us as f64 / spd).floor() as TimeUs);
            clip.timeline_start_us = (old_start + effective_delta).max(0);
            clip.source_in_us = 0;
        } else {
            clip.timeline_start_us = (old_start + delta).max(0);
            clip.source_in_us = (clip.source_in_us + src_delta).max(0);
        }
    } else {
        clip.timeline_start_us = (old_start + delta).max(0);
    }
    clip.duration_us = (old_end - clip.timeline_start_us).max(MIN_CLIP_DURATION_US);
    let actual_delta = clip.timeline_start_us - old_start;
    if actual_delta != 0 {
        clip.keyframes
            .shift_on_left_trim(actual_delta, clip.duration_us);
    }
    clamp_clip_fades(clip);
    Ok(())
}

pub fn trim_clip_right(
    project: &mut Project,
    clip_id: Uuid,
    new_end_us: TimeUs,
) -> Result<(), CoreError> {
    let (track_idx, clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[track_idx].name.clone(),
        ));
    }

    let max_source_dur = project.tracks[track_idx].clips[clip_idx]
        .asset_id()
        .and_then(|aid| project.find_asset(aid))
        .map(|a| match a.kind {
            MediaKind::Image => TimeUs::MAX / 4,
            _ => a.duration_us,
        });

    let clip = &mut project.tracks[track_idx].clips[clip_idx];
    let spd = clip.effective_speed() as f64;
    let mut new_dur = (new_end_us - clip.timeline_start_us).max(MIN_CLIP_DURATION_US);
    if let Some(max_dur) = max_source_dur {
        let rem_src = (max_dur - clip.source_in_us).max(0);
        let max_allowed = ((rem_src as f64 / spd).floor() as TimeUs).max(MIN_CLIP_DURATION_US);
        new_dur = new_dur.min(max_allowed);
    }

    clip.duration_us = new_dur;
    clamp_clip_fades(clip);
    Ok(())
}

pub fn move_clip(
    project: &mut Project,
    clip_id: Uuid,
    target_track_idx: usize,
    new_start_us: TimeUs,
) -> Result<(), CoreError> {
    let (src_track_idx, src_clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[src_track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[src_track_idx].name.clone(),
        ));
    }
    let target = project
        .tracks
        .get(target_track_idx)
        .ok_or(CoreError::InvalidTrack(target_track_idx))?;
    if target.locked {
        return Err(CoreError::TrackLocked(target.name.clone()));
    }

    let mut clip = project.tracks[src_track_idx].clips[src_clip_idx].clone();
    if !target.accepts_clip(&clip, &project.assets) {
        return Err(CoreError::IncompatibleTrack(target.name.clone()));
    }

    project.tracks[src_track_idx].clips.remove(src_clip_idx);
    clip.timeline_start_us = new_start_us.max(0);
    let target_mut = &mut project.tracks[target_track_idx];
    target_mut.clips.push(clip);
    target_mut.clips.sort_by_key(|c| c.timeline_start_us);
    Ok(())
}

pub fn delete_clip(project: &mut Project, clip_id: Uuid) -> Result<Clip, CoreError> {
    let (track_idx, clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[track_idx].name.clone(),
        ));
    }
    Ok(project.tracks[track_idx].clips.remove(clip_idx))
}

/// Deletes all specified clips on unlocked tracks and closes the resulting gaps on each
/// affected track while preserving downstream overlaps/crossfades.
/// Returns the total number of clips deleted.
pub fn ripple_delete_clips(project: &mut Project, clip_ids: &[Uuid]) -> usize {
    if clip_ids.is_empty() {
        return 0;
    }
    let id_set: HashSet<Uuid> = clip_ids.iter().copied().collect();
    let mut total_deleted = 0usize;

    for track in &mut project.tracks {
        if track.locked {
            continue;
        }
        let mut deleted = Vec::new();
        let mut kept = Vec::new();
        for clip in track.clips.drain(..) {
            if id_set.contains(&clip.id) {
                deleted.push(clip);
            } else {
                kept.push(clip);
            }
        }
        if deleted.is_empty() {
            track.clips = kept;
            continue;
        }
        deleted.sort_by_key(|c| c.timeline_start_us);
        kept.sort_by_key(|c| c.timeline_start_us);
        total_deleted += deleted.len();

        // Merge overlapping or adjacent deleted intervals into sorted disjoint spans.
        let mut deleted_spans: Vec<(TimeUs, TimeUs)> = Vec::new();
        for d in &deleted {
            let start = d.timeline_start_us;
            let end = d.timeline_end_us();
            if let Some(last) = deleted_spans.last_mut() {
                if start <= last.1 {
                    last.1 = last.1.max(end);
                    continue;
                }
            }
            deleted_spans.push((start, end));
        }

        // Collapse spans from rightmost to leftmost so earlier shifts don't invalidate later ones.
        for (d_start, d_end) in deleted_spans.into_iter().rev() {
            let prev_end = kept
                .iter()
                .filter(|k| k.timeline_start_us < d_start)
                .map(|k| k.timeline_end_us())
                .max()
                .unwrap_or(0);
            let eff_start = d_start.max(prev_end);
            let next_start = kept
                .iter()
                .filter(|k| k.timeline_start_us >= d_start)
                .map(|k| k.timeline_start_us)
                .min();
            let eff_end = match next_start {
                Some(ns) => d_end.min(ns),
                None => d_end,
            };
            let shift = (eff_end - eff_start).max(0);
            if shift > 0 {
                for k in &mut kept {
                    if k.timeline_start_us >= d_start {
                        k.timeline_start_us = (k.timeline_start_us - shift).max(0);
                    }
                }
            }
        }

        track.clips = kept;
        sync_track_transitions(track, false);
    }

    total_deleted
}

/// Returns the `(gap_start, gap_end)` interval at `time_us` on `track_idx` if `time_us`
/// falls inside an empty gap bounded on the right by a clip on an unlocked track.
pub fn gap_at(project: &Project, track_idx: usize, time_us: TimeUs) -> Option<(TimeUs, TimeUs)> {
    if time_us < 0 {
        return None;
    }
    let track = project.tracks.get(track_idx)?;
    if track.locked {
        return None;
    }
    if track
        .clips
        .iter()
        .any(|c| c.timeline_start_us <= time_us && time_us < c.timeline_end_us())
    {
        return None;
    }
    let next_start = track
        .clips
        .iter()
        .filter(|c| c.timeline_start_us > time_us)
        .map(|c| c.timeline_start_us)
        .min()?;
    let prev_end = track
        .clips
        .iter()
        .filter(|c| c.timeline_end_us() <= time_us)
        .map(|c| c.timeline_end_us())
        .max()
        .unwrap_or(0);
    if next_start > prev_end {
        Some((prev_end, next_start))
    } else {
        None
    }
}

/// Closes only the gap containing `time_us` on `track_idx`, shifting clips at or after
/// the gap's end left by the gap duration. Returns the shift applied (`0` if no gap).
pub fn close_gap_at(
    project: &mut Project,
    track_idx: usize,
    time_us: TimeUs,
) -> Result<TimeUs, CoreError> {
    let track = project
        .tracks
        .get(track_idx)
        .ok_or(CoreError::InvalidTrack(track_idx))?;
    if track.locked {
        return Err(CoreError::TrackLocked(track.name.clone()));
    }
    if let Some((gap_start, gap_end)) = gap_at(project, track_idx, time_us) {
        let shift = gap_end - gap_start;
        let track = &mut project.tracks[track_idx];
        for c in &mut track.clips {
            if c.timeline_start_us >= gap_end {
                c.timeline_start_us = (c.timeline_start_us - shift).max(0);
            }
        }
        sync_track_transitions(track, false);
        Ok(shift)
    } else {
        Ok(0)
    }
}

/// Trims the start (left edge) of `clip_id` to `playhead_us`.
/// When `ripple` is true, shifts the trimmed clip and following clips on the same track
/// left by the trimmed delta. Returns the delta trimmed (`0` if playhead is out of range).
pub fn trim_clip_start_to_playhead(
    project: &mut Project,
    clip_id: Uuid,
    playhead_us: TimeUs,
    ripple: bool,
) -> Result<TimeUs, CoreError> {
    let (track_idx, clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[track_idx].name.clone(),
        ));
    }
    let old_start = project.tracks[track_idx].clips[clip_idx].timeline_start_us;
    let old_end = project.tracks[track_idx].clips[clip_idx].timeline_end_us();
    if playhead_us <= old_start || playhead_us > old_end - MIN_CLIP_DURATION_US {
        return Ok(0);
    }

    trim_clip_left(project, clip_id, playhead_us)?;

    let new_start = project.tracks[track_idx]
        .clips
        .iter()
        .find(|c| c.id == clip_id)
        .map(|c| c.timeline_start_us)
        .unwrap_or(old_start);
    let delta = new_start - old_start;
    if ripple && delta > 0 {
        for c in &mut project.tracks[track_idx].clips {
            if c.id == clip_id || c.timeline_start_us >= old_start {
                c.timeline_start_us = (c.timeline_start_us - delta).max(0);
            }
        }
    }
    sync_track_transitions(&mut project.tracks[track_idx], false);
    Ok(delta)
}

/// Trims the end (right edge) of `clip_id` to `playhead_us`.
/// When `ripple` is true, shifts following clips on the same track left by the trimmed delta.
/// Returns the delta trimmed (`0` if playhead is out of range).
pub fn trim_clip_end_to_playhead(
    project: &mut Project,
    clip_id: Uuid,
    playhead_us: TimeUs,
    ripple: bool,
) -> Result<TimeUs, CoreError> {
    let (track_idx, clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[track_idx].name.clone(),
        ));
    }
    let old_start = project.tracks[track_idx].clips[clip_idx].timeline_start_us;
    let old_end = project.tracks[track_idx].clips[clip_idx].timeline_end_us();
    if playhead_us < old_start + MIN_CLIP_DURATION_US || playhead_us >= old_end {
        return Ok(0);
    }

    trim_clip_right(project, clip_id, playhead_us)?;

    let new_end = project.tracks[track_idx]
        .clips
        .iter()
        .find(|c| c.id == clip_id)
        .map(|c| c.timeline_end_us())
        .unwrap_or(old_end);
    let delta = old_end - new_end;
    if ripple && delta > 0 {
        let clips = &mut project.tracks[track_idx].clips;
        let max_unshifted_end = clips
            .iter()
            .filter(|c| c.id != clip_id && c.timeline_start_us < new_end)
            .map(|c| c.timeline_end_us())
            .max()
            .unwrap_or(new_end);
        let min_shifted_start = clips
            .iter()
            .filter(|c| c.id != clip_id && c.timeline_start_us >= new_end)
            .map(|c| c.timeline_start_us)
            .min();
        let actual_shift = if let Some(ms) = min_shifted_start {
            delta.min((ms - max_unshifted_end).max(0))
        } else {
            0
        };
        if actual_shift > 0 {
            for c in clips.iter_mut() {
                if c.id != clip_id && c.timeline_start_us >= new_end {
                    c.timeline_start_us = (c.timeline_start_us - actual_shift).max(0);
                }
            }
        }
    }
    sync_track_transitions(&mut project.tracks[track_idx], false);
    Ok(delta)
}

/// Finds the nearest edit point (0, clip start/end across all tracks, or marker)
/// strictly after `playhead_us` when `forward` is true, or strictly before when false.
pub fn adjacent_edit_point(project: &Project, playhead_us: TimeUs, forward: bool) -> Option<TimeUs> {
    let mut best: Option<TimeUs> = None;
    let mut consider = |t: TimeUs| {
        if forward {
            if t > playhead_us && best.is_none_or(|b| t < b) {
                best = Some(t);
            }
        } else if t < playhead_us && best.is_none_or(|b| t > b) {
            best = Some(t);
        }
    };

    consider(0);
    for track in &project.tracks {
        for clip in &track.clips {
            consider(clip.timeline_start_us);
            consider(clip.timeline_end_us());
        }
    }
    for m in &project.markers {
        consider(m.time_us);
    }
    best
}

/// Closes empty horizontal gaps to the left on `track_idx` by shifting clips flush against
/// 0 or the preceding clip's end. Returns the total left shift applied across clips.
pub fn close_gaps_on_track(project: &mut Project, track_idx: usize) -> Result<TimeUs, CoreError> {
    let track = project
        .tracks
        .get_mut(track_idx)
        .ok_or(CoreError::InvalidTrack(track_idx))?;
    if track.locked {
        return Err(CoreError::TrackLocked(track.name.clone()));
    }
    track.clips.sort_by_key(|c| c.timeline_start_us);
    let mut orig_cluster_end: TimeUs = 0;
    let mut shifted_cursor: TimeUs = 0;
    let mut current_delta: TimeUs = 0;
    let mut shifted: TimeUs = 0;
    for clip in &mut track.clips {
        let orig_start = clip.timeline_start_us;
        let orig_end = orig_start + clip.duration_us.max(0);
        if orig_start > orig_cluster_end {
            if orig_start - orig_cluster_end > DIP_CONTIGUOUS_TOLERANCE_US
                && matches!(
                    clip.transition_in,
                    Some(ClipTransition {
                        kind: TransitionKind::DipToBlack,
                        ..
                    })
                )
            {
                clip.fade_in_us = 0;
                clip.transition_in = None;
            }
            current_delta = (orig_start - shifted_cursor).max(0);
            orig_cluster_end = orig_end;
        } else {
            orig_cluster_end = orig_cluster_end.max(orig_end);
        }
        let new_start = orig_start.saturating_sub(current_delta).max(0);
        if new_start < orig_start {
            shifted += orig_start - new_start;
            clip.timeline_start_us = new_start;
        }
        shifted_cursor = shifted_cursor.max(clip.timeline_start_us + clip.duration_us.max(0));
    }
    sync_track_transitions(track, false);
    Ok(shifted)
}

/// Closes gaps on `track_idx` and returns the new `timeline_start_us` of the first clip
/// (in sorted timeline order) that actually shifted left, or `None` if no clip moved.
pub fn close_gaps_and_first_shifted_start(
    project: &mut Project,
    track_idx: usize,
) -> Result<Option<TimeUs>, CoreError> {
    let before: Vec<(Uuid, TimeUs)> = project
        .tracks
        .get(track_idx)
        .ok_or(CoreError::InvalidTrack(track_idx))?
        .clips
        .iter()
        .map(|c| (c.id, c.timeline_start_us))
        .collect();

    let shifted = close_gaps_on_track(project, track_idx)?;
    if shifted == 0 {
        return Ok(None);
    }

    let first_shifted = project.tracks[track_idx].clips.iter().find_map(|clip| {
        before
            .iter()
            .find(|(id, _)| *id == clip.id)
            .and_then(|(_, old_start)| {
                if clip.timeline_start_us < *old_start {
                    Some(clip.timeline_start_us)
                } else {
                    None
                }
            })
    });
    Ok(first_shifted)
}

/// Inserts a new track of `kind` at `index`, automatically assigning the lowest unused
/// name (`Video 1`/`Video 2`..., `Text 1`/`Text 2`..., `Audio 1`/`Audio 2`...). Returns the actual inserted index.
pub fn insert_track_at(project: &mut Project, index: usize, kind: TrackKind) -> usize {
    let prefix = match kind {
        TrackKind::Text => "Text ",
        TrackKind::Video => "Video ",
        TrackKind::Audio => "Audio ",
    };
    let mut n = 1usize;
    let name = loop {
        let candidate = format!("{prefix}{n}");
        if !project.tracks.iter().any(|t| t.name == candidate) {
            break candidate;
        }
        n += 1;
    };
    let insert_idx = index.min(project.tracks.len());
    project.tracks.insert(insert_idx, Track::new(name, kind));
    insert_idx
}

/// Removes track at `track_idx` if unlocked and at least one other track of the same kind remains.
pub fn remove_track(project: &mut Project, track_idx: usize) -> Result<Track, CoreError> {
    let track = project
        .tracks
        .get(track_idx)
        .ok_or(CoreError::InvalidTrack(track_idx))?;
    if track.locked {
        return Err(CoreError::TrackLocked(track.name.clone()));
    }
    let kind = track.kind;
    let same_kind_count = project.tracks.iter().filter(|t| t.kind == kind).count();
    if same_kind_count <= 1 {
        return Err(CoreError::TrackLocked(track.name.clone()));
    }
    Ok(project.tracks.remove(track_idx))
}

/// Removes the given media asset IDs from `project.assets` and strips any timeline
/// clips referencing them. Returns the number of assets removed.
pub fn remove_media_assets(project: &mut Project, asset_ids: &[Uuid]) -> usize {
    if asset_ids.is_empty() {
        return 0;
    }
    let before = project.assets.len();
    project.assets.retain(|a| !asset_ids.contains(&a.id));
    for track in &mut project.tracks {
        track.clips.retain(|c| {
            c.asset_id()
                .map(|id| !asset_ids.contains(&id))
                .unwrap_or(true)
        });
    }
    before.saturating_sub(project.assets.len())
}

/// Detaches the embedded audio of a video clip onto a standalone Audio track,
/// preserving exact timeline alignment, trim offset, duration, volume, and fades.
pub fn detach_clip_audio(project: &mut Project, clip_id: Uuid) -> Result<Uuid, CoreError> {
    let (src_ti, src_ci) = find_clip_indices(project, clip_id)?;
    if project.tracks[src_ti].locked {
        return Err(CoreError::TrackLocked(project.tracks[src_ti].name.clone()));
    }
    if project.tracks[src_ti].kind != TrackKind::Video {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[src_ti].name.clone(),
        ));
    }
    let orig = project.tracks[src_ti].clips[src_ci].clone();
    if orig.audio_detached {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[src_ti].name.clone(),
        ));
    }
    let Some(asset_id) = orig.asset_id() else {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[src_ti].name.clone(),
        ));
    };
    let asset = project
        .find_asset(asset_id)
        .ok_or(CoreError::AssetNotFound(asset_id))?;
    if !asset.has_audio {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[src_ti].name.clone(),
        ));
    }

    let target_ti = project
        .first_track_index(TrackKind::Audio)
        .filter(|&ti| !project.tracks[ti].locked)
        .or_else(|| {
            project
                .tracks
                .iter()
                .position(|t| t.kind == TrackKind::Audio && !t.locked)
        })
        .unwrap_or_else(|| {
            let end_idx = project.tracks.len();
            insert_track_at(project, end_idx, TrackKind::Audio)
        });

    let audio_clip = Clip {
        id: Uuid::new_v4(),
        label: format!("{} (Audio)", orig.label),
        content: ClipContent::Media { asset_id },
        timeline_start_us: orig.timeline_start_us,
        source_in_us: orig.source_in_us,
        duration_us: orig.duration_us,
        volume: orig.volume,
        opacity: 1.0,
        fade_in_us: orig.fade_in_us,
        fade_out_us: orig.fade_out_us,
        transition_in: None,
        audio_detached: false,
        transform: ClipTransform::default(),
        speed: orig.speed,
        audio_denoise: orig.audio_denoise,
        audio_normalize: orig.audio_normalize,
        color_adjust: ColorAdjust::default(),
        blur_kind: BlurKind::None,
        blur_strength: 0.0,
        keyframes: ClipKeyframes {
            volume: orig.keyframes.volume.clone(),
            ..ClipKeyframes::default()
        },
    };
    let audio_clip_id = audio_clip.id;

    project.tracks[src_ti].clips[src_ci].audio_detached = true;
    project.tracks[src_ti].clips[src_ci].keyframes.volume.clear();
    let target_track = &mut project.tracks[target_ti];
    target_track.clips.push(audio_clip);
    target_track.clips.sort_by_key(|c| c.timeline_start_us);

    Ok(audio_clip_id)
}

/// Returns a `(video_clip_id, audio_clip_id)` pair from `selected_ids` if both are on
/// unlocked Video/Audio tracks, the video clip has `audio_detached == true`, and both
/// reference the same media asset with audio.
pub fn find_reattachable_pair(project: &Project, selected_ids: &[Uuid]) -> Option<(Uuid, Uuid)> {
    let mut detached_videos: Vec<(Uuid, Uuid)> = Vec::new();
    let mut audio_clips: Vec<(Uuid, Uuid)> = Vec::new();

    for &id in selected_ids {
        let Some((ti, clip)) = project.find_clip(id) else {
            continue;
        };
        let track = &project.tracks[ti];
        if track.locked {
            continue;
        }
        let Some(asset_id) = clip.asset_id() else {
            continue;
        };
        if !project.find_asset(asset_id).is_some_and(|a| a.has_audio) {
            continue;
        }
        match track.kind {
            TrackKind::Video if clip.audio_detached => detached_videos.push((clip.id, asset_id)),
            TrackKind::Audio => audio_clips.push((clip.id, asset_id)),
            _ => {}
        }
    }

    for (vid, v_asset) in detached_videos {
        if let Some((aid, _)) = audio_clips.iter().find(|(_, a_asset)| *a_asset == v_asset) {
            return Some((vid, *aid));
        }
    }
    None
}

/// Reunites a previously detached standalone Audio clip back into its Video clip,
/// preserving the audio clip's volume/fades and removing the standalone Audio clip.
pub fn reattach_clip_audio(
    project: &mut Project,
    video_clip_id: Uuid,
    audio_clip_id: Uuid,
) -> Result<Uuid, CoreError> {
    let (v_ti, v_ci) = find_clip_indices(project, video_clip_id)?;
    let (a_ti, a_ci) = find_clip_indices(project, audio_clip_id)?;

    if project.tracks[v_ti].locked {
        return Err(CoreError::TrackLocked(project.tracks[v_ti].name.clone()));
    }
    if project.tracks[a_ti].locked {
        return Err(CoreError::TrackLocked(project.tracks[a_ti].name.clone()));
    }
    if project.tracks[v_ti].kind != TrackKind::Video {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[v_ti].name.clone(),
        ));
    }
    if project.tracks[a_ti].kind != TrackKind::Audio {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[a_ti].name.clone(),
        ));
    }

    let v_clip = project.tracks[v_ti].clips[v_ci].clone();
    let a_clip = project.tracks[a_ti].clips[a_ci].clone();

    if !v_clip.audio_detached {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[v_ti].name.clone(),
        ));
    }
    let Some(v_asset_id) = v_clip.asset_id() else {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[v_ti].name.clone(),
        ));
    };
    if a_clip.asset_id() != Some(v_asset_id) {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[a_ti].name.clone(),
        ));
    }
    if !project.find_asset(v_asset_id).is_some_and(|a| a.has_audio) {
        return Err(CoreError::IncompatibleTrack(
            project.tracks[v_ti].name.clone(),
        ));
    }

    {
        let target = &mut project.tracks[v_ti].clips[v_ci];
        target.audio_detached = false;
        target.volume = a_clip.volume;
        target.audio_denoise = a_clip.audio_denoise;
        target.audio_normalize = a_clip.audio_normalize;
        target.fade_in_us = target.fade_in_us.max(a_clip.fade_in_us);
        target.fade_out_us = target.fade_out_us.max(a_clip.fade_out_us);
        target.keyframes.volume = a_clip.keyframes.volume;
        clamp_clip_fades(target);
    }
    project.tracks[a_ti].clips.remove(a_ci);

    Ok(video_clip_id)
}

/// Moves a track from `from_idx` to `to_idx`, preserving all clips and settings.
/// Compositing order follows `project.tracks` (index 0 = top-most).
pub fn move_track(
    project: &mut Project,
    from_idx: usize,
    to_idx: usize,
) -> Result<(), CoreError> {
    if from_idx >= project.tracks.len() {
        return Err(CoreError::InvalidTrack(from_idx));
    }
    if to_idx >= project.tracks.len() {
        return Err(CoreError::InvalidTrack(to_idx));
    }
    if from_idx == to_idx {
        return Ok(());
    }
    let track = project.tracks.remove(from_idx);
    project.tracks.insert(to_idx, track);
    Ok(())
}

impl Project {
    /// Returns a sliced copy of the project trimmed to `[in_us, out_us)`,
    /// adjusting `source_in_us` (scaled by clip speed), `duration_us`, fades,
    /// and shifting `timeline_start_us` so the range starts at `0`.
    pub fn sliced_for_range(&self, in_us: TimeUs, out_us: TimeUs) -> Project {
        let in_us = in_us.max(0);
        let out_us = out_us.max(in_us);
        let mut sliced = Project {
            schema_version: self.schema_version,
            name: self.name.clone(),
            width: self.width,
            height: self.height,
            fps: self.fps,
            assets: self.assets.clone(),
            tracks: Vec::with_capacity(self.tracks.len()),
            range_in_us: None,
            range_out_us: None,
            custom_canvas: self.custom_canvas,
            markers: if out_us > in_us {
                self.markers
                    .iter()
                    .filter(|m| m.time_us >= in_us && m.time_us <= out_us)
                    .map(|m| TimelineMarker {
                        id: m.id,
                        time_us: m.time_us - in_us,
                        label: m.label.clone(),
                        color: m.color,
                    })
                    .collect()
            } else {
                Vec::new()
            },
        };

        for track in &self.tracks {
            let mut new_track = track.clone();
            new_track.clips.clear();
            for clip in &track.clips {
                let clip_end = clip.timeline_end_us();
                let overlap_start = clip.timeline_start_us.max(in_us);
                let overlap_end = clip_end.min(out_us);
                if overlap_end <= overlap_start {
                    continue;
                }
                let trim_left = overlap_start - clip.timeline_start_us;
                let trim_right = clip_end - overlap_end;
                let new_dur = overlap_end - overlap_start;

                let mut c = clip.clone();
                c.timeline_start_us = overlap_start - in_us;
                c.duration_us = new_dur;
                if !c.is_text() {
                    c.source_in_us +=
                        (trim_left as f64 * c.effective_speed() as f64).round() as TimeUs;
                }
                c.fade_in_us = c.fade_in_us.saturating_sub(trim_left).min(new_dur);
                c.fade_out_us = c.fade_out_us.saturating_sub(trim_right).min(new_dur);
                c.transition_in = c.transition_in.and_then(|tr| match tr.kind {
                    TransitionKind::Crossfade => {
                        let rem = tr.duration_us.saturating_sub(trim_left).min(new_dur);
                        (rem > 0).then_some(ClipTransition {
                            kind: TransitionKind::Crossfade,
                            duration_us: rem,
                        })
                    }
                    TransitionKind::DipToBlack => {
                        let half = (tr.duration_us / 2).saturating_sub(trim_left).min(new_dur);
                        (half > 0).then_some(ClipTransition {
                            kind: TransitionKind::DipToBlack,
                            duration_us: half * 2,
                        })
                    }
                });
                if trim_left > 0 || c.duration_us < clip.duration_us {
                    c.keyframes.shift_on_left_trim(trim_left, c.duration_us);
                }
                clamp_clip_fades(&mut c);
                new_track.clips.push(c);
            }
            new_track.clips.sort_by_key(|c| c.timeline_start_us);
            if let Some(first) = new_track.clips.first_mut() {
                if matches!(
                    first.transition_in,
                    Some(ClipTransition {
                        kind: TransitionKind::DipToBlack,
                        ..
                    })
                ) {
                    first.transition_in = None;
                }
            }
            sliced.tracks.push(new_track);
        }

        sliced
    }
}

/// Returns a single-track project containing only `clip_id` shifted to timeline start `0`,
/// with `transition_in` cleared, `hidden`/`muted` forced off, and range/markers cleared.
pub fn project_isolated_clip(project: &Project, clip_id: Uuid) -> Option<Project> {
    let (track_idx, clip) = project.find_clip(clip_id)?;

    let mut single_track = project.tracks[track_idx].clone();
    single_track.clips.clear();
    single_track.hidden = false;
    single_track.muted = false;
    single_track.solo = false;

    let mut isolated = clip.clone();
    isolated.timeline_start_us = 0;
    if matches!(
        isolated.transition_in,
        Some(ClipTransition {
            kind: TransitionKind::DipToBlack,
            ..
        })
    ) {
        isolated.fade_in_us = 0;
    }
    isolated.transition_in = None;
    single_track.clips.push(isolated);

    Some(Project {
        schema_version: project.schema_version,
        name: project.name.clone(),
        width: project.width,
        height: project.height,
        fps: project.fps,
        assets: project.assets.clone(),
        tracks: vec![single_track],
        range_in_us: None,
        range_out_us: None,
        custom_canvas: project.custom_canvas,
        markers: Vec::new(),
    })
}

pub const ADJACENT_TOLERANCE_US: TimeUs = 50_000;

/// Returns the index in `track.clips` of the immediately preceding adjacent or overlapping clip
/// for `clip_id` on the same track, if any.
pub fn find_previous_adjacent_or_overlapping_clip(track: &Track, clip_id: Uuid) -> Option<usize> {
    let target_idx = track.clips.iter().position(|c| c.id == clip_id)?;
    let target = &track.clips[target_idx];
    let mut best: Option<((TimeUs, TimeUs, usize), usize)> = None;

    for (i, cand) in track.clips.iter().enumerate() {
        if i == target_idx {
            continue;
        }
        let cand_end = cand.timeline_end_us();
        let starts_before = cand.timeline_start_us < target.timeline_start_us
            || (cand.timeline_start_us == target.timeline_start_us
                && i < target_idx
                && cand_end < target.timeline_end_us());
        if starts_before
            && cand_end + ADJACENT_TOLERANCE_US >= target.timeline_start_us
            && cand_end <= target.timeline_end_us() + ADJACENT_TOLERANCE_US
        {
            let key = (cand_end, cand.timeline_start_us, i);
            if best.is_none_or(|(best_key, _)| key > best_key) {
                best = Some((key, i));
            }
        }
    }

    best.map(|(_, idx)| idx)
}

pub fn set_clip_transition(
    project: &mut Project,
    clip_id: Uuid,
    transition: Option<ClipTransition>,
) -> Result<(), CoreError> {
    let (track_idx, clip_idx) = find_clip_indices(project, clip_id)?;
    if project.tracks[track_idx].locked {
        return Err(CoreError::TrackLocked(
            project.tracks[track_idx].name.clone(),
        ));
    }

    if project.tracks[track_idx].kind == TrackKind::Text {
        let clip = &mut project.tracks[track_idx].clips[clip_idx];
        if matches!(
            clip.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                ..
            })
        ) {
            clip.fade_in_us = 0;
        }
        clip.transition_in = None;
        return if transition.is_none() {
            Ok(())
        } else {
            Err(CoreError::IncompatibleTrack(
                project.tracks[track_idx].name.clone(),
            ))
        };
    }

    let prev_idx = find_previous_adjacent_or_overlapping_clip(&project.tracks[track_idx], clip_id);
    let Some(a_idx) = prev_idx else {
        if transition.is_none() {
            let clip = &mut project.tracks[track_idx].clips[clip_idx];
            if matches!(
                clip.transition_in,
                Some(ClipTransition {
                    kind: TransitionKind::DipToBlack,
                    ..
                })
            ) {
                clip.fade_in_us = 0;
            }
            clip.transition_in = None;
            return Ok(());
        }
        return Err(CoreError::NoPreviousClip);
    };

    let track = &mut project.tracks[track_idx];
    let old_transition = track.clips[clip_idx].transition_in;
    let a_end = track.clips[a_idx].timeline_end_us();
    let a_dur = track.clips[a_idx].duration_us;
    let b_dur = track.clips[clip_idx].duration_us;

    if matches!(
        old_transition,
        Some(ClipTransition {
            kind: TransitionKind::DipToBlack,
            ..
        })
    ) {
        track.clips[a_idx].fade_out_us = 0;
        track.clips[clip_idx].fade_in_us = 0;
    }

    match transition {
        None => {
            if matches!(
                old_transition,
                Some(ClipTransition {
                    kind: TransitionKind::Crossfade,
                    ..
                })
            ) || track.clips[clip_idx].timeline_start_us < a_end
            {
                track.clips[clip_idx].timeline_start_us = a_end;
            }
            track.clips[clip_idx].transition_in = None;
        }
        Some(ClipTransition {
            kind: TransitionKind::Crossfade,
            duration_us,
        }) => {
            let max_overlap = (a_dur.min(b_dur) / 2).max(0);
            let desired = duration_us.max(0).min(max_overlap);
            if desired <= 0 {
                track.clips[clip_idx].timeline_start_us = a_end;
                track.clips[clip_idx].transition_in = None;
            } else {
                let new_start = (a_end - desired).max(0);
                let actual_overlap = (a_end - new_start).max(0);
                track.clips[a_idx].fade_out_us = 0;
                track.clips[clip_idx].timeline_start_us = new_start;
                track.clips[clip_idx].transition_in = if actual_overlap > 0 {
                    Some(ClipTransition {
                        kind: TransitionKind::Crossfade,
                        duration_us: actual_overlap,
                    })
                } else {
                    None
                };
            }
        }
        Some(ClipTransition {
            kind: TransitionKind::DipToBlack,
            duration_us,
        }) => {
            track.clips[clip_idx].timeline_start_us = a_end;
            let max_dip = a_dur.min(b_dur).max(0);
            let clamped = duration_us.max(0).min(max_dip);
            let half = clamped / 2;
            if half <= 0 {
                track.clips[a_idx].fade_out_us = 0;
                track.clips[clip_idx].fade_in_us = 0;
                track.clips[clip_idx].transition_in = None;
            } else {
                track.clips[a_idx].fade_out_us = half;
                track.clips[clip_idx].fade_in_us = half;
                clamp_clip_fades(&mut track.clips[a_idx]);
                clamp_clip_fades(&mut track.clips[clip_idx]);
                track.clips[clip_idx].transition_in = Some(ClipTransition {
                    kind: TransitionKind::DipToBlack,
                    duration_us: half * 2,
                });
            }
        }
    }

    track.clips.sort_by_key(|c| c.timeline_start_us);
    sync_track_transitions(track, false);
    Ok(())
}

pub const DIP_CONTIGUOUS_TOLERANCE_US: TimeUs = 10_000; // 10ms

/// Synchronizes transitions for clips on a Video or Audio track.
/// - Clip 0 always has `transition_in = None`.
/// - If `curr` partially overlaps `prev` (`prev.start < curr.start < prev.end < curr.end`):
///   - When `auto_create_crossfade` is `true`, sets `curr.transition_in = Some(Crossfade { duration_us: overlap })`
///     (clearing old `DipToBlack` fades on `prev`/`curr` if switching from `DipToBlack`).
///   - When `auto_create_crossfade` is `false`, updates an existing `Crossfade` duration to `overlap`,
///     clears `DipToBlack` (and its fades), and leaves `None` untouched.
/// - Otherwise clears `Crossfade` to `None`, and clears `DipToBlack` if the gap/mismatch exceeds
///   `DIP_CONTIGUOUS_TOLERANCE_US`.
pub fn sync_track_transitions(track: &mut Track, auto_create_crossfade: bool) {
    if !matches!(track.kind, TrackKind::Video | TrackKind::Audio) {
        for clip in &mut track.clips {
            if matches!(
                clip.transition_in,
                Some(ClipTransition {
                    kind: TransitionKind::DipToBlack,
                    ..
                })
            ) {
                clip.fade_in_us = 0;
            }
            clip.transition_in = None;
        }
        return;
    }
    track.clips.sort_by_key(|c| c.timeline_start_us);
    if track.clips.is_empty() {
        return;
    }
    if matches!(
        track.clips[0].transition_in,
        Some(ClipTransition {
            kind: TransitionKind::DipToBlack,
            ..
        })
    ) {
        track.clips[0].fade_in_us = 0;
    }
    track.clips[0].transition_in = None;

    let mut max_end_idx: usize = 0;
    let mut max_end_us: TimeUs = track.clips[0].timeline_end_us();

    for i in 1..track.clips.len() {
        let prev_idx = max_end_idx;
        let prev_start = track.clips[prev_idx].timeline_start_us;
        let prev_end = max_end_us;
        let curr_start = track.clips[i].timeline_start_us;
        let curr_end = track.clips[i].timeline_end_us();

        let partial_overlap =
            prev_start < curr_start && curr_start < prev_end && curr_end > prev_end;
        let equal_start_overlap =
            prev_start == curr_start && curr_start < prev_end && curr_end > prev_end;

        if partial_overlap || equal_start_overlap {
            let overlap = prev_end - curr_start;
            if auto_create_crossfade {
                if let Some(ClipTransition {
                    kind: TransitionKind::DipToBlack,
                    duration_us,
                }) = track.clips[i].transition_in
                {
                    let half = duration_us / 2;
                    if track.clips[prev_idx].fade_out_us == half {
                        track.clips[prev_idx].fade_out_us = 0;
                    }
                    track.clips[i].fade_in_us = 0;
                }
                track.clips[i].transition_in = Some(ClipTransition {
                    kind: TransitionKind::Crossfade,
                    duration_us: overlap,
                });
            } else {
                match track.clips[i].transition_in {
                    Some(ClipTransition {
                        kind: TransitionKind::Crossfade,
                        ..
                    }) => {
                        track.clips[i].transition_in = Some(ClipTransition {
                            kind: TransitionKind::Crossfade,
                            duration_us: overlap,
                        });
                    }
                    Some(ClipTransition {
                        kind: TransitionKind::DipToBlack,
                        duration_us,
                    }) => {
                        let half = duration_us / 2;
                        if track.clips[prev_idx].fade_out_us == half {
                            track.clips[prev_idx].fade_out_us = 0;
                        }
                        track.clips[i].fade_in_us = 0;
                        track.clips[i].transition_in = None;
                    }
                    None => {}
                }
            }
        } else {
            match track.clips[i].transition_in {
                Some(ClipTransition {
                    kind: TransitionKind::Crossfade,
                    ..
                }) => {
                    track.clips[i].transition_in = None;
                }
                Some(ClipTransition {
                    kind: TransitionKind::DipToBlack,
                    duration_us,
                }) if (curr_start - prev_end).abs() > DIP_CONTIGUOUS_TOLERANCE_US => {
                    let half = duration_us / 2;
                    if track.clips[prev_idx].fade_out_us == half {
                        track.clips[prev_idx].fade_out_us = 0;
                    }
                    track.clips[i].fade_in_us = 0;
                    track.clips[i].transition_in = None;
                }
                Some(ClipTransition {
                    kind: TransitionKind::DipToBlack,
                    ..
                })
                | None => {}
            }
        }

        if curr_end > max_end_us {
            max_end_us = curr_end;
            max_end_idx = i;
        }
    }
}

/// Synchronizes automatic Crossfade transitions for partially overlapping clips
/// on a Video or Audio track (Sony VEGAS Pro style).
pub fn sync_track_auto_crossfades(track: &mut Track) {
    sync_track_transitions(track, true);
}

/// Convenience wrapper that runs `sync_track_transitions` on `track_idx` if it exists
/// and is not locked.
pub fn sync_transitions_on_track(
    project: &mut Project,
    track_idx: usize,
    auto_create_crossfade: bool,
) {
    if let Some(track) = project.tracks.get_mut(track_idx) {
        if !track.locked {
            sync_track_transitions(track, auto_create_crossfade);
        }
    }
}

/// Convenience wrapper that runs `sync_track_auto_crossfades` on `track_idx` if it exists
/// and is not locked.
pub fn sync_auto_crossfades_on_track(project: &mut Project, track_idx: usize) {
    sync_transitions_on_track(project, track_idx, true);
}

/// Returns active visual clips (Video & Text) ordered bottom-to-top for compositing
/// (e.g., V1 first, then V2, then T1 on top).
pub fn active_visual_clips_at(project: &Project, time_us: TimeUs) -> Vec<ActiveVisualClip> {
    let mut result = Vec::new();
    // Iterate tracks in reverse because track 0 is top-most (T1), last video track is bottom (V1)
    for (ti, track) in project.tracks.iter().enumerate().rev() {
        if !project.is_track_visually_active(ti) {
            continue;
        }
        let mut active: Vec<&Clip> = track
            .clips
            .iter()
            .filter(|clip| clip.contains_time(time_us))
            .collect();
        active.sort_by_key(|clip| clip.timeline_start_us);
        for clip in active {
            let eff = clip.effective_opacity_at(time_us);
            result.push(ActiveVisualClip {
                track_index: ti,
                track_kind: track.kind,
                clip: clip.clone(),
                effective_opacity: eff,
            });
        }
    }
    result
}

fn find_clip_indices(project: &Project, clip_id: Uuid) -> Result<(usize, usize), CoreError> {
    for (ti, track) in project.tracks.iter().enumerate() {
        if let Some(ci) = track.clips.iter().position(|c| c.id == clip_id) {
            return Ok((ti, ci));
        }
    }
    Err(CoreError::ClipNotFound(clip_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_asset(name: &str, dur_secs: f64) -> MediaAsset {
        MediaAsset {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path: PathBuf::from(format!("{name}.mkv")),
            kind: MediaKind::Video,
            duration_us: secs_to_us(dur_secs),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        }
    }

    #[test]
    fn test_join_and_split_clips() {
        let mut project = Project::new_default("Test");
        let a1 = sample_asset("clip1", 10.0);
        let a2 = sample_asset("clip2", 5.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        let c2 = append_media_clip(&mut project, v1, a2_id).unwrap();

        // Clips should be joined end-to-end (0..10s, 10..15s)
        assert_eq!(project.find_clip(c2).unwrap().1.timeline_start_us, secs_to_us(10.0));
        assert_eq!(project.total_duration_us(), secs_to_us(15.0));

        // Split clip 1 at 4.0s
        let (left_id, right_id) = split_clip_at(&mut project, c1, secs_to_us(4.0)).unwrap();
        let left = project.find_clip(left_id).unwrap().1;
        let right = project.find_clip(right_id).unwrap().1;

        assert_eq!(left.duration_us, secs_to_us(4.0));
        assert_eq!(left.source_in_us, 0);
        assert_eq!(right.timeline_start_us, secs_to_us(4.0));
        assert_eq!(right.source_in_us, secs_to_us(4.0));
        assert_eq!(right.duration_us, secs_to_us(6.0));
    }

    #[test]
    fn test_sliced_for_range_trims_and_shifts_clips() {
        let mut project = Project::new_default("RangeTest");
        let a1 = sample_asset("clip1", 20.0);
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        // Clip 1: 0..10s at speed 2x with 1.5s fade-in and 2s fade-out
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.duration_us = secs_to_us(10.0);
            clip.speed = 2.0;
            clip.fade_in_us = secs_to_us(1.5);
            clip.fade_out_us = secs_to_us(2.0);
        }
        // Clip 2: 10..15s (outside range 1..9s)
        let c2 = add_media_clip_to_track(&mut project, v1, a1_id, secs_to_us(10.0)).unwrap();
        project.find_clip_mut(c2).unwrap().1.duration_us = secs_to_us(5.0);

        let sliced = project.sliced_for_range(secs_to_us(1.0), secs_to_us(9.0));
        assert!(sliced.range_in_us.is_none());
        assert!(sliced.range_out_us.is_none());
        assert_eq!(sliced.tracks[v1].clips.len(), 1);
        let sc = &sliced.tracks[v1].clips[0];
        assert_eq!(sc.timeline_start_us, 0);
        assert_eq!(sc.duration_us, secs_to_us(8.0));
        assert_eq!(sc.source_in_us, secs_to_us(2.0)); // 1s trimmed left * 2.0 speed
        assert_eq!(sc.fade_in_us, secs_to_us(0.5)); // 1.5s - 1s
        assert_eq!(sc.fade_out_us, secs_to_us(1.0)); // 2.0s - 1s
    }

    #[test]
    fn test_split_and_trim_with_clip_speed() {
        let mut project = Project::new_default("SpeedTest");
        let a1 = sample_asset("src10", 10.0);
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.speed = 2.0;
            clip.duration_us = secs_to_us(5.0); // 10s source at 2x = 5s timeline
        }

        // source_time_at scales by speed
        assert_eq!(
            project.find_clip(c1).unwrap().1.source_time_at(secs_to_us(1.5)),
            secs_to_us(3.0)
        );

        // split at 2.0s timeline -> right source_in_us = 4.0s
        let (left_id, right_id) = split_clip_at(&mut project, c1, secs_to_us(2.0)).unwrap();
        assert_eq!(
            project.find_clip(right_id).unwrap().1.source_in_us,
            secs_to_us(4.0)
        );

        // trim_clip_left on right clip by +0.5s timeline -> source_in_us = 5.0s
        trim_clip_left(&mut project, right_id, secs_to_us(2.5)).unwrap();
        assert_eq!(
            project.find_clip(right_id).unwrap().1.source_in_us,
            secs_to_us(5.0)
        );

        // trim_clip_right cannot exceed remaining source / speed = (10 - 5) / 2 = 2.5s
        trim_clip_right(&mut project, right_id, secs_to_us(10.0)).unwrap();
        assert_eq!(
            project.find_clip(right_id).unwrap().1.duration_us,
            secs_to_us(2.5)
        );

        // trim_clip_left on left clip past 0 clamps source_in_us to 0
        trim_clip_left(&mut project, left_id, 0).unwrap();
        assert_eq!(project.find_clip(left_id).unwrap().1.source_in_us, 0);
    }

    #[test]
    fn test_fade_in_and_fade_out_opacity() {
        let style = TextStyle::title_center("Hola Yui");
        let mut clip = Clip::new_text("Title", style, secs_to_us(2.0), secs_to_us(6.0));
        clip.fade_in_us = secs_to_us(2.0);
        clip.fade_out_us = secs_to_us(2.0);
        clip.opacity = 1.0;

        // At start (2.0s) -> 0.0
        assert!((clip.effective_opacity_at(secs_to_us(2.0)) - 0.0).abs() < 0.01);
        // Quarter through fade-in (2.5s, t=0.25) -> Smooth Cubic 0.15625
        assert!((clip.effective_opacity_at(secs_to_us(2.5)) - 0.15625).abs() < 0.005);
        // Halfway through fade-in (3.0s, t=0.5) -> 0.5
        assert!((clip.effective_opacity_at(secs_to_us(3.0)) - 0.5).abs() < 0.01);
        // Three-quarters through fade-in (3.5s, t=0.75) -> Smooth Cubic 0.84375
        assert!((clip.effective_opacity_at(secs_to_us(3.5)) - 0.84375).abs() < 0.005);
        // Middle (5.0s) -> 1.0
        assert!((clip.effective_opacity_at(secs_to_us(5.0)) - 1.0).abs() < 0.01);
        // Halfway through fade-out (7.0s) -> 0.5
        assert!((clip.effective_opacity_at(secs_to_us(7.0)) - 0.5).abs() < 0.01);

        // VEGAS audio fade curve (equal-power quarter-sine)
        assert!((Clip::vegas_audio_fade_curve(0.0) - 0.0).abs() < 0.001);
        assert!((Clip::vegas_audio_fade_curve(0.5) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.005);
        assert!((Clip::vegas_audio_fade_curve(1.0) - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_trim_and_snap() {
        let mut project = Project::new_default("Test");
        let a1 = sample_asset("clip1", 10.0);
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = add_media_clip_to_track(&mut project, v1, a1_id, secs_to_us(1.0)).unwrap();

        trim_clip_left(&mut project, c1, secs_to_us(3.0)).unwrap();
        let clip = project.find_clip(c1).unwrap().1;
        assert_eq!(clip.timeline_start_us, secs_to_us(3.0));
        assert_eq!(clip.source_in_us, secs_to_us(2.0));
        assert_eq!(clip.duration_us, secs_to_us(8.0));

        // Snap near playhead at 5.0s
        let (snapped, guide) = snap_time(&project, secs_to_us(4.92), None, secs_to_us(5.0), secs_to_us(0.15));
        assert_eq!(snapped, secs_to_us(5.0));
        assert_eq!(guide, Some(secs_to_us(5.0)));
    }

    #[test]
    fn test_format_unix_date_short() {
        assert_eq!(format_unix_date_short(0), "1970-01-01");
        assert_eq!(format_unix_date_short(1_735_689_600), "2025-01-01");
    }

    #[test]
    fn test_snap_playhead_to_clip_edges() {
        let mut project = Project::new_default("PlayheadSnap");
        let a1 = sample_asset("clip1", 4.0);
        let a1_id = a1.id;
        project.assets.push(a1);
        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        add_media_clip_to_track(&mut project, v1, a1_id, secs_to_us(2.0)).unwrap();

        // Near 0
        let (s0, g0) = snap_playhead_time(&project, secs_to_us(0.08), secs_to_us(0.15));
        assert_eq!(s0, 0);
        assert_eq!(g0, Some(0));

        // Near clip start (2.0s)
        let (s1, g1) = snap_playhead_time(&project, secs_to_us(1.92), secs_to_us(0.15));
        assert_eq!(s1, secs_to_us(2.0));
        assert_eq!(g1, Some(secs_to_us(2.0)));

        // Near clip end (6.0s)
        let (s2, g2) = snap_playhead_time(&project, secs_to_us(6.09), secs_to_us(0.15));
        assert_eq!(s2, secs_to_us(6.0));
        assert_eq!(g2, Some(secs_to_us(6.0)));

        // Outside threshold
        let (s3, g3) = snap_playhead_time(&project, secs_to_us(3.5), secs_to_us(0.15));
        assert_eq!(s3, secs_to_us(3.5));
        assert_eq!(g3, None);
    }

    #[test]
    fn test_close_gaps_on_track() {
        let mut project = Project::new_default("CloseGaps");
        let a1 = sample_asset("clip1", 4.0);
        let a2 = sample_asset("clip2", 3.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = add_media_clip_to_track(&mut project, v1, a1_id, secs_to_us(4.0)).unwrap();
        let c2 = add_media_clip_to_track(&mut project, v1, a2_id, secs_to_us(11.0)).unwrap();

        let shifted = close_gaps_on_track(&mut project, v1).unwrap();
        assert!(shifted > 0);
        assert_eq!(project.find_clip(c1).unwrap().1.timeline_start_us, 0);
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(4.0)
        );
    }

    #[test]
    fn test_insert_track_above_and_below() {
        let mut project = Project::new_default("Tracks");
        let names: Vec<_> = project.tracks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["Text 1", "Video 1", "Audio 1"]);

        // Insert Video above Video 1 (index 1) -> Video 2 at index 1
        let idx_v2 = insert_track_at(&mut project, 1, TrackKind::Video);
        assert_eq!(idx_v2, 1);
        assert_eq!(project.tracks[1].name, "Video 2");

        // Insert Text above Texto 1 (index 0) -> Texto 2 at index 0
        let idx_t2 = insert_track_at(&mut project, 0, TrackKind::Text);
        assert_eq!(idx_t2, 0);
        assert_eq!(project.tracks[0].name, "Text 2");

        // Insert Audio below Audio 1 (at end) -> Audio 2 at end
        let end_idx = project.tracks.len();
        let idx_a2 = insert_track_at(&mut project, end_idx, TrackKind::Audio);
        assert_eq!(project.tracks[idx_a2].name, "Audio 2");
    }

    #[test]
    fn test_remove_media_assets() {
        let mut project = Project::new_default("RemoveMedia");
        let a1 = sample_asset("clip1", 3.0);
        let a2 = sample_asset("clip2", 5.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = append_media_clip(&mut project, v1, a1_id).unwrap();
        let c2 = append_media_clip(&mut project, v1, a2_id).unwrap();

        let removed = remove_media_assets(&mut project, &[a1_id]);
        assert_eq!(removed, 1);
        assert_eq!(project.assets.len(), 1);
        assert_eq!(project.assets[0].id, a2_id);
        assert!(project.find_clip(c1).is_none());
        assert!(project.find_clip(c2).is_some());
    }

    #[test]
    fn test_detach_clip_audio() {
        let mut project = Project::new_default("DetachAudio");
        let a1 = sample_asset("clip1", 8.0);
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = add_media_clip_to_track(&mut project, v1, a1_id, secs_to_us(2.0)).unwrap();
        {
            let (_, clip) = project.find_clip_mut(c1).unwrap();
            clip.source_in_us = secs_to_us(1.0);
            clip.duration_us = secs_to_us(5.0);
            clip.volume = 0.75;
            clip.fade_in_us = secs_to_us(0.5);
            clip.fade_out_us = secs_to_us(1.0);
        }

        let a_clip_id = detach_clip_audio(&mut project, c1).unwrap();
        let (_, v_clip) = project.find_clip(c1).unwrap();
        assert!(v_clip.audio_detached);

        let (ati, a_clip) = project.find_clip(a_clip_id).unwrap();
        assert_eq!(project.tracks[ati].kind, TrackKind::Audio);
        assert_eq!(a_clip.timeline_start_us, secs_to_us(2.0));
        assert_eq!(a_clip.source_in_us, secs_to_us(1.0));
        assert_eq!(a_clip.duration_us, secs_to_us(5.0));
        assert!((a_clip.volume - 0.75).abs() < 0.001);
        assert_eq!(a_clip.fade_in_us, secs_to_us(0.5));
        assert_eq!(a_clip.fade_out_us, secs_to_us(1.0));

        // Second detach should fail cleanly
        assert!(detach_clip_audio(&mut project, c1).is_err());
    }

    #[test]
    fn test_reattach_clip_audio() {
        let mut project = Project::new_default("ReattachAudio");
        let a1 = sample_asset("clip1", 8.0);
        let a1_id = a1.id;
        project.assets.push(a1);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = add_media_clip_to_track(&mut project, v1, a1_id, secs_to_us(1.0)).unwrap();
        let a_clip_id = detach_clip_audio(&mut project, c1).unwrap();

        // Adjust standalone audio volume & fade before reattaching
        {
            let (_, a_clip) = project.find_clip_mut(a_clip_id).unwrap();
            a_clip.volume = 0.45;
            a_clip.fade_in_us = secs_to_us(0.75);
        }

        // Pair detection works in either selection order
        assert_eq!(find_reattachable_pair(&project, &[c1, a_clip_id]), Some((c1, a_clip_id)));
        assert_eq!(find_reattachable_pair(&project, &[a_clip_id, c1]), Some((c1, a_clip_id)));
        assert_eq!(find_reattachable_pair(&project, &[c1]), None);

        // Reattach restores audio on video clip and removes standalone audio clip
        assert_eq!(reattach_clip_audio(&mut project, c1, a_clip_id).unwrap(), c1);
        let (_, v_clip) = project.find_clip(c1).unwrap();
        assert!(!v_clip.audio_detached);
        assert!((v_clip.volume - 0.45).abs() < 0.001);
        assert_eq!(v_clip.fade_in_us, secs_to_us(0.75));
        assert!(project.find_clip(a_clip_id).is_none());
    }

    #[test]
    fn test_primary_video_specs() {
        let mut project = Project::new_default("Specs");
        assert_eq!(project.primary_video_specs(), None);

        let mut lib_only = sample_asset("lib_video", 5.0);
        lib_only.width = 1280;
        lib_only.height = 720;
        lib_only.fps = 24.0;
        project.assets.push(lib_only);
        assert_eq!(project.primary_video_specs(), Some((1280, 720, 24.0)));

        let mut clip_later = sample_asset("later", 5.0);
        clip_later.width = 3840;
        clip_later.height = 2160;
        clip_later.fps = 120.0;
        let later_id = clip_later.id;
        project.assets.push(clip_later);

        let mut clip_first = sample_asset("first", 5.0);
        clip_first.width = 1365;
        clip_first.height = 767;
        clip_first.fps = 59.94;
        let first_id = clip_first.id;
        project.assets.push(clip_first);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        add_media_clip_to_track(&mut project, v1, later_id, secs_to_us(5.0)).unwrap();
        add_media_clip_to_track(&mut project, v1, first_id, secs_to_us(0.0)).unwrap();

        let (w, h, fps) = project.primary_video_specs().unwrap();
        assert_eq!((w, h), (1364, 766));
        assert!((fps - 59.94).abs() < 0.001);
    }

    #[test]
    fn test_move_track() {
        let mut project = Project::new_default("MoveTrack");
        let names = |p: &Project| p.tracks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&project), vec!["Text 1", "Video 1", "Audio 1"]);

        // Move top track down to bottom
        move_track(&mut project, 0, 2).unwrap();
        assert_eq!(names(&project), vec!["Video 1", "Audio 1", "Text 1"]);

        // Move bottom track back up to top
        move_track(&mut project, 2, 0).unwrap();
        assert_eq!(names(&project), vec!["Text 1", "Video 1", "Audio 1"]);

        // Moving to same index is a no-op
        move_track(&mut project, 1, 1).unwrap();
        assert_eq!(names(&project), vec!["Text 1", "Video 1", "Audio 1"]);

        // Out-of-bounds indices return InvalidTrack
        assert!(matches!(
            move_track(&mut project, 3, 0),
            Err(CoreError::InvalidTrack(3))
        ));
        assert!(matches!(
            move_track(&mut project, 0, 99),
            Err(CoreError::InvalidTrack(99))
        ));
    }

    #[test]
    fn test_close_gaps_and_first_shifted_start() {
        let mut project = Project::new_default("CloseGapsFocus");
        let a1 = sample_asset("clip1", 4.0);
        let a2 = sample_asset("clip2", 6.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);
        let v1 = project.first_track_index(TrackKind::Video).unwrap();

        // Single clip at 5s shifted to 0s -> returns Some(0)
        let c1 = add_media_clip_to_track(&mut project, v1, a1_id, secs_to_us(5.0)).unwrap();
        assert_eq!(close_gaps_and_first_shifted_start(&mut project, v1).unwrap(), Some(0));
        assert_eq!(project.find_clip(c1).unwrap().1.timeline_start_us, 0);

        // Already flush -> returns None
        assert_eq!(close_gaps_and_first_shifted_start(&mut project, v1).unwrap(), None);

        // Clips [0..4s] and [9..15s] -> second clip shifts to 4s -> returns Some(4s)
        let c2 = add_media_clip_to_track(&mut project, v1, a2_id, secs_to_us(9.0)).unwrap();
        assert_eq!(
            close_gaps_and_first_shifted_start(&mut project, v1).unwrap(),
            Some(secs_to_us(4.0))
        );
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(4.0)
        );
    }

    #[test]
    fn test_snap_to_markers() {
        let mut project = Project::new_default("MarkerSnap");
        let m1 = add_marker(&mut project, secs_to_us(5.0), "M1");
        let m2 = add_marker(&mut project, secs_to_us(2.0), "M2");

        // Sorted by time_us
        assert_eq!(project.markers[0].id, m2);
        assert_eq!(project.markers[1].id, m1);

        let (snapped_clip, guide_clip) =
            snap_time(&project, secs_to_us(4.92), None, 0, secs_to_us(0.15));
        assert_eq!(snapped_clip, secs_to_us(5.0));
        assert_eq!(guide_clip, Some(secs_to_us(5.0)));

        let (snapped_ph, guide_ph) =
            snap_playhead_time(&project, secs_to_us(2.08), secs_to_us(0.15));
        assert_eq!(snapped_ph, secs_to_us(2.0));
        assert_eq!(guide_ph, Some(secs_to_us(2.0)));

        let removed = remove_marker(&mut project, m2);
        assert!(removed.is_some());
        assert_eq!(project.markers.len(), 1);
        let (no_snap, no_guide) =
            snap_playhead_time(&project, secs_to_us(2.08), secs_to_us(0.15));
        assert_eq!(no_snap, secs_to_us(2.08));
        assert_eq!(no_guide, None);
    }

    #[test]
    fn test_set_clip_transition_crossfade_overlap_and_remove() {
        let mut project = Project::new_default("CrossfadeTest");
        let a1 = sample_asset("clipA", 4.0);
        let a2 = sample_asset("clipB", 4.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c_a = add_media_clip_to_track(&mut project, v1, a1_id, 0).unwrap();
        let c_b = add_media_clip_to_track(&mut project, v1, a2_id, secs_to_us(4.0)).unwrap();

        // First clip has no previous clip
        assert!(matches!(
            set_clip_transition(
                &mut project,
                c_a,
                Some(ClipTransition {
                    kind: TransitionKind::Crossfade,
                    duration_us: secs_to_us(1.0),
                }),
            ),
            Err(CoreError::NoPreviousClip)
        ));

        // Locked track returns TrackLocked
        project.tracks[v1].locked = true;
        assert!(matches!(
            set_clip_transition(
                &mut project,
                c_b,
                Some(ClipTransition {
                    kind: TransitionKind::Crossfade,
                    duration_us: secs_to_us(1.0),
                }),
            ),
            Err(CoreError::TrackLocked(_))
        ));
        project.tracks[v1].locked = false;

        // Crossfade 1.0s overlaps B back to 3.0s
        set_clip_transition(
            &mut project,
            c_b,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(1.0),
            }),
        )
        .unwrap();
        let clip_a = project.find_clip(c_a).unwrap().1;
        let clip_b = project.find_clip(c_b).unwrap().1;
        assert_eq!(clip_a.fade_out_us, 0);
        assert_eq!(clip_b.timeline_start_us, secs_to_us(3.0));
        assert_eq!(
            clip_b.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(1.0),
            })
        );

        let active = active_visual_clips_at(&project, secs_to_us(3.5));
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].clip.id, c_a);
        assert!((active[0].effective_opacity - 1.0).abs() < 0.001);
        assert_eq!(active[1].clip.id, c_b);
        assert!((active[1].effective_opacity - 0.5).abs() < 0.001);

        // Crossfade 5.0s clamps to min(4s, 4s) / 2 = 2.0s -> B starts at 2.0s
        set_clip_transition(
            &mut project,
            c_b,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(5.0),
            }),
        )
        .unwrap();
        let clip_b = project.find_clip(c_b).unwrap().1;
        assert_eq!(clip_b.timeline_start_us, secs_to_us(2.0));
        assert_eq!(
            clip_b.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(2.0),
            })
        );

        // Remove restores B to 4.0s and clears transition_in
        set_clip_transition(&mut project, c_b, None).unwrap();
        let clip_b = project.find_clip(c_b).unwrap().1;
        assert_eq!(clip_b.timeline_start_us, secs_to_us(4.0));
        assert_eq!(clip_b.transition_in, None);
    }

    #[test]
    fn test_set_clip_transition_dip_to_black() {
        let mut project = Project::new_default("DipTest");
        let a1 = sample_asset("clipA", 4.0);
        let a2 = sample_asset("clipB", 4.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c_a = add_media_clip_to_track(&mut project, v1, a1_id, 0).unwrap();
        let c_b = add_media_clip_to_track(&mut project, v1, a2_id, secs_to_us(4.0)).unwrap();

        // Start with a Crossfade 1.0s
        set_clip_transition(
            &mut project,
            c_b,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(1.0),
            }),
        )
        .unwrap();
        assert_eq!(project.find_clip(c_b).unwrap().1.timeline_start_us, secs_to_us(3.0));

        // Switch to DipToBlack 1.0s -> restores B to 4.0s and sets 0.5s fade_out/fade_in
        set_clip_transition(
            &mut project,
            c_b,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(1.0),
            }),
        )
        .unwrap();
        let clip_a = project.find_clip(c_a).unwrap().1;
        let clip_b = project.find_clip(c_b).unwrap().1;
        assert_eq!(clip_b.timeline_start_us, secs_to_us(4.0));
        assert_eq!(clip_a.fade_out_us, secs_to_us(0.5));
        assert_eq!(clip_b.fade_in_us, secs_to_us(0.5));
        assert_eq!(
            clip_b.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(1.0),
            })
        );

        // Remove clears both fades to 0 and transition_in to None
        set_clip_transition(&mut project, c_b, None).unwrap();
        let clip_a = project.find_clip(c_a).unwrap().1;
        let clip_b = project.find_clip(c_b).unwrap().1;
        assert_eq!(clip_a.fade_out_us, 0);
        assert_eq!(clip_b.fade_in_us, 0);
        assert_eq!(clip_b.transition_in, None);
    }

    #[test]
    fn test_sync_track_auto_crossfades() {
        let mut project = Project::new_default("AutoCrossfadeTest");
        // Asset A has 6s source so trim_clip_right can extend past 4s
        let a1 = sample_asset("clipA", 6.0);
        let a2 = sample_asset("clipB", 4.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c_a = add_media_clip_to_track(&mut project, v1, a1_id, 0).unwrap();
        project.find_clip_mut(c_a).unwrap().1.duration_us = secs_to_us(4.0);
        let c_b = add_media_clip_to_track(&mut project, v1, a2_id, secs_to_us(4.0)).unwrap();

        // Move B to 3.2s -> Crossfade(800_000), A.transition_in == None
        move_clip(&mut project, c_b, v1, secs_to_us(3.2)).unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(project.find_clip(c_a).unwrap().1.transition_in, None);
        assert_eq!(
            project.find_clip(c_b).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: 800_000,
            })
        );

        // Move B deeper to 2.5s -> duration_us == 1_500_000
        move_clip(&mut project, c_b, v1, secs_to_us(2.5)).unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(
            project.find_clip(c_b).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: 1_500_000,
            })
        );

        // Move B outward to 3.7s -> duration_us == 300_000
        move_clip(&mut project, c_b, v1, secs_to_us(3.7)).unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(
            project.find_clip(c_b).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: 300_000,
            })
        );

        // Separate B to 4.5s -> transition_in cleared to None
        move_clip(&mut project, c_b, v1, secs_to_us(4.5)).unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(project.find_clip(c_b).unwrap().1.transition_in, None);

        // Restore adjacency (B at 4.0s), set DipToBlack(1.0s), sync -> preserved
        move_clip(&mut project, c_b, v1, secs_to_us(4.0)).unwrap();
        set_clip_transition(
            &mut project,
            c_b,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(1.0),
            }),
        )
        .unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(
            project.find_clip(c_b).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: 1_000_000,
            })
        );

        // Move B to 4.05s (gap 50ms > 10ms) + sync -> DipToBlack cleared to None
        move_clip(&mut project, c_b, v1, secs_to_us(4.05)).unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(project.find_clip(c_b).unwrap().1.transition_in, None);

        // trim_clip_right on A into B + sync creates exact Crossfade
        trim_clip_right(&mut project, c_a, secs_to_us(4.55)).unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(
            project.find_clip(c_b).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: 500_000,
            })
        );

        // trim_clip_left on B back out clears Crossfade
        trim_clip_left(&mut project, c_b, secs_to_us(4.6)).unwrap();
        sync_track_auto_crossfades(&mut project.tracks[v1]);
        assert_eq!(project.find_clip(c_b).unwrap().1.transition_in, None);

        // TrackKind::Text is unaffected by sync_track_auto_crossfades
        let t1 = project.first_track_index(TrackKind::Text).unwrap();
        let tc1 = add_text_clip_to_track(
            &mut project,
            t1,
            "T1",
            TextStyle::title_center("One"),
            0,
            secs_to_us(4.0),
        )
        .unwrap();
        let tc2 = add_text_clip_to_track(
            &mut project,
            t1,
            "T2",
            TextStyle::title_center("Two"),
            secs_to_us(2.0),
            secs_to_us(4.0),
        )
        .unwrap();
        sync_track_auto_crossfades(&mut project.tracks[t1]);
        assert_eq!(project.find_clip(tc1).unwrap().1.transition_in, None);
        assert_eq!(project.find_clip(tc2).unwrap().1.transition_in, None);
    }

    #[test]
    fn test_sync_track_transitions_prunes_when_auto_crossfade_off() {
        let mut project = Project::new_default("AutoCrossfadeOffTest");
        let a1 = sample_asset("clipA", 4.0);
        let a2 = sample_asset("clipB", 4.0);
        let a1_id = a1.id;
        let a2_id = a2.id;
        project.assets.push(a1);
        project.assets.push(a2);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let _c_a = add_media_clip_to_track(&mut project, v1, a1_id, 0).unwrap();
        let c_b = add_media_clip_to_track(&mut project, v1, a2_id, secs_to_us(4.0)).unwrap();

        // Overlap B onto A (3.0s) with auto_create_crossfade = true -> Crossfade(1_000_000)
        move_clip(&mut project, c_b, v1, secs_to_us(3.0)).unwrap();
        sync_track_transitions(&mut project.tracks[v1], true);
        assert_eq!(
            project.find_clip(c_b).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: 1_000_000,
            })
        );

        // Shrink overlap (3.6s) with auto_create_crossfade = false -> Crossfade(400_000)
        move_clip(&mut project, c_b, v1, secs_to_us(3.6)).unwrap();
        sync_track_transitions(&mut project.tracks[v1], false);
        assert_eq!(
            project.find_clip(c_b).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: 400_000,
            })
        );

        // Separate B (4.5s) with auto_create_crossfade = false -> None
        move_clip(&mut project, c_b, v1, secs_to_us(4.5)).unwrap();
        sync_track_transitions(&mut project.tracks[v1], false);
        assert_eq!(project.find_clip(c_b).unwrap().1.transition_in, None);

        // Re-overlap B (3.0s) with auto_create_crossfade = false -> stays None
        move_clip(&mut project, c_b, v1, secs_to_us(3.0)).unwrap();
        sync_track_transitions(&mut project.tracks[v1], false);
        assert_eq!(project.find_clip(c_b).unwrap().1.transition_in, None);
    }

    #[test]
    fn test_project_isolated_clip() {
        let mut project = Project::new_default("IsolatedClipTest");
        project.custom_canvas = true;
        project.range_in_us = Some(secs_to_us(1.0));
        project.range_out_us = Some(secs_to_us(7.0));
        add_marker(&mut project, secs_to_us(2.0), "Intro");

        let asset_a = sample_asset("clipA", 5.0);
        let asset_b = sample_asset("clipB", 8.0);
        let a_id_asset = asset_a.id;
        let b_id_asset = asset_b.id;
        project.assets.push(asset_a);
        project.assets.push(asset_b);

        let t1 = project.first_track_index(TrackKind::Text).unwrap();
        let v1 = project.first_track_index(TrackKind::Video).unwrap();

        let _text_id = add_text_clip_to_track(
            &mut project,
            t1,
            "Title",
            TextStyle::title_center("Hello"),
            secs_to_us(0.5),
            secs_to_us(2.0),
        )
        .unwrap();
        let _a_id = add_media_clip_to_track(&mut project, v1, a_id_asset, 0).unwrap();
        let b_id = add_media_clip_to_track(&mut project, v1, b_id_asset, secs_to_us(4.0)).unwrap();

        let custom_transform = ClipTransform {
            scale: 1.5,
            pos_x: -0.2,
            pos_y: 0.15,
            rotation_deg: 12.5,
            flip_h: true,
            flip_v: false,
            ..ClipTransform::default()
        };
        let custom_color = ColorAdjust {
            brightness: 0.12,
            contrast: 1.3,
            saturation: 0.85,
        };

        let b_expected = {
            let b = project.find_clip_mut(b_id).unwrap().1;
            b.timeline_start_us = secs_to_us(4.0);
            b.source_in_us = secs_to_us(1.25);
            b.duration_us = secs_to_us(3.5);
            b.speed = 1.5;
            b.transform = custom_transform;
            b.color_adjust = custom_color;
            b.volume = 0.65;
            b.opacity = 0.8;
            b.fade_in_us = secs_to_us(0.4);
            b.fade_out_us = secs_to_us(0.6);
            b.audio_detached = true;
            b.audio_denoise = true;
            b.audio_normalize = true;
            b.transition_in = Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(0.5),
            });
            b.clone()
        };

        project.tracks[v1].hidden = true;
        project.tracks[v1].muted = true;

        let p = project_isolated_clip(&project, b_id).expect("clip B must isolate");
        assert_eq!(p.schema_version, project.schema_version);
        assert_eq!(p.name, project.name);
        assert_eq!(p.width, project.width);
        assert_eq!(p.height, project.height);
        assert_eq!(p.fps, project.fps);
        assert_eq!(p.custom_canvas, project.custom_canvas);
        assert_eq!(p.assets, project.assets);
        assert!(p.markers.is_empty());
        assert!(p.range_in_us.is_none());
        assert!(p.range_out_us.is_none());
        assert_eq!(p.tracks.len(), 1);
        assert!(!p.tracks[0].hidden);
        assert!(!p.tracks[0].muted);
        assert_eq!(p.tracks[0].clips.len(), 1);
        assert_eq!(p.total_duration_us(), b_expected.duration_us);

        let isolated = &p.tracks[0].clips[0];
        assert_eq!(isolated.id, b_expected.id);
        assert_eq!(isolated.label, b_expected.label);
        assert_eq!(isolated.content, b_expected.content);
        assert_eq!(isolated.timeline_start_us, 0);
        assert_eq!(isolated.transition_in, None);
        assert_eq!(isolated.source_in_us, b_expected.source_in_us);
        assert_eq!(isolated.duration_us, b_expected.duration_us);
        assert_eq!(isolated.speed, b_expected.speed);
        assert_eq!(isolated.transform, b_expected.transform);
        assert_eq!(isolated.color_adjust, b_expected.color_adjust);
        assert_eq!(isolated.volume, b_expected.volume);
        assert_eq!(isolated.opacity, b_expected.opacity);
        assert_eq!(isolated.fade_in_us, b_expected.fade_in_us);
        assert_eq!(isolated.fade_out_us, b_expected.fade_out_us);
        assert_eq!(isolated.audio_detached, b_expected.audio_detached);
        assert_eq!(isolated.audio_denoise, b_expected.audio_denoise);
        assert_eq!(isolated.audio_normalize, b_expected.audio_normalize);

        assert!(project_isolated_clip(&project, Uuid::new_v4()).is_none());
    }

    #[test]
    fn test_close_gaps_preserves_crossfade_overlap() {
        let mut project = Project::new_default("CloseGapsCrossfade");
        let a1 = sample_asset("clipA", 4.0);
        let a2 = sample_asset("clipB", 4.0);
        let a3 = sample_asset("clipC", 4.0);
        let a4 = sample_asset("clipD", 4.0);
        let (id1, id2, id3, id4) = (a1.id, a2.id, a3.id, a4.id);
        project.assets.extend([a1, a2, a3, a4]);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = add_media_clip_to_track(&mut project, v1, id1, secs_to_us(2.0)).unwrap();
        let c2 = add_media_clip_to_track(&mut project, v1, id2, secs_to_us(5.0)).unwrap();
        let c3 = add_media_clip_to_track(&mut project, v1, id3, secs_to_us(12.0)).unwrap();
        let c4 = add_media_clip_to_track(&mut project, v1, id4, secs_to_us(15.0)).unwrap();

        project.find_clip_mut(c2).unwrap().1.transition_in = Some(ClipTransition {
            kind: TransitionKind::Crossfade,
            duration_us: secs_to_us(1.0),
        });
        project.find_clip_mut(c4).unwrap().1.transition_in = Some(ClipTransition {
            kind: TransitionKind::Crossfade,
            duration_us: secs_to_us(1.0),
        });

        // Shift both crossfade clusters left; relative 1s overlaps and transitions remain intact.
        let first_shifted = close_gaps_and_first_shifted_start(&mut project, v1).unwrap();
        assert_eq!(first_shifted, Some(0));
        assert_eq!(project.find_clip(c1).unwrap().1.timeline_start_us, 0);
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(3.0)
        );
        assert_eq!(
            project.find_clip(c2).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(1.0),
            })
        );
        assert_eq!(
            project.find_clip(c3).unwrap().1.timeline_start_us,
            secs_to_us(7.0)
        );
        assert_eq!(
            project.find_clip(c4).unwrap().1.timeline_start_us,
            secs_to_us(10.0)
        );
        assert_eq!(
            project.find_clip(c4).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(1.0),
            })
        );
    }

    #[test]
    fn test_sync_track_transitions_contained_clip_and_dip_fade_cleanup() {
        let mut project = Project::new_default("SyncContainedDip");
        let a1 = sample_asset("clipA", 10.0);
        let a2 = sample_asset("clipB", 2.0);
        let a3 = sample_asset("clipC", 6.0);
        let (id1, id2, id3) = (a1.id, a2.id, a3.id);
        project.assets.extend([a1, a2, a3]);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c_a = add_media_clip_to_track(&mut project, v1, id1, 0).unwrap();
        let c_b = add_media_clip_to_track(&mut project, v1, id2, secs_to_us(2.0)).unwrap();
        let c_c = add_media_clip_to_track(&mut project, v1, id3, secs_to_us(8.0)).unwrap();

        sync_track_transitions(&mut project.tracks[v1], true);
        assert_eq!(project.find_clip(c_b).unwrap().1.transition_in, None);
        assert_eq!(
            project.find_clip(c_c).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(2.0),
            })
        );

        // DipToBlack cleanup on gap separation clears curr.fade_in_us and matching prev.fade_out_us.
        let mut dip_project = Project::new_default("DipCleanup");
        let d1 = sample_asset("d1", 4.0);
        let d2 = sample_asset("d2", 4.0);
        let (d1_id, d2_id) = (d1.id, d2.id);
        dip_project.assets.extend([d1, d2]);
        let dv1 = dip_project.first_track_index(TrackKind::Video).unwrap();
        let dc1 = add_media_clip_to_track(&mut dip_project, dv1, d1_id, 0).unwrap();
        let dc2 = add_media_clip_to_track(&mut dip_project, dv1, d2_id, secs_to_us(4.0)).unwrap();
        set_clip_transition(
            &mut dip_project,
            dc2,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(1.0),
            }),
        )
        .unwrap();
        move_clip(&mut dip_project, dc2, dv1, secs_to_us(5.0)).unwrap();
        sync_track_transitions(&mut dip_project.tracks[dv1], false);
        assert_eq!(dip_project.find_clip(dc1).unwrap().1.fade_out_us, 0);
        assert_eq!(dip_project.find_clip(dc2).unwrap().1.fade_in_us, 0);
        assert_eq!(dip_project.find_clip(dc2).unwrap().1.transition_in, None);

        // Text track transitions are rejected by set_clip_transition and pruned by sync_track_transitions.
        let t1 = dip_project.first_track_index(TrackKind::Text).unwrap();
        let tc = add_text_clip_to_track(
            &mut dip_project,
            t1,
            "Txt",
            TextStyle::title_center("Hi"),
            0,
            secs_to_us(2.0),
        )
        .unwrap();
        assert!(matches!(
            set_clip_transition(
                &mut dip_project,
                tc,
                Some(ClipTransition {
                    kind: TransitionKind::Crossfade,
                    duration_us: secs_to_us(0.5),
                }),
            ),
            Err(CoreError::IncompatibleTrack(_))
        ));
        {
            let clip = dip_project.find_clip_mut(tc).unwrap().1;
            clip.transition_in = Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(0.5),
            });
            clip.fade_in_us = secs_to_us(0.25);
        }
        sync_track_transitions(&mut dip_project.tracks[t1], true);
        assert_eq!(dip_project.find_clip(tc).unwrap().1.transition_in, None);
        assert_eq!(dip_project.find_clip(tc).unwrap().1.fade_in_us, 0);
        // Keep c_a bound check explicit to ensure no dead warning.
        assert_eq!(project.find_clip(c_a).unwrap().1.transition_in, None);

        // project_isolated_clip clears fade_in_us when clearing DipToBlack.
        set_clip_transition(
            &mut dip_project,
            dc2,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(1.0),
            }),
        )
        .ok();
        {
            let clip = dip_project.find_clip_mut(dc2).unwrap().1;
            clip.timeline_start_us = secs_to_us(4.0);
            clip.transition_in = Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(1.0),
            });
            clip.fade_in_us = secs_to_us(0.5);
        }
        let isolated = project_isolated_clip(&dip_project, dc2).unwrap();
        assert_eq!(isolated.tracks[0].clips[0].transition_in, None);
        assert_eq!(isolated.tracks[0].clips[0].fade_in_us, 0);
    }

    #[test]
    fn test_fade_sum_clamped_and_image_trim_left() {
        let mut project = Project::new_default("FadeAndImageTrim");
        let img = MediaAsset {
            id: Uuid::new_v4(),
            name: "still.png".to_string(),
            path: PathBuf::from("still.png"),
            kind: MediaKind::Image,
            duration_us: secs_to_us(3.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            modified_at_secs: None,
        };
        let img_id = img.id;
        project.assets.push(img);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let ci = add_media_clip_to_track(&mut project, v1, img_id, secs_to_us(3.0)).unwrap();
        {
            let clip = project.find_clip_mut(ci).unwrap().1;
            clip.fade_in_us = secs_to_us(2.0);
            clip.fade_out_us = secs_to_us(2.0);
        }

        // Image clips can extend leftward just like text clips, keeping source_in_us at 0.
        trim_clip_left(&mut project, ci, secs_to_us(1.0)).unwrap();
        let c = project.find_clip(ci).unwrap().1;
        assert_eq!(c.timeline_start_us, secs_to_us(1.0));
        assert_eq!(c.duration_us, secs_to_us(5.0));
        assert_eq!(c.source_in_us, 0);

        // Trimming right to 2.0s clamps fade_in_us + fade_out_us <= 2.0s.
        trim_clip_right(&mut project, ci, secs_to_us(3.0)).unwrap();
        let c = project.find_clip(ci).unwrap().1;
        assert_eq!(c.duration_us, secs_to_us(2.0));
        assert!(c.fade_in_us + c.fade_out_us <= c.duration_us);
        assert_eq!(c.fade_in_us, secs_to_us(1.0));
        assert_eq!(c.fade_out_us, secs_to_us(1.0));

        // snap_time_excluding skips multiple excluded clip IDs.
        let a_vid = sample_asset("v", 2.0);
        let a_vid_id = a_vid.id;
        project.assets.push(a_vid);
        let c_other = add_media_clip_to_track(&mut project, v1, a_vid_id, secs_to_us(5.0)).unwrap();
        let (snapped, guide) = snap_time_excluding(
            &project,
            secs_to_us(5.05),
            &[ci, c_other],
            secs_to_us(10.0),
            secs_to_us(0.2),
        );
        assert_eq!(snapped, secs_to_us(5.05));
        assert_eq!(guide, None);

        // trim_clip_left handles clips shorter than MIN_CLIP_DURATION_US without panicking.
        project.find_clip_mut(c_other).unwrap().1.timeline_start_us = 0;
        project.find_clip_mut(c_other).unwrap().1.duration_us = 50_000;
        trim_clip_left(&mut project, c_other, secs_to_us(1.0)).unwrap();
        assert_eq!(project.find_clip(c_other).unwrap().1.timeline_start_us, 0);
        assert!(project.find_clip(c_other).unwrap().1.duration_us >= MIN_CLIP_DURATION_US);
    }

    #[test]
    fn test_sliced_for_range_mid_crossfade_and_negative_duration_no_panic() {
        let mut project = Project::new_default("MidCrossfadeSlice");
        add_marker(&mut project, secs_to_us(4.0), "AtIn");
        let a1 = sample_asset("clipA", 4.0);
        let a2 = sample_asset("clipB", 4.0);
        let (id1, id2) = (a1.id, a2.id);
        project.assets.extend([a1, a2]);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let _c_a = add_media_clip_to_track(&mut project, v1, id1, 0).unwrap();
        let c_b = add_media_clip_to_track(&mut project, v1, id2, secs_to_us(3.0)).unwrap();
        project.find_clip_mut(c_b).unwrap().1.transition_in = Some(ClipTransition {
            kind: TransitionKind::Crossfade,
            duration_us: secs_to_us(1.0),
        });

        // Mid-crossfade slice places both A'=[0..0.5] and B'=[0..3.5] at 0.
        let sliced = project.sliced_for_range(secs_to_us(3.5), secs_to_us(7.0));
        assert_eq!(sliced.tracks[v1].clips.len(), 2);
        assert_eq!(sliced.tracks[v1].clips[0].timeline_start_us, 0);
        assert_eq!(sliced.tracks[v1].clips[1].timeline_start_us, 0);
        assert_eq!(
            find_previous_adjacent_or_overlapping_clip(
                &sliced.tracks[v1],
                sliced.tracks[v1].clips[1].id,
            ),
            Some(0)
        );
        assert_eq!(
            sliced.tracks[v1].clips[1].transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(0.5),
            })
        );

        // Empty range (out_us == in_us) does not retain markers.
        let empty = project.sliced_for_range(secs_to_us(4.0), secs_to_us(4.0));
        assert!(empty.markers.is_empty());

        // DipToBlack on clip 0 after predecessor is trimmed out is cleared.
        let mut dip_proj = Project::new_default("DipSlice");
        let d1 = sample_asset("d1", 4.0);
        let d2 = sample_asset("d2", 4.0);
        let (d1_id, d2_id) = (d1.id, d2.id);
        dip_proj.assets.extend([d1, d2]);
        let dv1 = dip_proj.first_track_index(TrackKind::Video).unwrap();
        let _dc1 = add_media_clip_to_track(&mut dip_proj, dv1, d1_id, 0).unwrap();
        let dc2 = add_media_clip_to_track(&mut dip_proj, dv1, d2_id, secs_to_us(4.0)).unwrap();
        set_clip_transition(
            &mut dip_proj,
            dc2,
            Some(ClipTransition {
                kind: TransitionKind::DipToBlack,
                duration_us: secs_to_us(1.0),
            }),
        )
        .unwrap();
        let dip_sliced = dip_proj.sliced_for_range(secs_to_us(4.0), secs_to_us(8.0));
        assert_eq!(dip_sliced.tracks[dv1].clips.len(), 1);
        assert_eq!(dip_sliced.tracks[dv1].clips[0].transition_in, None);

        // Negative duration and NaN/Inf guards must never panic or propagate NaN/Inf.
        let mut bad_clip = Clip::new_text("Bad", TextStyle::title_center("x"), 0, secs_to_us(1.0));
        bad_clip.duration_us = -secs_to_us(1.0);
        bad_clip.fade_in_us = secs_to_us(0.5);
        bad_clip.opacity = f32::NAN;
        assert_eq!(bad_clip.source_time_at(secs_to_us(0.5)), 0);
        assert_eq!(bad_clip.effective_fade_in_us(), 0);
        assert!(bad_clip.effective_opacity_at(0).is_finite());

        assert_eq!(Clip::vegas_video_fade_curve(f32::NAN), 0.0);
        assert_eq!(Clip::vegas_video_fade_curve(f32::INFINITY), 0.0);
        assert_eq!(Clip::vegas_audio_fade_curve(f32::NAN), 0.0);
        assert_eq!(Clip::vegas_audio_fade_curve(f32::NEG_INFINITY), 0.0);

        let bad_crop = ClipTransform {
            crop_left: f32::NAN,
            crop_right: f32::INFINITY,
            crop_top: f32::NEG_INFINITY,
            crop_bottom: 0.25,
            ..ClipTransform::default()
        };
        assert_eq!(bad_crop.clamped_crop(), (0.0, 0.0, 0.0, 0.25));
        assert_eq!(format_timecode(secs_to_us(1.0), f64::NAN), "00:00:01:00");
        assert_eq!(format_timecode(secs_to_us(1.0), f64::INFINITY), "00:00:01:00");
    }

    #[test]
    fn test_track_solo_visibility_audibility_and_serde() {
        // Backward-compatible deserialization without `solo` field.
        let legacy_track_json = r#"{
            "id": "00000000-0000-0000-0000-000000000001",
            "name": "Video 1",
            "kind": "Video",
            "muted": false,
            "hidden": false,
            "locked": false,
            "clips": []
        }"#;
        let legacy_track: Track =
            serde_json::from_str(legacy_track_json).expect("legacy track must decode");
        assert!(!legacy_track.solo);

        let mut project = Project::new_default("SoloTest");
        let v2_idx = insert_track_at(&mut project, 1, TrackKind::Video);
        let t1_idx = project.first_track_index(TrackKind::Text).unwrap();
        let v1_idx = project.tracks.iter().position(|t| t.name == "Video 1").unwrap();
        let a1_idx = project.first_track_index(TrackKind::Audio).unwrap();

        let a1 = sample_asset("v1", 5.0);
        let a2 = sample_asset("v2", 5.0);
        let (id1, id2) = (a1.id, a2.id);
        project.assets.extend([a1, a2]);

        let c_v1 = add_media_clip_to_track(&mut project, v1_idx, id1, 0).unwrap();
        let c_v2 = add_media_clip_to_track(&mut project, v2_idx, id2, 0).unwrap();
        let c_t1 = add_text_clip_to_track(
            &mut project,
            t1_idx,
            "Title",
            TextStyle::title_center("Hi"),
            0,
            secs_to_us(5.0),
        )
        .unwrap();

        // No solo: all visual tracks active, Video/Audio audible, Text not audible.
        assert!(project.is_track_visually_active(t1_idx));
        assert!(project.is_track_visually_active(v2_idx));
        assert!(project.is_track_visually_active(v1_idx));
        assert!(!project.is_track_visually_active(a1_idx));
        assert!(!project.is_track_visually_active(99));

        assert!(!project.is_track_audible(t1_idx));
        assert!(project.is_track_audible(v2_idx));
        assert!(project.is_track_audible(v1_idx));
        assert!(project.is_track_audible(a1_idx));
        assert!(!project.is_track_audible(99));

        // Solo Video 2:
        // - Visual: Video 1 is suppressed, Video 2 active, Text 1 still active (different kind).
        // - Audio: cross-Video/Audio solo silences Video 1 and Audio 1.
        project.tracks[v2_idx].solo = true;
        assert!(project.is_track_visually_active(t1_idx));
        assert!(project.is_track_visually_active(v2_idx));
        assert!(!project.is_track_visually_active(v1_idx));
        assert!(!project.is_track_visually_active(a1_idx));

        assert!(project.is_track_audible(v2_idx));
        assert!(!project.is_track_audible(v1_idx));
        assert!(!project.is_track_audible(a1_idx));

        let active_ids: Vec<Uuid> = active_visual_clips_at(&project, secs_to_us(1.0))
            .into_iter()
            .map(|c| c.clip.id)
            .collect();
        assert_eq!(active_ids, vec![c_v2, c_t1]);
        assert!(!active_ids.contains(&c_v1));

        // Hidden/muted override solo.
        project.tracks[v2_idx].hidden = true;
        project.tracks[v2_idx].muted = true;
        assert!(!project.is_track_visually_active(v2_idx));
        assert!(!project.is_track_audible(v2_idx));
        assert!(!project.is_track_visually_active(v1_idx));
        assert!(!project.is_track_audible(a1_idx));
        assert!(active_visual_clips_at(&project, secs_to_us(1.0))
            .into_iter()
            .all(|c| c.clip.id == c_t1));

        // Solo on Audio track silences Video tracks for audio, but does NOT affect visual tracks.
        project.tracks[v2_idx].solo = false;
        project.tracks[v2_idx].hidden = false;
        project.tracks[v2_idx].muted = false;
        project.tracks[a1_idx].solo = true;
        assert!(project.is_track_visually_active(v1_idx));
        assert!(project.is_track_visually_active(v2_idx));
        assert!(project.is_track_audible(a1_idx));
        assert!(!project.is_track_audible(v1_idx));
        assert!(!project.is_track_audible(v2_idx));

        // project_isolated_clip clears solo.
        project.tracks[v1_idx].solo = true;
        let isolated = project_isolated_clip(&project, c_v1).unwrap();
        assert!(!isolated.tracks[0].solo);
    }

    #[test]
    fn test_ripple_delete_clips() {
        let mut project = Project::new_default("RippleDelete");
        let a1 = sample_asset("c1", 2.0);
        let a2 = sample_asset("c2", 3.0);
        let a3 = sample_asset("c3", 4.0);
        let a4 = sample_asset("c4", 4.0);
        let (id1, id2, id3, id4) = (a1.id, a2.id, a3.id, a4.id);
        project.assets.extend([a1, a2, a3, a4]);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = add_media_clip_to_track(&mut project, v1, id1, 0).unwrap(); // 0..2
        let c2 = add_media_clip_to_track(&mut project, v1, id2, secs_to_us(2.0)).unwrap(); // 2..5
        let c3 = add_media_clip_to_track(&mut project, v1, id3, secs_to_us(5.0)).unwrap(); // 5..9
        let c4 = add_media_clip_to_track(&mut project, v1, id4, secs_to_us(8.0)).unwrap(); // 8..12 (1s crossfade)
        project.find_clip_mut(c4).unwrap().1.transition_in = Some(ClipTransition {
            kind: TransitionKind::Crossfade,
            duration_us: secs_to_us(1.0),
        });

        // Delete middle clip c2: c3 & c4 shift left by 3s, preserving 1s crossfade between c3 and c4.
        let deleted = ripple_delete_clips(&mut project, &[c2]);
        assert_eq!(deleted, 1);
        assert!(project.find_clip(c2).is_none());
        assert_eq!(project.find_clip(c1).unwrap().1.timeline_start_us, 0);
        assert_eq!(
            project.find_clip(c3).unwrap().1.timeline_start_us,
            secs_to_us(2.0)
        );
        assert_eq!(
            project.find_clip(c4).unwrap().1.timeline_start_us,
            secs_to_us(5.0)
        );
        assert_eq!(
            project.find_clip(c4).unwrap().1.transition_in,
            Some(ClipTransition {
                kind: TransitionKind::Crossfade,
                duration_us: secs_to_us(1.0),
            })
        );

        // Multi-clip delete of c1 and c3: c4 shifts to 0.
        let deleted2 = ripple_delete_clips(&mut project, &[c1, c3]);
        assert_eq!(deleted2, 2);
        assert_eq!(project.find_clip(c4).unwrap().1.timeline_start_us, 0);
        assert_eq!(project.find_clip(c4).unwrap().1.transition_in, None);

        // Locked track is skipped.
        project.tracks[v1].locked = true;
        assert_eq!(ripple_delete_clips(&mut project, &[c4]), 0);
        assert!(project.find_clip(c4).is_some());
    }

    #[test]
    fn test_gap_at_and_close_gap_at() {
        let mut project = Project::new_default("GapAtTest");
        let a1 = sample_asset("c1", 3.0);
        let a2 = sample_asset("c2", 2.0);
        let (id1, id2) = (a1.id, a2.id);
        project.assets.extend([a1, a2]);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        let c1 = add_media_clip_to_track(&mut project, v1, id1, secs_to_us(2.0)).unwrap(); // 2..5
        let c2 = add_media_clip_to_track(&mut project, v1, id2, secs_to_us(8.0)).unwrap(); // 8..10

        // Negative time -> None
        assert_eq!(gap_at(&project, v1, -1), None);
        // Leading gap [0, 2s)
        assert_eq!(gap_at(&project, v1, secs_to_us(1.0)), Some((0, secs_to_us(2.0))));
        // On clip c1 -> None / 0
        assert_eq!(gap_at(&project, v1, secs_to_us(3.0)), None);
        assert_eq!(close_gap_at(&mut project, v1, secs_to_us(3.0)).unwrap(), 0);
        // Gap between c1 and c2 -> [5s, 8s)
        assert_eq!(
            gap_at(&project, v1, secs_to_us(6.0)),
            Some((secs_to_us(5.0), secs_to_us(8.0)))
        );
        // Trailing space after c2 -> None / 0
        assert_eq!(gap_at(&project, v1, secs_to_us(12.0)), None);
        assert_eq!(close_gap_at(&mut project, v1, secs_to_us(12.0)).unwrap(), 0);

        // Close gap between c1 and c2 only: c1 stays at 2s, c2 shifts to 5s.
        let shift = close_gap_at(&mut project, v1, secs_to_us(6.5)).unwrap();
        assert_eq!(shift, secs_to_us(3.0));
        assert_eq!(
            project.find_clip(c1).unwrap().1.timeline_start_us,
            secs_to_us(2.0)
        );
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(5.0)
        );

        // Close leading gap: both shift left by 2s.
        let lead_shift = close_gap_at(&mut project, v1, secs_to_us(0.5)).unwrap();
        assert_eq!(lead_shift, secs_to_us(2.0));
        assert_eq!(project.find_clip(c1).unwrap().1.timeline_start_us, 0);
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(3.0)
        );

        // Locked track returns TrackLocked.
        project.tracks[v1].locked = true;
        assert_eq!(gap_at(&project, v1, 0), None);
        assert!(matches!(
            close_gap_at(&mut project, v1, 0),
            Err(CoreError::TrackLocked(_))
        ));
        // Invalid track returns InvalidTrack.
        assert!(matches!(
            close_gap_at(&mut project, 99, 0),
            Err(CoreError::InvalidTrack(99))
        ));
    }

    #[test]
    fn test_trim_clip_to_playhead_q_and_w() {
        let mut project = Project::new_default("QWTrim");
        let a1 = sample_asset("c1", 10.0);
        let a2 = sample_asset("c2", 4.0);
        let (id1, id2) = (a1.id, a2.id);
        project.assets.extend([a1, a2]);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        // c1: 0..5s at speed 2.0 (10s source), c2: 5..9s
        let c1 = add_media_clip_to_track(&mut project, v1, id1, 0).unwrap();
        {
            let clip = project.find_clip_mut(c1).unwrap().1;
            clip.speed = 2.0;
            clip.duration_us = secs_to_us(5.0);
        }
        let c2 = add_media_clip_to_track(&mut project, v1, id2, secs_to_us(5.0)).unwrap();

        // Q guard: playhead at start or too close to end -> 0
        assert_eq!(trim_clip_start_to_playhead(&mut project, c1, 0, true).unwrap(), 0);
        assert_eq!(
            trim_clip_start_to_playhead(&mut project, c1, secs_to_us(4.95), true).unwrap(),
            0
        );

        // Q with ripple=true at 1.0s: trims 1.0s timeline (2.0s source), shifts c1 to 0 and c2 to 4.0s
        let d1 = trim_clip_start_to_playhead(&mut project, c1, secs_to_us(1.0), true).unwrap();
        assert_eq!(d1, secs_to_us(1.0));
        let clip1 = project.find_clip(c1).unwrap().1;
        assert_eq!(clip1.timeline_start_us, 0);
        assert_eq!(clip1.duration_us, secs_to_us(4.0));
        assert_eq!(clip1.source_in_us, secs_to_us(2.0));
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(4.0)
        );

        // Q with ripple=false at 1.0s: leaves gap [0, 1.0s), c2 stays at 4.0s
        let d2 = trim_clip_start_to_playhead(&mut project, c1, secs_to_us(1.0), false).unwrap();
        assert_eq!(d2, secs_to_us(1.0));
        let clip1 = project.find_clip(c1).unwrap().1;
        assert_eq!(clip1.timeline_start_us, secs_to_us(1.0));
        assert_eq!(clip1.duration_us, secs_to_us(3.0));
        assert_eq!(clip1.source_in_us, secs_to_us(4.0));
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(4.0)
        );

        // W guard: playhead too close to start or at/past end -> 0
        assert_eq!(
            trim_clip_end_to_playhead(&mut project, c1, secs_to_us(1.05), true).unwrap(),
            0
        );
        assert_eq!(
            trim_clip_end_to_playhead(&mut project, c1, secs_to_us(4.0), true).unwrap(),
            0
        );

        // W with ripple=true at 3.0s: c1 ends at 3.0s (dur 2.0s), c2 shifts left by 1.0s to 3.0s
        let d3 = trim_clip_end_to_playhead(&mut project, c1, secs_to_us(3.0), true).unwrap();
        assert_eq!(d3, secs_to_us(1.0));
        assert_eq!(
            project.find_clip(c1).unwrap().1.duration_us,
            secs_to_us(2.0)
        );
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(3.0)
        );

        // W with ripple=false at 2.0s: c1 ends at 2.0s, c2 stays at 3.0s
        let d4 = trim_clip_end_to_playhead(&mut project, c1, secs_to_us(2.0), false).unwrap();
        assert_eq!(d4, secs_to_us(1.0));
        assert_eq!(
            project.find_clip(c1).unwrap().1.duration_us,
            secs_to_us(1.0)
        );
        assert_eq!(
            project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(3.0)
        );
    }

    #[test]
    fn test_adjacent_edit_point() {
        let mut project = Project::new_default("AdjacentEdits");
        let a1 = sample_asset("c1", 4.0);
        let a2 = sample_asset("c2", 3.0);
        let (id1, id2) = (a1.id, a2.id);
        project.assets.extend([a1, a2]);

        let v1 = project.first_track_index(TrackKind::Video).unwrap();
        add_media_clip_to_track(&mut project, v1, id1, secs_to_us(2.0)).unwrap(); // 2..6
        add_media_clip_to_track(&mut project, v1, id2, secs_to_us(8.0)).unwrap(); // 8..11
        add_marker(&mut project, secs_to_us(5.0), "M1");

        // Forward sequence: 0 -> 2 -> 5 -> 6 -> 8 -> 11 -> None
        assert_eq!(adjacent_edit_point(&project, 0, true), Some(secs_to_us(2.0)));
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(2.0), true),
            Some(secs_to_us(5.0))
        );
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(5.0), true),
            Some(secs_to_us(6.0))
        );
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(6.0), true),
            Some(secs_to_us(8.0))
        );
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(8.0), true),
            Some(secs_to_us(11.0))
        );
        assert_eq!(adjacent_edit_point(&project, secs_to_us(11.0), true), None);

        // Backward sequence: 12 -> 11 -> 8 -> 6 -> 5 -> 2 -> 0 -> None
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(12.0), false),
            Some(secs_to_us(11.0))
        );
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(11.0), false),
            Some(secs_to_us(8.0))
        );
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(8.0), false),
            Some(secs_to_us(6.0))
        );
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(6.0), false),
            Some(secs_to_us(5.0))
        );
        assert_eq!(
            adjacent_edit_point(&project, secs_to_us(5.0), false),
            Some(secs_to_us(2.0))
        );
        assert_eq!(adjacent_edit_point(&project, secs_to_us(2.0), false), Some(0));
        assert_eq!(adjacent_edit_point(&project, 0, false), None);
    }

    #[test]
    fn test_clip_extract_and_apply_attributes() {
        let a1 = sample_asset("src", 5.0);
        let a2 = sample_asset("dst", 8.0);
        let mut src = Clip::new_media(&a1, secs_to_us(1.0));
        src.transform = ClipTransform {
            scale: 1.5,
            pos_x: 0.2,
            pos_y: -0.1,
            rotation_deg: 15.0,
            flip_h: true,
            flip_v: false,
            crop_left: 0.05,
            crop_right: 0.05,
            crop_top: 0.0,
            crop_bottom: 0.1,
        };
        src.color_adjust = ColorAdjust {
            brightness: 0.1,
            contrast: 1.25,
            saturation: 0.9,
        };
        src.opacity = 0.75;
        src.volume = 0.5;
        src.audio_denoise = true;
        src.audio_normalize = true;
        src.speed = 2.0;
        src.fade_in_us = secs_to_us(0.5);
        src.fade_out_us = secs_to_us(0.5);

        let mut dst = Clip::new_media(&a2, secs_to_us(10.0));
        dst.source_in_us = secs_to_us(2.0);
        dst.duration_us = secs_to_us(6.0);
        dst.speed = 1.25;
        dst.fade_in_us = secs_to_us(0.2);
        dst.fade_out_us = secs_to_us(0.3);
        dst.audio_detached = true;
        dst.transition_in = Some(ClipTransition {
            kind: TransitionKind::Crossfade,
            duration_us: secs_to_us(0.4),
        });

        let orig_id = dst.id;
        let orig_label = dst.label.clone();
        let orig_content = dst.content.clone();
        let orig_start = dst.timeline_start_us;
        let orig_src_in = dst.source_in_us;
        let orig_dur = dst.duration_us;
        let orig_speed = dst.speed;
        let orig_fi = dst.fade_in_us;
        let orig_fo = dst.fade_out_us;
        let orig_tr = dst.transition_in;
        let orig_detached = dst.audio_detached;

        let attrs = src.extract_attributes();
        dst.apply_attributes(&attrs);

        // 6 attribute fields copied
        assert_eq!(dst.transform, src.transform);
        assert_eq!(dst.color_adjust, src.color_adjust);
        assert_eq!(dst.opacity, src.opacity);
        assert_eq!(dst.volume, src.volume);
        assert_eq!(dst.audio_denoise, src.audio_denoise);
        assert_eq!(dst.audio_normalize, src.audio_normalize);

        // Identity/timing/fades/etc. preserved
        assert_eq!(dst.id, orig_id);
        assert_eq!(dst.label, orig_label);
        assert_eq!(dst.content, orig_content);
        assert_eq!(dst.timeline_start_us, orig_start);
        assert_eq!(dst.source_in_us, orig_src_in);
        assert_eq!(dst.duration_us, orig_dur);
        assert_eq!(dst.speed, orig_speed);
        assert_eq!(dst.fade_in_us, orig_fi);
        assert_eq!(dst.fade_out_us, orig_fo);
        assert_eq!(dst.transition_in, orig_tr);
        assert_eq!(dst.audio_detached, orig_detached);
    }

    #[test]
    fn test_split_clip_at_crossing_keyframes() {
        let mut project = Project::new_default("SplitKF");
        let asset = sample_asset("clip", 6.0);
        let asset_id = asset.id;
        project.assets.push(asset);
        let v_idx = project.first_track_index(TrackKind::Video).unwrap();
        let clip_id = add_media_clip_to_track(&mut project, v_idx, asset_id, secs_to_us(1.0)).unwrap();

        {
            let (_, clip) = project.find_clip_mut(clip_id).unwrap();
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosX, 0, 0.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosX, secs_to_us(4.0), 1.0, Easing::EaseOut);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, secs_to_us(1.0), 1.0, Easing::EaseIn);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, secs_to_us(3.0), 2.0, Easing::Linear);
        }

        // Split at timeline 3.0s -> local 2.0s (midpoint of both animations)
        let (left_id, right_id) = split_clip_at(&mut project, clip_id, secs_to_us(3.0)).unwrap();
        let (_, left) = project.find_clip(left_id).unwrap();
        let (_, right) = project.find_clip(right_id).unwrap();

        // PosX: 0.0 @ 0s -> 1.0 @ 4s (Linear) => boundary at 2s is 0.5
        let l_px = left.keyframes.track(KeyframeProperty::PosX);
        assert_eq!(l_px.len(), 2);
        assert_eq!(l_px[0].time_us, 0);
        assert_eq!(l_px[1].time_us, secs_to_us(2.0));
        assert!((l_px[1].value - 0.5).abs() < 1e-5);

        let r_px = right.keyframes.track(KeyframeProperty::PosX);
        assert_eq!(r_px.len(), 2);
        assert_eq!(r_px[0].time_us, 0);
        assert!((r_px[0].value - 0.5).abs() < 1e-5);
        assert_eq!(r_px[0].easing, Easing::Linear);
        assert_eq!(r_px[1].time_us, secs_to_us(2.0));
        assert!((r_px[1].value - 1.0).abs() < 1e-5);

        // Scale: 1.0 @ 1s -> 2.0 @ 3s (EaseIn) => midpoint t=0.5 -> EaseIn(0.5)=0.25 -> value 1.25
        let l_sc = left.keyframes.track(KeyframeProperty::Scale);
        assert_eq!(l_sc.len(), 2);
        assert_eq!(l_sc[0].time_us, secs_to_us(1.0));
        assert_eq!(l_sc[1].time_us, secs_to_us(2.0));
        assert!((l_sc[1].value - 1.25).abs() < 1e-5);

        let r_sc = right.keyframes.track(KeyframeProperty::Scale);
        assert_eq!(r_sc.len(), 2);
        assert_eq!(r_sc[0].time_us, 0);
        assert!((r_sc[0].value - 1.25).abs() < 1e-5);
        assert_eq!(r_sc[0].easing, Easing::EaseIn);
        assert_eq!(r_sc[1].time_us, secs_to_us(1.0));
        assert!((r_sc[1].value - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_trim_clip_left_and_sliced_for_range_shift_keyframes() {
        let mut project = Project::new_default("TrimKF");
        let asset = sample_asset("clip", 6.0);
        let asset_id = asset.id;
        project.assets.push(asset);
        let v_idx = project.first_track_index(TrackKind::Video).unwrap();
        let clip_id = add_media_clip_to_track(&mut project, v_idx, asset_id, secs_to_us(1.0)).unwrap();

        {
            let (_, clip) = project.find_clip_mut(clip_id).unwrap();
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, 0, 0.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, secs_to_us(4.0), 1.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, secs_to_us(0.5), 0.2, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, secs_to_us(3.0), 0.8, Easing::Linear);
        }

        // Verify sliced_for_range trims left by 2.0s (range 3.0s..6.0s on clip starting at 1.0s)
        let sliced = project.sliced_for_range(secs_to_us(3.0), secs_to_us(6.0));
        let sliced_clip = &sliced.tracks[v_idx].clips[0];
        let s_op = sliced_clip.keyframes.track(KeyframeProperty::Opacity);
        assert_eq!(s_op.len(), 2);
        assert_eq!(s_op[0].time_us, 0);
        assert!((s_op[0].value - 0.5).abs() < 1e-5);
        assert_eq!(s_op[1].time_us, secs_to_us(2.0));
        assert!((s_op[1].value - 1.0).abs() < 1e-5);

        // Trim left edge from 1.0s to 3.0s (delta = +2.0s, new duration = 4.0s)
        trim_clip_left(&mut project, clip_id, secs_to_us(3.0)).unwrap();
        let (_, trimmed) = project.find_clip(clip_id).unwrap();
        assert_eq!(trimmed.timeline_start_us, secs_to_us(3.0));
        assert_eq!(trimmed.duration_us, secs_to_us(4.0));

        // Opacity crossed delta=2.0s => boundary kf inserted at 0 with value 0.5, original 4.0s shifted to 2.0s
        let t_op = trimmed.keyframes.track(KeyframeProperty::Opacity);
        assert_eq!(t_op.len(), 2);
        assert_eq!(t_op[0].time_us, 0);
        assert!((t_op[0].value - 0.5).abs() < 1e-5);
        assert_eq!(t_op[1].time_us, secs_to_us(2.0));
        assert!((t_op[1].value - 1.0).abs() < 1e-5);

        // Volume: 0.2 @ 0.5s -> 0.8 @ 3.0s, crossed 2.0s (t = 1.5 / 2.5 = 0.6 -> 0.2 + 0.6*0.6 = 0.56)
        let t_vol = trimmed.keyframes.track(KeyframeProperty::Volume);
        assert_eq!(t_vol.len(), 2);
        assert_eq!(t_vol[0].time_us, 0);
        assert!((t_vol[0].value - 0.56).abs() < 1e-5);
        assert_eq!(t_vol[1].time_us, secs_to_us(1.0));
        assert!((t_vol[1].value - 0.8).abs() < 1e-5);
    }

    #[test]
    fn test_sliced_for_range_right_trim_synthesizes_end_keyframe() {
        let mut project = Project::new_default("RightTrimKF");
        let asset = sample_asset("clip", 6.0);
        let asset_id = asset.id;
        project.assets.push(asset);
        let v_idx = project.first_track_index(TrackKind::Video).unwrap();
        let clip_id = add_media_clip_to_track(&mut project, v_idx, asset_id, 0).unwrap();

        {
            let (_, clip) = project.find_clip_mut(clip_id).unwrap();
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, 0, 0.0, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, secs_to_us(4.0), 1.0, Easing::Linear);
        }

        // Right-only trim: range [0s, 2s) on clip [0s, 6s)
        let sliced = project.sliced_for_range(0, secs_to_us(2.0));
        let sc = &sliced.tracks[v_idx].clips[0];
        assert_eq!(sc.duration_us, secs_to_us(2.0));
        let op = sc.keyframes.track(KeyframeProperty::Opacity);
        assert_eq!(op.len(), 2);
        assert_eq!(op[0].time_us, 0);
        assert!((op[0].value - 0.0).abs() < 1e-5);
        assert_eq!(op[1].time_us, secs_to_us(2.0));
        assert!((op[1].value - 0.5).abs() < 1e-5);
    }

    #[test]
    fn test_split_clip_at_single_sided_keyframes_preserves_held_values() {
        let mut project = Project::new_default("SplitSingleSide");
        let asset = sample_asset("clip", 6.0);
        let asset_id = asset.id;
        project.assets.push(asset);
        let v_idx = project.first_track_index(TrackKind::Video).unwrap();
        let clip_id = add_media_clip_to_track(&mut project, v_idx, asset_id, 0).unwrap();

        {
            let (_, clip) = project.find_clip_mut(clip_id).unwrap();
            // All PosX keyframes on left side (< 3.0s)
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosX, secs_to_us(0.5), 0.1, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::PosX, secs_to_us(2.0), 0.7, Easing::Linear);
            // All Scale keyframes on right side (> 3.0s)
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, secs_to_us(4.0), 1.4, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Scale, secs_to_us(5.0), 2.0, Easing::Linear);
        }

        let (left_id, right_id) = split_clip_at(&mut project, clip_id, secs_to_us(3.0)).unwrap();
        let (_, left) = project.find_clip(left_id).unwrap();
        let (_, right) = project.find_clip(right_id).unwrap();

        // Right half must hold last PosX value (0.7) at t=0
        let r_px = right.keyframes.track(KeyframeProperty::PosX);
        assert_eq!(r_px.len(), 1);
        assert_eq!(r_px[0].time_us, 0);
        assert!((r_px[0].value - 0.7).abs() < 1e-5);

        // Left half must hold first Scale value (1.4) at t=0
        let l_sc = left.keyframes.track(KeyframeProperty::Scale);
        assert_eq!(l_sc.len(), 1);
        assert_eq!(l_sc[0].time_us, 0);
        assert!((l_sc[0].value - 1.4).abs() < 1e-5);
    }

    #[test]
    fn test_detach_and_reattach_clip_audio_preserves_volume_keyframes() {
        let mut project = Project::new_default("DetachVolKF");
        let asset = sample_asset("av", 5.0);
        let asset_id = asset.id;
        project.assets.push(asset);
        let v_idx = project.first_track_index(TrackKind::Video).unwrap();
        let v_id = add_media_clip_to_track(&mut project, v_idx, asset_id, 0).unwrap();

        {
            let (_, clip) = project.find_clip_mut(v_id).unwrap();
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, 0, 0.3, Easing::Linear);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, secs_to_us(2.0), 1.2, Easing::EaseOut);
            clip.keyframes
                .set_keyframe(KeyframeProperty::Opacity, 0, 0.5, Easing::Linear);
        }

        let a_id = detach_clip_audio(&mut project, v_id).unwrap();
        {
            let (_, v_clip) = project.find_clip(v_id).unwrap();
            assert!(v_clip.audio_detached);
            assert!(v_clip.keyframes.volume.is_empty());
            assert_eq!(v_clip.keyframes.opacity.len(), 1);

            let (_, a_clip) = project.find_clip(a_id).unwrap();
            assert_eq!(a_clip.keyframes.volume.len(), 2);
            assert!((a_clip.keyframes.volume[0].value - 0.3).abs() < 1e-5);
            assert!((a_clip.keyframes.volume[1].value - 1.2).abs() < 1e-5);
            assert!(a_clip.keyframes.opacity.is_empty());
        }

        // Edit audio clip volume keyframe and reattach
        {
            let (_, a_clip) = project.find_clip_mut(a_id).unwrap();
            a_clip.keyframes
                .set_keyframe(KeyframeProperty::Volume, secs_to_us(4.0), 0.8, Easing::Linear);
        }

        reattach_clip_audio(&mut project, v_id, a_id).unwrap();
        let (_, v_clip) = project.find_clip(v_id).unwrap();
        assert!(!v_clip.audio_detached);
        assert_eq!(v_clip.keyframes.volume.len(), 3);
        assert!((v_clip.keyframes.volume[2].value - 0.8).abs() < 1e-5);
        assert_eq!(v_clip.keyframes.opacity.len(), 1);
    }

    #[test]
    fn test_trim_clip_end_to_playhead_ripple_no_crossfade_collision() {
        let mut project = Project::new_default("RippleNoCollide");
        let a_asset = sample_asset("A", 4.0);
        let b_asset = sample_asset("B", 2.0);
        let c_asset = sample_asset("C", 3.0);
        let (a_aid, b_aid, c_aid) = (a_asset.id, b_asset.id, c_asset.id);
        project.assets.extend([a_asset, b_asset, c_asset]);

        let v_idx = project.first_track_index(TrackKind::Video).unwrap();
        // A: [0, 4s], B: [1.5s, 3.5s] (overlaps A across playhead=2.0s), C: [4s, 7s]
        let a_id = add_media_clip_to_track(&mut project, v_idx, a_aid, 0).unwrap();
        let b_id = add_media_clip_to_track(&mut project, v_idx, b_aid, secs_to_us(1.5)).unwrap();
        let c_id = add_media_clip_to_track(&mut project, v_idx, c_aid, secs_to_us(4.0)).unwrap();

        let delta = trim_clip_end_to_playhead(&mut project, a_id, secs_to_us(2.0), true).unwrap();
        assert_eq!(delta, secs_to_us(2.0));

        let (_, a) = project.find_clip(a_id).unwrap();
        let (_, b) = project.find_clip(b_id).unwrap();
        let (_, c) = project.find_clip(c_id).unwrap();
        assert_eq!(a.timeline_end_us(), secs_to_us(2.0));
        // B started before new_end (1.5s < 2.0s), stays at [1.5s, 3.5s]
        assert_eq!(b.timeline_start_us, secs_to_us(1.5));
        assert_eq!(b.timeline_end_us(), secs_to_us(3.5));
        // C must stop at B's end (3.5s) instead of shifting by full delta=2.0s to 2.0s and colliding with B
        assert_eq!(c.timeline_start_us, secs_to_us(3.5));
    }
}
