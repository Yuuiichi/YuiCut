use super::*;

#[derive(PartialEq, Eq)]
struct AssetFingerprint {
    path: PathBuf,
    duration_us: TimeUs,
    modified_at_secs: Option<u64>,
    width: u32,
    height: u32,
    has_video: bool,
    has_audio: bool,
    kind: MediaKind,
}

fn snapshot_asset_fingerprints(project: &Project) -> HashMap<Uuid, AssetFingerprint> {
    project
        .assets
        .iter()
        .map(|a| {
            (
                a.id,
                AssetFingerprint {
                    path: a.path.clone(),
                    duration_us: a.duration_us,
                    modified_at_secs: a.modified_at_secs,
                    width: a.width,
                    height: a.height,
                    has_video: a.has_video,
                    has_audio: a.has_audio,
                    kind: a.kind,
                },
            )
        })
        .collect()
}

impl YuiCutApp {
    pub fn commit_inspector_edit(
        &mut self,
        clip_id: Uuid,
        edited: Clip,
        discrete: bool,
        continuous_key: Option<&'static str>,
        audio_needs_restart: bool,
    ) {
        let Some((ti, _)) = self.project.find_clip(clip_id) else {
            return;
        };
        if self.project.tracks[ti].locked {
            return;
        }
        let should_push = if discrete {
            self.inspector_edit_session = None;
            true
        } else if let Some(field_key) = continuous_key {
            let same_session = self.inspector_edit_session
                == Some(InspectorEditSession { clip_id, field_key });
            if !same_session {
                self.inspector_edit_session = Some(InspectorEditSession { clip_id, field_key });
                true
            } else {
                false
            }
        } else {
            self.inspector_edit_session = None;
            true
        };

        if should_push {
            self.push_undo_snapshot();
        }
        let is_text = edited.is_text();
        if let Some((_, target)) = self.project.find_clip_mut(clip_id) {
            *target = edited;
            self.mark_dirty();
        }
        if audio_needs_restart && !is_text {
            self.restart_audio_from_playhead();
        }
    }

    pub fn sync_inspector_edit_session(&mut self, clip_id: Uuid, active_key: Option<&'static str>) {
        if let Some(active) = active_key {
            if let Some(session) = self.inspector_edit_session {
                if session.clip_id != clip_id || session.field_key != active {
                    self.inspector_edit_session = None;
                }
            }
        } else {
            self.inspector_edit_session = None;
        }
    }

    pub fn set_clip_transition(
        &mut self,
        clip_id: Uuid,
        transition: Option<yuicut_core::ClipTransition>,
    ) -> bool {
        self.set_clip_transition_with_undo(clip_id, transition, true, None)
    }

    pub fn set_clip_transition_with_undo(
        &mut self,
        clip_id: Uuid,
        transition: Option<yuicut_core::ClipTransition>,
        discrete: bool,
        continuous_key: Option<&'static str>,
    ) -> bool {
        let before = self.project.clone();
        if yuicut_core::set_clip_transition(&mut self.project, clip_id, transition).is_err() {
            return false;
        }
        if self.project == before {
            return false;
        }

        if discrete {
            self.inspector_edit_session = None;
            self.history.push(before);
        } else if let Some(field_key) = continuous_key {
            let same_session = self.inspector_edit_session
                == Some(InspectorEditSession { clip_id, field_key });
            if !same_session {
                self.inspector_edit_session = Some(InspectorEditSession { clip_id, field_key });
                self.history.push(before);
            }
        } else {
            self.inspector_edit_session = None;
            self.history.push(before);
        }

        self.mark_dirty();
        if self.is_playing {
            for (_, mut s) in self.video_streams.drain() {
                s.stop();
            }
            self.restart_audio_from_playhead();
        }
        true
    }

    pub fn select_single_clip(&mut self, id: Uuid) {
        if self.selected_clip_id != Some(id) {
            self.inspector_edit_session = None;
        }
        self.selected_clip_id = Some(id);
        self.selected_clip_ids = vec![id];
        self.selected_media_ids.clear();
    }

    pub fn toggle_clip_selection(&mut self, id: Uuid) {
        if let Some(pos) = self.selected_clip_ids.iter().position(|&c| c == id) {
            self.selected_clip_ids.remove(pos);
        } else {
            self.selected_clip_ids.push(id);
        }
        self.selected_clip_id = self.selected_clip_ids.last().copied();
        self.selected_media_ids.clear();
    }

    pub fn clear_clip_selection(&mut self) {
        self.inspector_edit_session = None;
        self.selected_clip_id = None;
        self.selected_clip_ids.clear();
    }

    pub fn is_clip_selected(&self, id: Uuid) -> bool {
        self.selected_clip_id == Some(id) || self.selected_clip_ids.contains(&id)
    }

    pub fn copy_selected_clips(&mut self) {
        let mut ids: Vec<Uuid> = if !self.selected_clip_ids.is_empty() {
            self.selected_clip_ids.clone()
        } else if let Some(id) = self.selected_clip_id {
            vec![id]
        } else {
            return;
        };
        ids.sort_unstable();
        ids.dedup();
        let mut copied = Vec::new();
        for (ti, track) in self.project.tracks.iter().enumerate() {
            for clip in &track.clips {
                if ids.contains(&clip.id) {
                    copied.push((ti, clip.clone()));
                }
            }
        }
        if !copied.is_empty() {
            let count = copied.len();
            self.clipboard_clips = copied;
            self.egui_ctx.copy_text(format!("yuicut:clips:{count}"));
        }
    }

