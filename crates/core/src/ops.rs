use crate::model::*;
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
}

#[derive(Debug, Clone)]
pub struct ActiveVisualClip {
    pub track_index: usize,
    pub track_kind: TrackKind,
    pub clip: Clip,
    pub effective_opacity: f32,
}

/// Snaps `candidate_us` to nearby clip edges, 0, or the playhead within `threshold_us`.
pub fn snap_time(
    project: &Project,
    candidate_us: TimeUs,
    exclude_clip_id: Option<Uuid>,
    playhead_us: TimeUs,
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
    check(playhead_us);

    for track in &project.tracks {
        for clip in &track.clips {
            if Some(clip.id) == exclude_clip_id {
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

    let mut right = original.clone();
    right.id = Uuid::new_v4();
    right.timeline_start_us = split_time_us;
    right.source_in_us = original.source_in_us
        + (left_dur as f64 * original.effective_speed() as f64).round() as TimeUs;
    right.duration_us = right_dur;
    right.fade_in_us = 0;
    right.fade_out_us = original.fade_out_us.min(right_dur);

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

    let clip = &mut project.tracks[track_idx].clips[clip_idx];
    let old_start = clip.timeline_start_us;
    let old_end = clip.timeline_end_us();
    let clamped_start = new_start_us.max(0).min(old_end - MIN_CLIP_DURATION_US);
    let delta = clamped_start - old_start;
    let spd = clip.effective_speed() as f64;

    // For media clips, scale delta by clip speed and never trim before source_in_us == 0
    if !clip.is_text() {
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
    clip.fade_in_us = clip.fade_in_us.min(clip.duration_us);
    clip.fade_out_us = clip.fade_out_us.min(clip.duration_us);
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
    clip.fade_in_us = clip.fade_in_us.min(clip.duration_us);
    clip.fade_out_us = clip.fade_out_us.min(clip.duration_us);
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
    let mut cursor: TimeUs = 0;
    let mut shifted: TimeUs = 0;
    for clip in &mut track.clips {
        if clip.timeline_start_us > cursor {
            shifted += clip.timeline_start_us - cursor;
            clip.timeline_start_us = cursor;
        }
        cursor = cursor.max(clip.timeline_end_us());
    }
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
        audio_detached: false,
        transform: ClipTransform::default(),
        speed: orig.speed,
    };
    let audio_clip_id = audio_clip.id;

    project.tracks[src_ti].clips[src_ci].audio_detached = true;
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
        target.fade_in_us = target.fade_in_us.max(a_clip.fade_in_us).min(target.duration_us);
        target.fade_out_us = target.fade_out_us.max(a_clip.fade_out_us).min(target.duration_us);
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
                new_track.clips.push(c);
            }
            sliced.tracks.push(new_track);
        }

        sliced
    }
}

/// Returns active visual clips (Video & Text) ordered bottom-to-top for compositing
/// (e.g., V1 first, then V2, then T1 on top).
pub fn active_visual_clips_at(project: &Project, time_us: TimeUs) -> Vec<ActiveVisualClip> {
    let mut result = Vec::new();
    // Iterate tracks in reverse because track 0 is top-most (T1), last video track is bottom (V1)
    for (ti, track) in project.tracks.iter().enumerate().rev() {
        if track.hidden || track.kind == TrackKind::Audio {
            continue;
        }
        for clip in &track.clips {
            if clip.contains_time(time_us) {
                let eff = clip.effective_opacity_at(time_us);
                result.push(ActiveVisualClip {
                    track_index: ti,
                    track_kind: track.kind,
                    clip: clip.clone(),
                    effective_opacity: eff,
                });
            }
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
}
