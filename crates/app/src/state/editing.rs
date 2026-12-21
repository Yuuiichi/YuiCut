use super::*;

impl YuiCutApp {
    pub fn commit_inspector_edit(
        &mut self,
        clip_id: Uuid,
        edited: Clip,
        discrete: bool,
        continuous_key: Option<&'static str>,
        audio_needs_restart: bool,
    ) {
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
            self.clipboard_clips = copied;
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
        self.push_undo_snapshot();

        let mut new_ids = Vec::new();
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
            let offset = (pasted.timeline_start_us - min_start).max(0);
            pasted.timeline_start_us = target_base + offset;
            let pasted_id = pasted.id;
            let track = &mut self.project.tracks[ti];
            track.clips.push(pasted);
            track.clips.sort_by_key(|c| c.timeline_start_us);
            new_ids.push(pasted_id);
        }

        if !new_ids.is_empty() {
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
        for (ti, clip) in items {
            let mut dup = clip.clone();
            dup.id = Uuid::new_v4();
            dup.timeline_start_us = clip.timeline_end_us();
            let dup_id = dup.id;
            let track = &mut self.project.tracks[ti];
            track.clips.push(dup);
            track.clips.sort_by_key(|c| c.timeline_start_us);
            new_ids.push(dup_id);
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
            self.export_modal.export_range_only = false;
            self.mark_dirty();
        }
    }

    pub fn push_undo_snapshot(&mut self) {
        self.history.push(self.project.clone());
        self.mark_dirty();
    }

    pub fn undo(&mut self) {
        self.inspector_edit_session = None;
        if let Some(prev) = self.history.undo(self.project.clone()) {
            self.project = prev;
            self.refresh_missing_assets();
            self.ensure_timeline_assets_analyzed();
            self.mark_dirty();
            self.restart_audio_from_playhead();
        }
    }

    pub fn redo(&mut self) {
        self.inspector_edit_session = None;
        if let Some(next) = self.history.redo(self.project.clone()) {
            self.project = next;
            self.refresh_missing_assets();
            self.ensure_timeline_assets_analyzed();
            self.mark_dirty();
            self.restart_audio_from_playhead();
        }
    }

    pub fn add_asset_at_track_time(&mut self, asset_id: Uuid, track_index: usize, start_us: TimeUs) {
        if self.project.find_asset(asset_id).is_none() {
            return;
        }
        self.push_undo_snapshot();
        match add_media_clip_to_track(&mut self.project, track_index, asset_id, start_us.max(0)) {
            Ok(clip_id) => {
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

        self.push_undo_snapshot();
        match append_media_clip(&mut self.project, track_idx, asset_id) {
            Ok(clip_id) => {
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
        self.push_undo_snapshot();
        match add_text_clip_to_track(
            &mut self.project,
            track_idx,
            label,
            style,
            self.playhead_us,
            secs_to_us(4.0),
        ) {
            Ok(clip_id) => {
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
        if let Ok(Some(new_start_us)) =
            close_gaps_and_first_shifted_start(&mut self.project, track_idx)
        {
            self.playhead_us = new_start_us.max(0);
            self.pending_keys.clear();
            if self.is_playing {
                self.playback_anchor = Some((Instant::now(), self.playhead_us));
                self.stop_all_video_streams();
            }
        }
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

        self.push_undo_snapshot();
        match split_clip_at(&mut self.project, clip_id, self.playhead_us) {
            Ok((_left_id, right_id)) => {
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

        self.push_undo_snapshot();
        let mut deleted_any = false;
        for clip_id in to_delete {
            match delete_clip(&mut self.project, clip_id) {
                Ok(_) => {
                    deleted_any = true;
                    if self.context_clip_id == Some(clip_id) {
                        self.context_clip_id = None;
                    }
                    if self
                        .preview_text_drag
                        .as_ref()
                        .is_some_and(|d| d.clip_id == clip_id)
                    {
                        self.preview_text_drag = None;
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
            self.clear_clip_selection();
            for ti in affected_tracks {
                self.close_gaps_and_focus_playhead(ti);
            }
            self.sync_project_specs_from_timeline();
            self.restart_audio_from_playhead();
        }
    }

    pub fn detach_audio_from_clip(&mut self, clip_id: Uuid) {
        self.push_undo_snapshot();
        match detach_clip_audio(&mut self.project, clip_id) {
            Ok(audio_clip_id) => {
                self.select_single_clip(audio_clip_id);
                self.restart_audio_from_playhead();
            }
            Err(e) => {
                tracing::warn!("No se pudo separar el audio: {e}");
            }
        }
    }

    pub fn reattach_audio_to_video(&mut self, video_clip_id: Uuid, audio_clip_id: Uuid) {
        self.push_undo_snapshot();
        match reattach_clip_audio(&mut self.project, video_clip_id, audio_clip_id) {
            Ok(vid) => {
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
        self.push_undo_snapshot();
        match remove_track(&mut self.project, index) {
            Ok(removed) => {
                if let Some(sel) = self.selected_clip_id {
                    if removed.clips.iter().any(|c| c.id == sel) {
                        self.selected_clip_id = None;
                    }
                }
                self.selected_clip_ids
                    .retain(|id| !removed.clips.iter().any(|c| c.id == *id));
                if self
                    .preview_text_drag
                    .as_ref()
                    .is_some_and(|d| self.project.find_clip(d.clip_id).is_none())
                {
                    self.preview_text_drag = None;
                }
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
        self.push_undo_snapshot();
        if let Err(e) = move_track(&mut self.project, from_idx, to_idx) {
            tracing::warn!("No se pudo reordenar la pista: {e}");
        } else {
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
        }
    }
}