    pub fn paste_clipboard_clips(&mut self) {
        if self.clipboard_clips.is_empty() {
            return;
        }
        let Some(min_start) = self
            .clipboard_clips
            .iter()
            .map(|(_, c)| c.timeline_start_us)
            .min()
        else {
            return;
        };
        let target_base = self.playhead_us.max(0);
        let to_paste = self.clipboard_clips.clone();
        let before = self.project.clone();

        let mut new_ids = Vec::new();
        let mut affected_tracks = Vec::new();
        for (track_idx, clip) in to_paste {
            let target_ti = if track_idx < self.project.tracks.len()
                && !self.project.tracks[track_idx].locked
                && self.project.tracks[track_idx].accepts_clip(&clip, &self.project.assets)
            {
                Some(track_idx)
            } else {
                self.project
                    .tracks
                    .iter()
                    .position(|t| !t.locked && t.accepts_clip(&clip, &self.project.assets))
            };
            let Some(ti) = target_ti else {
                continue;
            };
            let mut pasted = clip;
            pasted.id = Uuid::new_v4();
            pasted.transition_in = None;
            let offset = (pasted.timeline_start_us - min_start).max(0);
            pasted.timeline_start_us = target_base + offset;
            let pasted_id = pasted.id;
            let track = &mut self.project.tracks[ti];
            track.clips.push(pasted);
            track.clips.sort_by_key(|c| c.timeline_start_us);
            if !affected_tracks.contains(&ti) {
                affected_tracks.push(ti);
            }
            new_ids.push(pasted_id);
        }

        for ti in affected_tracks {
            yuicut_core::sync_transitions_on_track(&mut self.project, ti, self.auto_crossfade);
        }

        if !new_ids.is_empty() {
            self.history.push(before);
            self.mark_dirty();
            self.selected_clip_ids = new_ids.clone();
            self.selected_clip_id = new_ids.last().copied();
            self.selected_media_ids.clear();
            self.ensure_timeline_assets_analyzed();
            self.restart_audio_from_playhead();
        }
    }

    pub fn duplicate_selected_clips(&mut self) {
        let ids: Vec<Uuid> = if !self.selected_clip_ids.is_empty() {
            self.selected_clip_ids.clone()
        } else if let Some(id) = self.selected_clip_id {
            vec![id]
        } else {
            return;
        };
        let mut items = Vec::new();
        for (ti, track) in self.project.tracks.iter().enumerate() {
            if track.locked {
                continue;
            }
            for clip in &track.clips {
                if ids.contains(&clip.id) {
                    items.push((ti, clip.clone()));
                }
            }
        }
        if items.is_empty() {
            return;
        }
        self.push_undo_snapshot();
        let mut new_ids = Vec::new();
        let mut affected_tracks = Vec::new();
        for (ti, clip) in items {
            let mut dup = clip.clone();
            dup.id = Uuid::new_v4();
            dup.timeline_start_us = clip.timeline_end_us();
            if matches!(
                dup.transition_in,
                Some(ClipTransition {
                    kind: TransitionKind::DipToBlack,
                    ..
                })
            ) {
                dup.fade_in_us = 0;
            }
            dup.transition_in = None;
            let dup_id = dup.id;
            let track = &mut self.project.tracks[ti];
            track.clips.push(dup);
            track.clips.sort_by_key(|c| c.timeline_start_us);
            if !affected_tracks.contains(&ti) {
                affected_tracks.push(ti);
            }
            new_ids.push(dup_id);
        }
        for ti in affected_tracks {
            yuicut_core::sync_transitions_on_track(&mut self.project, ti, self.auto_crossfade);
        }
        if !new_ids.is_empty() {
            self.selected_clip_ids = new_ids.clone();
            self.selected_clip_id = new_ids.last().copied();
            self.selected_media_ids.clear();
            self.restart_audio_from_playhead();
        }
    }

    pub fn set_range_in_at_playhead(&mut self) {
        let t = self.playhead_us.max(0);
        self.project.range_in_us = Some(t);
        if let Some(out) = self.project.range_out_us {
            if out <= t {
                self.project.range_out_us = None;
            }
        }
        self.mark_dirty();
    }

    pub fn set_range_out_at_playhead(&mut self) {
        let t = self.playhead_us.max(0);
        self.project.range_out_us = Some(t);
        if let Some(rin) = self.project.range_in_us {
            if rin >= t {
                self.project.range_in_us = None;
            }
        }
        self.mark_dirty();
    }

    pub fn clear_export_range(&mut self) {
        if self.project.range_in_us.is_some() || self.project.range_out_us.is_some() {
            self.project.range_in_us = None;
            self.project.range_out_us = None;
            if matches!(self.export_modal.scope, ExportScope::InOutRange) {
                self.export_modal.scope = ExportScope::FullTimeline;
            }
            self.mark_dirty();
        }
    }

    pub fn add_marker_at_playhead(&mut self) {
        self.push_undo_snapshot();
        let label = format!("M{}", self.project.markers.len() + 1);
        add_marker(&mut self.project, self.playhead_us.max(0), label);
    }

    pub fn delete_marker(&mut self, marker_id: Uuid) {
        if !self.project.markers.iter().any(|m| m.id == marker_id) {
            return;
        }
        self.push_undo_snapshot();
        let _ = remove_marker(&mut self.project, marker_id);
        if self.context_marker_id == Some(marker_id) {
            self.context_marker_id = None;
        }
    }

    pub fn jump_to_time(&mut self, time_us: TimeUs) {
        self.stop_playback();
        self.playhead_us = time_us.max(0);
    }

    pub fn fit_timeline_to_project(&mut self) {
        let total_secs = us_to_secs(self.project.total_duration_us()) as f32;
        let avail_w = (self.timeline_viewport_width - 24.0).max(120.0);
        if total_secs > 0.05 {
            self.zoom_px_per_sec = (avail_w / total_secs).clamp(2.0, 1600.0);
        } else {
            self.zoom_px_per_sec = 80.0;
        }
        self.scroll_x_px = 0.0;
    }

    pub fn push_undo_snapshot(&mut self) {
        self.history.push(self.project.clone());
        self.mark_dirty();
    }

    fn after_history_restore(&mut self, old_assets: HashMap<Uuid, AssetFingerprint>) {
        self.frame_cache.clear();
        self.clear_preview_textures();
        self.stop_all_video_streams();

        let new_assets = snapshot_asset_fingerprints(&self.project);
        let stale_asset_ids: Vec<Uuid> = old_assets
            .iter()
            .filter_map(|(id, fp)| (new_assets.get(id) != Some(fp)).then_some(*id))
            .collect();
        for id in stale_asset_ids {
            if let Some(tex) = self.thumb_textures.remove(&id) {
                self.retire_texture(tex);
            }
            if let Some(frames) = self.filmstrip_textures.remove(&id) {
                for (_, tex) in frames {
                    self.retire_texture(tex);
                }
            }
            self.audio_waveforms.remove(&id);
            self.analyzed_asset_ids.remove(&id);
            self.proxy_paths.remove(&id);
            self.proxy_generating.remove(&id);
        }

        self.refresh_missing_assets();

        let mut to_thumb = Vec::new();
        let mut to_check_proxy = Vec::new();
        for asset in &self.project.assets {
            if self.missing_asset_ids.contains(&asset.id) {
                continue;
            }
            if (asset.has_video || asset.kind == MediaKind::Image)
                && !self.thumb_textures.contains_key(&asset.id)
            {
                to_thumb.push(asset.clone());
            }
            if asset.kind == MediaKind::Video && !self.proxy_paths.contains_key(&asset.id) {
                to_check_proxy.push((asset.id, asset.width, asset.height));
            }
        }
        for asset in to_thumb {
            self.queue_thumbnail(asset);
        }
        for (id, w, h) in to_check_proxy {
            let candidate = self.proxies_dir.join(format!("{id}.mp4"));
            if candidate.is_file() {
                let (pw, ph) = self
                    .backend
                    .probe_asset(&candidate)
                    .map(|a| (a.width, a.height))
                    .unwrap_or((0, 0));
                self.proxy_paths.insert(id, (candidate, pw, ph));
            } else if self.prefs.auto_proxy_over_1080p && (w > 1920 || h > 1080) {
                self.queue_proxy_for_asset(id);
            }
        }

        self.ensure_timeline_assets_analyzed();

        if let Some(sel) = self.selected_clip_id {
            if self.project.find_clip(sel).is_none() {
                self.selected_clip_id = None;
            }
        }
        let proj = &self.project;
        self.selected_clip_ids
            .retain(|id| proj.find_clip(*id).is_some());
        if let Some(ctx_id) = self.context_clip_id {
            if self.project.find_clip(ctx_id).is_none() {
                self.context_clip_id = None;
            }
        }
        if self
            .context_keyframe
            .is_some_and(|(cid, _)| self.project.find_clip(cid).is_none())
        {
            self.context_keyframe = None;
        }
        if let Some(mid) = self.context_marker_id {
            if !self.project.markers.iter().any(|m| m.id == mid) {
                self.context_marker_id = None;
            }
        }
        self.selected_media_ids
            .retain(|id| proj.find_asset(*id).is_some());
        if let Some(last) = self.media_last_selected_id {
            if self.project.find_asset(last).is_none() {
                self.media_last_selected_id = None;
            }
        }
        if let Some(drag_id) = self.dragging_asset_id {
            if self.project.find_asset(drag_id).is_none() {
                self.dragging_asset_id = None;
            }
        }
        if self
            .preview_text_drag
            .as_ref()
            .is_some_and(|d| self.project.find_clip(d.clip_id).is_none())
        {
            self.preview_text_drag = None;
        }
        if self
            .preview_clip_drag
            .as_ref()
            .is_some_and(|d| self.project.find_clip(d.clip_id).is_none())
        {
            self.preview_clip_drag = None;
        }
        if self
            .editing_preview_text
            .as_ref()
            .is_some_and(|e| self.project.find_clip(e.clip_id).is_none())
        {
            self.editing_preview_text = None;
        }
        let invalid_drag = match self.drag {
            TimelineDrag::MoveClip { clip_id, .. }
            | TimelineDrag::TrimLeft { clip_id, .. }
            | TimelineDrag::TrimRight { clip_id, .. }
            | TimelineDrag::AdjustVolume { clip_id, .. }
            | TimelineDrag::AdjustFadeIn { clip_id, .. }
            | TimelineDrag::AdjustFadeOut { clip_id, .. }
            | TimelineDrag::MoveKeyframe { clip_id, .. } => {
                self.project.find_clip(clip_id).is_none()
            }
            TimelineDrag::ResizeTrack { track_idx, .. }
            | TimelineDrag::ReorderTrack { track_idx, .. } => {
                track_idx >= self.project.tracks.len()
            }
            _ => false,
        };
        if invalid_drag {
            self.drag = TimelineDrag::None;
            self.snap_guide_us = None;
        }

        self.sync_project_specs_from_timeline();
        self.mark_dirty();
        if self.project.total_duration_us() == 0 {
            self.playhead_us = 0;
            self.stop_playback();
        } else {
            self.restart_audio_from_playhead();
        }
    }

    pub fn undo(&mut self) {
        self.inspector_edit_session = None;
        if let Some(prev) = self.history.undo(self.project.clone()) {
            let old_assets = snapshot_asset_fingerprints(&self.project);
            self.project = prev;
            self.after_history_restore(old_assets);
        }
    }

    pub fn redo(&mut self) {
        self.inspector_edit_session = None;
        if let Some(next) = self.history.redo(self.project.clone()) {
            let old_assets = snapshot_asset_fingerprints(&self.project);
            self.project = next;
            self.after_history_restore(old_assets);
        }
    }

    pub fn add_asset_at_track_time(&mut self, asset_id: Uuid, track_index: usize, start_us: TimeUs) {
        if self.project.find_asset(asset_id).is_none() {
            return;
        }
        let before = self.project.clone();
        match add_media_clip_to_track(&mut self.project, track_index, asset_id, start_us.max(0)) {
            Ok(clip_id) => {
                self.history.push(before);
                self.mark_dirty();
                self.select_single_clip(clip_id);
                self.ensure_asset_analyzed(asset_id);
                self.sync_project_specs_from_timeline();
                self.restart_audio_from_playhead();
            }
            Err(e) => {
                tracing::warn!("No se pudo insertar clip: {e}");
            }
        }
    }

    pub fn append_asset_to_timeline(&mut self, asset_id: Uuid) {
        let Some(asset) = self.project.find_asset(asset_id).cloned() else {
            return;
        };
        let expected_kind = match asset.kind {
            MediaKind::Audio => TrackKind::Audio,
            _ => TrackKind::Video,
        };
        let target_ti = self
            .project
            .first_track_index(expected_kind)
            .filter(|&ti| !self.project.tracks[ti].locked)
            .or_else(|| {
                self.project
                    .tracks
                    .iter()
                    .position(|t| t.kind == expected_kind && !t.locked)
            });
        let Some(track_idx) = target_ti else {
            tracing::warn!("No hay una pista desbloqueada disponible para este medio");
            return;
        };

        let before = self.project.clone();
        match append_media_clip(&mut self.project, track_idx, asset_id) {
            Ok(clip_id) => {
                self.history.push(before);
                self.mark_dirty();
                self.select_single_clip(clip_id);
                self.ensure_asset_analyzed(asset_id);
                self.sync_project_specs_from_timeline();
                self.restart_audio_from_playhead();
            }
            Err(e) => {
                tracing::warn!("No se pudo añadir clip: {e}");
            }
        }
    }

    pub fn add_text_preset_to_track(&mut self, track_idx: usize, label: &str, style: TextStyle) {
        let Some(track) = self.project.tracks.get(track_idx) else {
            return;
        };
        if track.kind != TrackKind::Text || track.locked {
            return;
        }
        let before = self.project.clone();
        match add_text_clip_to_track(
            &mut self.project,
            track_idx,
            label,
            style,
            self.playhead_us,
            secs_to_us(4.0),
        ) {
            Ok(clip_id) => {
                self.history.push(before);
                self.mark_dirty();
                self.select_single_clip(clip_id);
                self.left_tab = LeftTab::Inspector;
            }
            Err(e) => {
                tracing::warn!("Error al agregar título: {e}");
            }
        }
    }

    pub fn add_text_preset(&mut self, label: &str, style: TextStyle) {
        if let Some(ti) = self.project.first_track_index(TrackKind::Text) {
            self.add_text_preset_to_track(ti, label, style);
        }
    }

    pub fn close_gaps_and_focus_playhead(&mut self, track_idx: usize) {
        if !self.auto_close_gaps {
            return;
        }
        if self
            .project
            .tracks
            .get(track_idx)
            .is_none_or(|t| t.kind == TrackKind::Text)
        {
            return;
        }
        if let Ok(Some(new_start_us)) =
            close_gaps_and_first_shifted_start(&mut self.project, track_idx)
        {
            self.playhead_us = new_start_us.max(0);
            self.pending_keys.clear();
            if self.is_playing {
                self.restart_audio_from_playhead();
            }
        }
        yuicut_core::sync_transitions_on_track(&mut self.project, track_idx, self.auto_crossfade);
    }

    pub fn split_at_playhead(&mut self) {
        // Prefer selected clip if playhead is inside it; otherwise split any clip under playhead
        let target_id = if let Some(sel) = self.selected_clip_id {
            self.project
                .find_clip(sel)
                .filter(|(_, c)| c.contains_time(self.playhead_us))
                .map(|(_, c)| c.id)
        } else {
            None
        }
        .or_else(|| {
            self.project
                .tracks
                .iter()
                .filter(|t| !t.locked)
                .flat_map(|t| t.clips.iter())
                .find(|c| c.contains_time(self.playhead_us))
                .map(|c| c.id)
        });

        let Some(clip_id) = target_id else {
            return;
        };

        let clip_info = self
            .project
            .find_clip(clip_id)
            .map(|(ti, _)| ti);

        let before = self.project.clone();
        match split_clip_at(&mut self.project, clip_id, self.playhead_us) {
            Ok((_left_id, right_id)) => {
                self.history.push(before);
                self.mark_dirty();
                if let Some(ti) = clip_info {
                    self.close_gaps_and_focus_playhead(ti);
                }
                self.select_single_clip(right_id);
                self.restart_audio_from_playhead();
            }
            Err(e) => {
                tracing::warn!("No se pudo cortar: {e}");
            }
        }
    }

    pub fn delete_selected_clip(&mut self) {
        let mut to_delete: Vec<Uuid> = if !self.selected_clip_ids.is_empty() {
            self.selected_clip_ids.clone()
        } else if let Some(id) = self.selected_clip_id {
            vec![id]
        } else {
            return;
        };
        to_delete.retain(|id| self.project.find_clip(*id).is_some());
        if to_delete.is_empty() {
            self.clear_clip_selection();
            return;
        }

        let mut affected_tracks: Vec<usize> = Vec::new();
        for &clip_id in &to_delete {
            if let Some((ti, _)) = self.project.find_clip(clip_id) {
                if !affected_tracks.contains(&ti) {
                    affected_tracks.push(ti);
                }
            }
        }

        let before = self.project.clone();
        let mut deleted_any = false;
        for clip_id in to_delete {
            match delete_clip(&mut self.project, clip_id) {
                Ok(_) => {
                    deleted_any = true;
                    if self.context_clip_id == Some(clip_id) {
                        self.context_clip_id = None;
                    }
                    if self.context_keyframe.is_some_and(|(cid, _)| cid == clip_id) {
                        self.context_keyframe = None;
                    }
                    if self
                        .preview_text_drag
                        .as_ref()
                        .is_some_and(|d| d.clip_id == clip_id)
                    {
                        self.preview_text_drag = None;
                    }
                    if self
                        .preview_clip_drag
                        .as_ref()
                        .is_some_and(|d| d.clip_id == clip_id)
                    {
                        self.preview_clip_drag = None;
                    }
                    if self
                        .editing_preview_text
                        .as_ref()
                        .is_some_and(|e| e.clip_id == clip_id)
                    {
                        self.editing_preview_text = None;
                    }
                }
                Err(e) => {
                    tracing::warn!("No se pudo eliminar: {e}");
                }
            }
        }
        if deleted_any {
            self.history.push(before);
            self.mark_dirty();
            self.clear_clip_selection();
            for ti in affected_tracks {
                self.close_gaps_and_focus_playhead(ti);
                yuicut_core::sync_transitions_on_track(&mut self.project, ti, self.auto_crossfade);
            }
            self.sync_project_specs_from_timeline();
            self.restart_audio_from_playhead();
        }
    }

    pub fn detach_audio_from_clip(&mut self, clip_id: Uuid) {
        let before = self.project.clone();
        match detach_clip_audio(&mut self.project, clip_id) {
            Ok(audio_clip_id) => {
                self.history.push(before);
                self.mark_dirty();
                self.select_single_clip(audio_clip_id);
                self.restart_audio_from_playhead();
            }
            Err(e) => {
                tracing::warn!("No se pudo separar el audio: {e}");
            }
        }
    }

    pub fn reattach_audio_to_video(&mut self, video_clip_id: Uuid, audio_clip_id: Uuid) {
        let before = self.project.clone();
        match reattach_clip_audio(&mut self.project, video_clip_id, audio_clip_id) {
            Ok(vid) => {
                self.history.push(before);
                self.mark_dirty();
                self.select_single_clip(vid);
                self.context_clip_id = None;
                self.restart_audio_from_playhead();
            }
            Err(e) => {
                tracing::warn!("No se pudo unir audio y video: {e}");
            }
        }
    }

    pub fn add_track_at(&mut self, index: usize, kind: TrackKind) {
        self.push_undo_snapshot();
        insert_track_at(&mut self.project, index, kind);
    }

    pub fn delete_track_at(&mut self, index: usize) {
        let Some(track) = self.project.tracks.get(index) else {
            return;
        };
        let kind = track.kind;
        if self.project.tracks.iter().filter(|t| t.kind == kind).count() <= 1 {
            return;
        }
        let before = self.project.clone();
        match remove_track(&mut self.project, index) {
            Ok(removed) => {
                self.history.push(before);
                self.mark_dirty();
                if let Some(sel) = self.selected_clip_id {
                    if removed.clips.iter().any(|c| c.id == sel) {
                        self.selected_clip_id = None;
                        self.inspector_edit_session = None;
                    }
                }
                self.selected_clip_ids
                    .retain(|id| !removed.clips.iter().any(|c| c.id == *id));
                if let Some(ctx_id) = self.context_clip_id {
                    if self.project.find_clip(ctx_id).is_none() {
                        self.context_clip_id = None;
                    }
                }
                if self
                    .context_keyframe
                    .is_some_and(|(cid, _)| self.project.find_clip(cid).is_none())
                {
                    self.context_keyframe = None;
                }
                if self
                    .preview_text_drag
                    .as_ref()
                    .is_some_and(|d| self.project.find_clip(d.clip_id).is_none())
                {
                    self.preview_text_drag = None;
                }
                if self
                    .preview_clip_drag
                    .as_ref()
                    .is_some_and(|d| self.project.find_clip(d.clip_id).is_none())
                {
                    self.preview_clip_drag = None;
                }
                if self
                    .editing_preview_text
                    .as_ref()
                    .is_some_and(|e| self.project.find_clip(e.clip_id).is_none())
                {
                    self.editing_preview_text = None;
                }
                let invalid_drag = match self.drag {
                    TimelineDrag::MoveClip { clip_id, .. }
                    | TimelineDrag::TrimLeft { clip_id, .. }
                    | TimelineDrag::TrimRight { clip_id, .. }
                    | TimelineDrag::AdjustVolume { clip_id, .. }
                    | TimelineDrag::AdjustFadeIn { clip_id, .. }
                    | TimelineDrag::AdjustFadeOut { clip_id, .. }
                    | TimelineDrag::MoveKeyframe { clip_id, .. } => {
                        self.project.find_clip(clip_id).is_none()
                    }
                    TimelineDrag::ResizeTrack { track_idx, .. }
                    | TimelineDrag::ReorderTrack { track_idx, .. } => {
                        track_idx >= self.project.tracks.len()
                    }
                    _ => false,
                };
                if invalid_drag {
                    self.drag = TimelineDrag::None;
                    self.snap_guide_us = None;
                }
                self.sync_project_specs_from_timeline();
                self.restart_audio_from_playhead();
            }
            Err(e) => {
                tracing::warn!("No se pudo eliminar la pista: {e}");
            }
        }
    }

    pub fn move_track(&mut self, from_idx: usize, to_idx: usize) {
        if from_idx == to_idx
            || from_idx >= self.project.tracks.len()
            || to_idx >= self.project.tracks.len()
        {
            return;
        }
        let before = self.project.clone();
        if let Err(e) = move_track(&mut self.project, from_idx, to_idx) {
            tracing::warn!("No se pudo reordenar la pista: {e}");
        } else {
            self.history.push(before);
            self.mark_dirty();
            self.restart_audio_from_playhead();
        }
    }

    pub fn move_clip_group(&mut self, group_origins: &[(Uuid, TimeUs)], delta_us: TimeUs) {
        let mut min_origin: Option<TimeUs> = None;
        for &(cid, orig_start) in group_origins {
            if let Some((ti, _)) = self.project.find_clip(cid) {
                if !self.project.tracks[ti].locked {
                    min_origin = Some(min_origin.map_or(orig_start, |m| m.min(orig_start)));
                }
            }
        }
        let Some(min_start) = min_origin else {
            return;
        };
        let effective_delta = delta_us.max(-min_start);
        let mut affected_tracks = Vec::new();
        for &(cid, orig_start) in group_origins {
            let locked = self
                .project
                .find_clip(cid)
                .is_none_or(|(ti, _)| self.project.tracks[ti].locked);
            if locked {
                continue;
            }
            if let Some((ti, clip)) = self.project.find_clip_mut(cid) {
                clip.timeline_start_us = (orig_start + effective_delta).max(0);
                if !affected_tracks.contains(&ti) {
                    affected_tracks.push(ti);
                }
            }
        }
        for ti in affected_tracks {
            self.project.tracks[ti]
                .clips
                .sort_by_key(|c| c.timeline_start_us);
            yuicut_core::sync_track_transitions(&mut self.project.tracks[ti], self.auto_crossfade);
        }
    }

    pub fn import_srt(&mut self, path: &std::path::Path) -> Result<usize, String> {
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let cues = yuicut_core::parse_srt(&content);
        if cues.is_empty() {
            return Ok(0);
        }
        let before = self.project.clone();
        let track_idx = self
            .project
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Text && !t.locked)
            .unwrap_or_else(|| yuicut_core::insert_track_at(&mut self.project, 0, TrackKind::Text));

        let mut added = 0usize;
        for cue in &cues {
            let mut style = TextStyle::title_center(&cue.text);
            style.pos_x = 0.5;
            style.pos_y = 0.88;
            style.font_size = 40.0;
            style.outline_width = 2.5;
            style.bg_enabled = false;

            let label = cue
                .text
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(|l| {
                    let mut chars = l.chars();
                    let short: String = chars.by_ref().take(24).collect();
                    if chars.next().is_some() {
                        format!("{short}...")
                    } else {
                        short
                    }
                })
                .unwrap_or_else(|| "Subtitle".to_string());

            let duration_us = (cue.end_us - cue.start_us).max(yuicut_core::MIN_CLIP_DURATION_US);
            if yuicut_core::add_text_clip_to_track(
                &mut self.project,
                track_idx,
                label,
                style,
                cue.start_us,
                duration_us,
            )
            .is_ok()
            {
                added += 1;
            }
        }
        if added > 0 {
            self.history.push(before);
            self.mark_dirty();
        } else {
            self.project = before;
        }
        Ok(added)
    }

    pub fn export_srt(&self, path: &std::path::Path) -> Result<usize, String> {
        let mut cues: Vec<yuicut_core::SrtCue> = Vec::new();
        for track in &self.project.tracks {
            if track.hidden || track.kind != TrackKind::Text {
                continue;
            }
            for clip in &track.clips {
                if let ClipContent::Text(style) = &clip.content {
                    cues.push(yuicut_core::SrtCue {
                        start_us: clip.timeline_start_us,
                        end_us: clip.timeline_end_us(),
                        text: style.text.clone(),
                    });
                }
            }
        }
        cues.sort_by_key(|c| (c.start_us, c.end_us));
        let content = yuicut_core::format_srt(&cues);
        std::fs::write(path, content).map_err(|e| e.to_string())?;
        Ok(cues.len())
    }

    pub fn insert_freeze_frame(&mut self, clip_id: Uuid) -> Result<Uuid, String> {
        const FREEZE_DUR_US: TimeUs = 3_000_000;

        self.finish_startup_probe_blocking();
        if !self.ffmpeg_ready {
            return Err("FFmpeg unavailable".to_string());
        }

        let (track_idx, clip) = self
            .project
            .find_clip(clip_id)
            .ok_or_else(|| "Clip not found".to_string())?;
        let track = &self.project.tracks[track_idx];
        if track.kind != TrackKind::Video {
            return Err("Freeze frame is only supported on video tracks".to_string());
        }
        if track.locked {
            return Err("Track is locked".to_string());
        }
        let asset_id = clip
            .asset_id()
            .ok_or_else(|| "Clip has no media asset".to_string())?;
        let asset = self
            .project
            .find_asset(asset_id)
            .ok_or_else(|| "Media asset not found".to_string())?;
        if asset.kind != MediaKind::Video {
            return Err("Freeze frame requires a video asset".to_string());
        }
        if self.is_asset_missing(asset_id) {
            return Err("Media asset is missing".to_string());
        }
        if !clip.contains_time(self.playhead_us) {
            return Err("Playhead is not inside the selected clip".to_string());
        }

        let asset_path = asset.path.clone();
        let asset_name = asset.name.clone();
        let asset_w = asset.width;
        let asset_h = asset.height;
        let asset_fps = asset.fps;
        let clip_start = clip.timeline_start_us;
        let clip_end = clip.timeline_end_us();
        let clip_source_in = clip.source_in_us;
        let clip_opacity = clip.opacity;
        let clip_audio_detached = clip.audio_detached;
        let clip_transform = clip.transform;
        let clip_color = clip.color_adjust;
        let src_time_us = clip.source_time_at(self.playhead_us);

        let companion_audio: Option<(usize, Uuid)> = if clip_audio_detached {
            self.project
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| t.kind == TrackKind::Audio && !t.locked)
                .find_map(|(ti, t)| {
                    t.clips
                        .iter()
                        .find(|c| {
                            c.asset_id() == Some(asset_id)
                                && (c.timeline_start_us - clip_start).abs() <= 1_000
                                && (c.timeline_end_us() - clip_end).abs() <= 1_000
                                && (c.source_in_us - clip_source_in).abs() <= 1_000
                        })
                        .map(|c| (ti, c.id))
                })
        } else {
            None
        };

        let freeze_id = Uuid::new_v4();
        let png_path = crate::state::persistence::default_media_cache_dir()
            .join(format!("freeze_{freeze_id}.png"));

        self.backend
            .extract_video_frame_png(&asset_path, src_time_us, &png_path)
            .map_err(|e| e.to_string())?;

        self.stop_playback();
        let before = self.project.clone();

        let freeze_asset = MediaAsset {
            id: freeze_id,
            name: format!("{asset_name} (Freeze)"),
            path: png_path.clone(),
            kind: MediaKind::Image,
            duration_us: FREEZE_DUR_US,
            width: asset_w,
            height: asset_h,
            fps: asset_fps,
            has_video: true,
            has_audio: false,
            modified_at_secs: std::fs::metadata(&png_path)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
        };
        self.project.assets.push(freeze_asset.clone());

        enum FreezeInsertMode {
            SplitAtPlayhead,
            BeforeClip,
            AfterClip,
        }
        let mode = if self.playhead_us >= clip_start + MIN_CLIP_DURATION_US
            && self.playhead_us <= clip_end - MIN_CLIP_DURATION_US
        {
            FreezeInsertMode::SplitAtPlayhead
        } else if (self.playhead_us - clip_start).abs() <= (clip_end - self.playhead_us).abs() {
            FreezeInsertMode::BeforeClip
        } else {
            FreezeInsertMode::AfterClip
        };

        let insert_at = match mode {
            FreezeInsertMode::SplitAtPlayhead => {
                let (left_id, right_id) =
                    match yuicut_core::split_clip_at(&mut self.project, clip_id, self.playhead_us) {
                        Ok(pair) => pair,
                        Err(e) => {
                            self.project = before;
                            return Err(e.to_string());
                        }
                    };
                for c in &mut self.project.tracks[track_idx].clips {
                    if c.id == right_id
                        || (c.id != left_id
                            && (c.timeline_start_us >= self.playhead_us
                                || (c.timeline_start_us > clip_start
                                    && c.timeline_end_us() > self.playhead_us)))
                    {
                        c.timeline_start_us += FREEZE_DUR_US;
                    }
                }
                self.playhead_us
            }
            FreezeInsertMode::BeforeClip => {
                for c in &mut self.project.tracks[track_idx].clips {
                    if c.timeline_start_us >= clip_start {
                        c.timeline_start_us += FREEZE_DUR_US;
                    }
                }
                clip_start
            }
            FreezeInsertMode::AfterClip => {
                for c in &mut self.project.tracks[track_idx].clips {
                    if c.id != clip_id
                        && (c.timeline_start_us >= clip_end
                            || (c.timeline_start_us > clip_start
                                && c.timeline_end_us() > clip_end))
                    {
                        c.timeline_start_us += FREEZE_DUR_US;
                    }
                }
                clip_end
            }
        };
        self.project.tracks[track_idx]
            .clips
            .sort_by_key(|c| c.timeline_start_us);

        let new_clip_id = match yuicut_core::add_media_clip_to_track(
            &mut self.project,
            track_idx,
            freeze_id,
            insert_at,
        ) {
            Ok(id) => id,
            Err(e) => {
                self.project = before;
                return Err(e.to_string());
            }
        };

        if let Some((_, new_clip)) = self.project.find_clip_mut(new_clip_id) {
            new_clip.duration_us = FREEZE_DUR_US;
            new_clip.opacity = clip_opacity;
            new_clip.transform = clip_transform;
            new_clip.color_adjust = clip_color;
        }

        if let Some((a_ti, a_clip_id)) = companion_audio {
            match mode {
                FreezeInsertMode::SplitAtPlayhead => {
                    if let Ok((a_left_id, a_right_id)) =
                        yuicut_core::split_clip_at(&mut self.project, a_clip_id, self.playhead_us)
                    {
                        for c in &mut self.project.tracks[a_ti].clips {
                            if c.id == a_right_id
                                || (c.id != a_left_id
                                    && (c.timeline_start_us >= self.playhead_us
                                        || (c.timeline_start_us > clip_start
                                            && c.timeline_end_us() > self.playhead_us)))
                            {
                                c.timeline_start_us += FREEZE_DUR_US;
                            }
                        }
                    }
                }
                FreezeInsertMode::BeforeClip => {
                    for c in &mut self.project.tracks[a_ti].clips {
                        if c.timeline_start_us >= clip_start {
                            c.timeline_start_us += FREEZE_DUR_US;
                        }
                    }
                }
                FreezeInsertMode::AfterClip => {
                    for c in &mut self.project.tracks[a_ti].clips {
                        if c.id != a_clip_id
                            && (c.timeline_start_us >= clip_end
                                || (c.timeline_start_us > clip_start
                                    && c.timeline_end_us() > clip_end))
                        {
                            c.timeline_start_us += FREEZE_DUR_US;
                        }
                    }
                }
            }
            self.project.tracks[a_ti]
                .clips
                .sort_by_key(|c| c.timeline_start_us);
            yuicut_core::sync_transitions_on_track(&mut self.project, a_ti, self.auto_crossfade);
        }

        yuicut_core::sync_transitions_on_track(&mut self.project, track_idx, self.auto_crossfade);
        self.history.push(before);
        self.queue_thumbnail(freeze_asset);
        self.select_single_clip(new_clip_id);
        self.ensure_asset_analyzed(freeze_id);
        self.mark_dirty();

        Ok(new_clip_id)
    }

    pub fn ripple_delete_selected_clips(&mut self) {
        let mut ids: Vec<Uuid> = if !self.selected_clip_ids.is_empty() {
            self.selected_clip_ids.clone()
        } else if let Some(id) = self.selected_clip_id {
            vec![id]
        } else {
            return;
        };
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        let before = self.project.clone();
        let deleted = yuicut_core::ops::ripple_delete_clips(&mut self.project, &ids);
        if deleted > 0 {
            self.history.push(before);
            self.mark_dirty();
            self.clear_clip_selection();
            if self
                .context_clip_id
                .is_some_and(|cid| self.project.find_clip(cid).is_none())
            {
                self.context_clip_id = None;
            }
            if self
                .context_keyframe
                .is_some_and(|(cid, _)| self.project.find_clip(cid).is_none())
            {
                self.context_keyframe = None;
            }
            if self
                .preview_text_drag
                .as_ref()
                .is_some_and(|d| self.project.find_clip(d.clip_id).is_none())
            {
                self.preview_text_drag = None;
            }
            if self
                .preview_clip_drag
                .as_ref()
                .is_some_and(|d| self.project.find_clip(d.clip_id).is_none())
            {
                self.preview_clip_drag = None;
            }
            if self
                .editing_preview_text
                .as_ref()
                .is_some_and(|e| self.project.find_clip(e.clip_id).is_none())
            {
                self.editing_preview_text = None;
            }
            self.sync_project_specs_from_timeline();
            self.restart_audio_from_playhead();
        }
    }

    pub fn close_gap_at(&mut self, track_idx: usize, time_us: TimeUs) {
        let before = self.project.clone();
        if let Ok(shift) = yuicut_core::ops::close_gap_at(&mut self.project, track_idx, time_us) {
            if shift > 0 {
                self.history.push(before);
                self.mark_dirty();
                self.restart_audio_from_playhead();
            }
        }
    }

    fn target_clip_under_playhead(&self) -> Option<Uuid> {
        let playhead = self.playhead_us;
        let matches_playhead = |cid: Uuid| -> Option<Uuid> {
            self.project.find_clip(cid).and_then(|(ti, clip)| {
                (!self.project.tracks[ti].locked
                    && clip.timeline_start_us < playhead
                    && playhead < clip.timeline_end_us())
                .then_some(cid)
            })
        };
        if let Some(sel) = self.selected_clip_id {
            if let Some(id) = matches_playhead(sel) {
                return Some(id);
            }
        }
        for &cid in &self.selected_clip_ids {
            if let Some(id) = matches_playhead(cid) {
                return Some(id);
            }
        }
        self.project
            .tracks
            .iter()
            .filter(|t| !t.locked)
            .flat_map(|t| t.clips.iter())
            .find(|c| c.timeline_start_us < playhead && playhead < c.timeline_end_us())
            .map(|c| c.id)
    }

    pub fn trim_start_at_playhead_q(&mut self) {
        let Some(clip_id) = self.target_clip_under_playhead() else {
            return;
        };
        let before = self.project.clone();
        if let Ok(delta) =
            yuicut_core::ops::trim_clip_start_to_playhead(&mut self.project, clip_id, self.playhead_us, true)
        {
            if delta > 0 {
                self.history.push(before);
                self.mark_dirty();
                self.playhead_us = self.playhead_us.saturating_sub(delta);
                self.sync_project_specs_from_timeline();
                self.restart_audio_from_playhead();
            }
        }
    }

    pub fn trim_end_at_playhead_w(&mut self) {
        let Some(clip_id) = self.target_clip_under_playhead() else {
            return;
        };
        let before = self.project.clone();
        if let Ok(delta) =
            yuicut_core::ops::trim_clip_end_to_playhead(&mut self.project, clip_id, self.playhead_us, true)
        {
            if delta > 0 {
                self.history.push(before);
                self.mark_dirty();
                self.sync_project_specs_from_timeline();
                self.restart_audio_from_playhead();
            }
        }
    }

    pub fn jump_to_adjacent_edit_point(&mut self, forward: bool) {
        self.stop_playback();
        if let Some(target) =
            yuicut_core::ops::adjacent_edit_point(&self.project, self.playhead_us, forward)
        {
            self.playhead_us = target;
            self.egui_ctx.request_repaint();
        }
    }

    pub fn copy_clip_attributes(&mut self) {
        let Some(cid) = self.selected_clip_id else {
            return;
        };
        if let Some((_, clip)) = self.project.find_clip(cid) {
            self.clipboard_attributes = Some(clip.extract_attributes());
        }
    }

    pub fn paste_clip_attributes(&mut self) {
        let Some(attrs) = self.clipboard_attributes.clone() else {
            return;
        };
        let ids: Vec<Uuid> = if !self.selected_clip_ids.is_empty() {
            self.selected_clip_ids.clone()
        } else if let Some(id) = self.selected_clip_id {
            vec![id]
        } else {
            return;
        };
        let before = self.project.clone();
        let mut changed = false;
        for cid in ids {
            let unlocked = self
                .project
                .find_clip(cid)
                .is_some_and(|(ti, _)| !self.project.tracks[ti].locked);
            if unlocked {
                if let Some((_, clip)) = self.project.find_clip_mut(cid) {
                    clip.apply_attributes(&attrs);
                    changed = true;
                }
            }
        }
        if changed && self.project != before {
            self.history.push(before);
            self.mark_dirty();
            self.restart_audio_from_playhead();
        }
    }

    pub fn is_whisper_running(&self) -> bool {
        self.whisper_running
    }

    pub fn cancel_whisper_subtitles(&mut self) {
        if let Some(cancel) = self.whisper_cancel.take() {
            cancel.cancel();
        }
        self.whisper_rx = None;
        self.whisper_running = false;
        self.whisper_status = None;
    }

    pub fn clip_has_transcribable_audio(&self, clip_id: Uuid) -> bool {
        let Some((track_idx, clip)) = self.project.find_clip(clip_id) else {
            return false;
        };
        let track = &self.project.tracks[track_idx];
        let Some(asset_id) = clip.asset_id() else {
            return false;
        };
        if self.is_asset_missing(asset_id) {
            return false;
        }
        let Some(asset) = self.project.find_asset(asset_id) else {
            return false;
        };
        asset.has_audio && !(track.kind == TrackKind::Video && clip.audio_detached)
    }

    pub fn find_default_whisper_clip_id(&self) -> Option<Uuid> {
        if let Some(sel) = self.selected_clip_id {
            if self.clip_has_transcribable_audio(sel) {
                return Some(sel);
            }
        }
        for track in self.project.tracks.iter().filter(|t| !t.locked) {
            for clip in &track.clips {
                if self.clip_has_transcribable_audio(clip.id) {
                    return Some(clip.id);
                }
            }
        }
        for track in &self.project.tracks {
            for clip in &track.clips {
                if self.clip_has_transcribable_audio(clip.id) {
                    return Some(clip.id);
                }
            }
        }
        None
    }

    pub fn generate_subtitles_for_clip(&mut self, clip_id: Uuid) {
        if self.whisper_running {
            return;
        }

        let Some((track_idx, clip)) = self.project.find_clip(clip_id) else {
            self.whisper_status = Some(self.t().whisper_err_no_audio.to_string());
            return;
        };
        let track = &self.project.tracks[track_idx];
        let Some(asset_id) = clip.asset_id() else {
            self.whisper_status = Some(self.t().whisper_err_no_audio.to_string());
            return;
        };
        if self.is_asset_missing(asset_id) {
            self.whisper_status = Some(self.t().whisper_err_no_audio.to_string());
            return;
        }
        let Some(asset) = self.project.find_asset(asset_id) else {
            self.whisper_status = Some(self.t().whisper_err_no_audio.to_string());
            return;
        };
        if !asset.has_audio || (track.kind == TrackKind::Video && clip.audio_detached) {
            self.whisper_status = Some(self.t().whisper_err_no_audio.to_string());
            return;
        }

        let cli_path = self
            .prefs
            .whisper_cli_path
            .clone()
            .filter(|p| p.is_file())
            .or_else(yuicut_media::discover_whisper_cli);
        let model_path = self
            .prefs
            .whisper_model_path
            .clone()
            .filter(|p| p.is_file());

        let (Some(cli_path), Some(model_path)) = (cli_path, model_path) else {
            self.whisper_status = Some(self.t().whisper_err_missing_config.to_string());
            self.preferences_modal_open = true;
            return;
        };

        let clip_start_us = clip.timeline_start_us;
        let clip_dur_us = clip.duration_us;
        let speed = clip.effective_speed();
        let source_in_us = clip.source_in_us;
        let src_dur_us = ((clip_dur_us as f64) * (speed as f64)).round() as TimeUs;
        let input_path = asset.path.clone();

        self.finish_startup_probe_blocking();
        if !self.ffmpeg_ready {
            self.whisper_status = Some(self.t().export_err_no_ffmpeg.to_string());
            return;
        }
        let ffmpeg_path = self.backend.ffmpeg_path.clone();

        let job_id = Uuid::new_v4();
        let cache_dir = crate::state::persistence::default_media_cache_dir();
        let wav_path = cache_dir.join(format!("whisper_tmp_{job_id}.wav"));
        let out_prefix = cache_dir.join(format!("whisper_tmp_{job_id}"));

        let config = yuicut_media::WhisperConfig {
            cli_path,
            model_path,
            language: self.prefs.whisper_language.clone(),
        };

        let cancel = ExportCancelHandle::new();
        let (tx, rx) = crossbeam_channel::bounded(1);
        let project_gen = self.project_gen;
        let ctx = self.egui_ctx.clone();

        self.whisper_rx = Some(rx);
        self.whisper_cancel = Some(cancel.clone());
        self.whisper_running = true;
        self.whisper_status = Some(self.t().whisper_status_running.to_string());

        let _ = thread::Builder::new()
            .name("yuicut-whisper".into())
            .spawn(move || {
                let event = match yuicut_media::extract_audio_16k_wav(
                    &ffmpeg_path,
                    &input_path,
                    source_in_us,
                    src_dur_us,
                    &wav_path,
                    &cancel,
                ) {
                    Ok(()) => match yuicut_media::run_whisper_to_srt(
                        &config,
                        &wav_path,
                        &out_prefix,
                        &cancel,
                    ) {
                        Ok(srt) => {
                            if cancel.is_cancelled() {
                                WhisperEvent::Cancelled { project_gen }
                            } else {
                                WhisperEvent::Finished {
                                    clip_start_us,
                                    clip_dur_us,
                                    speed,
                                    project_gen,
                                    srt,
                                }
                            }
                        }
                        Err(e) => {
                            if cancel.is_cancelled() || e.to_string() == "Cancelled" {
                                WhisperEvent::Cancelled { project_gen }
                            } else {
                                WhisperEvent::Failed {
                                    project_gen,
                                    message: e.to_string(),
                                }
                            }
                        }
                    },
                    Err(e) => {
                        if cancel.is_cancelled() || e.to_string() == "Cancelled" {
                            WhisperEvent::Cancelled { project_gen }
                        } else {
                            WhisperEvent::Failed {
                                project_gen,
                                message: e.to_string(),
                            }
                        }
                    }
                };
                let _ = tx.send(event);
                ctx.request_repaint();
            });
    }
}
