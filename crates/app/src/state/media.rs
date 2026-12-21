use super::*;

impl YuiCutApp {
    pub fn refresh_missing_assets(&mut self) {
        self.missing_asset_ids.clear();
        for asset in &self.project.assets {
            if !asset.path.exists() {
                self.missing_asset_ids.insert(asset.id);
            }
        }
    }

    pub fn is_asset_missing(&self, asset_id: Uuid) -> bool {
        self.missing_asset_ids.contains(&asset_id)
    }

    pub fn missing_timeline_assets(&self) -> Vec<MediaAsset> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for track in &self.project.tracks {
            for clip in &track.clips {
                if let Some(id) = clip.asset_id() {
                    if self.missing_asset_ids.contains(&id) && seen.insert(id) {
                        if let Some(asset) = self.project.find_asset(id) {
                            out.push(asset.clone());
                        }
                    }
                }
            }
        }
        out
    }

    pub fn relink_missing_asset(&mut self, asset_id: Uuid, new_path: PathBuf) -> usize {
        if !new_path.exists() {
            return 0;
        }
        let mut relinked_ids = Vec::new();
        let new_dir = new_path.parent().map(|p| p.to_path_buf());

        let needs_primary_relink = self.project.find_asset(asset_id).is_some();
        if !needs_primary_relink {
            return 0;
        }

        self.push_undo_snapshot();

        if let Some(asset) = self.project.assets.iter_mut().find(|a| a.id == asset_id) {
            asset.path = new_path.clone();
            asset.modified_at_secs = std::fs::metadata(&new_path)
                .ok()
                .and_then(|m| m.modified().ok().or_else(|| m.created().ok()))
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            relinked_ids.push(asset_id);
        }

        if let Some(dir) = new_dir {
            for asset in &mut self.project.assets {
                if asset.id == asset_id || asset.path.exists() {
                    continue;
                }
                let file_name = asset
                    .path
                    .file_name()
                    .map(|n| n.to_os_string())
                    .unwrap_or_else(|| std::ffi::OsString::from(&asset.name));
                let candidate = dir.join(file_name);
                if candidate.exists() {
                    asset.path = candidate.clone();
                    asset.modified_at_secs = std::fs::metadata(&candidate)
                        .ok()
                        .and_then(|m| m.modified().ok().or_else(|| m.created().ok()))
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs());
                    relinked_ids.push(asset.id);
                }
            }
        }

        for id in &relinked_ids {
            self.missing_asset_ids.remove(id);
            if let Some(tex) = self.thumb_textures.remove(id) {
                self.retire_texture(tex);
            }
            if let Some(frames) = self.filmstrip_textures.remove(id) {
                for (_, tex) in frames {
                    self.retire_texture(tex);
                }
            }
            self.audio_waveforms.remove(id);
            self.analyzed_asset_ids.remove(id);
            self.frame_cache.remove_asset(*id);
            if let Some(asset) = self.project.find_asset(*id).cloned() {
                self.queue_thumbnail(asset);
            }
        }

        self.ensure_timeline_assets_analyzed();
        self.pending_keys.clear();
        self.mark_dirty();
        self.restart_audio_from_playhead();
        relinked_ids.len()
    }

    pub fn queue_thumbnail(&self, asset: MediaAsset) {
        let _ = self.import_job_tx.send(ImportJob::ThumbOnly(asset));
    }

    pub fn ensure_asset_analyzed(&mut self, asset_id: Uuid) {
        if self.analyzed_asset_ids.contains(&asset_id) || self.missing_asset_ids.contains(&asset_id)
        {
            return;
        }
        if let Some(asset) = self.project.find_asset(asset_id).cloned() {
            self.analyzed_asset_ids.insert(asset_id);
            let _ = self.asset_job_tx.send(asset);
        }
    }

    pub fn ensure_timeline_assets_analyzed(&mut self) {
        let ids: Vec<Uuid> = self
            .project
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter_map(|c| c.asset_id())
            .collect();
        for id in ids {
            self.ensure_asset_analyzed(id);
        }
    }

    pub fn import_paths(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        let mut queued = 0usize;
        for path in paths {
            if path.is_dir() {
                continue;
            }
            if self.import_job_tx.send(ImportJob::ProbeAndThumb(path)).is_ok() {
                queued += 1;
            }
        }
        if queued > 0 {
            self.pending_imports += queued;
            ctx.request_repaint();
            tracing::info!("Encolados {queued} archivo(s) para importación en paralelo");
        }
    }

    /// Defers dropping `egui::TextureHandle` for 3 frames so `wgpu` never destroys
    /// a GPU texture that was referenced by a command buffer or frame in flight.
    pub fn retire_texture(&mut self, tex: TextureHandle) {
        self.retired_textures.push((3, tex));
    }

    pub fn retire_all_media_textures(&mut self) {
        let thumbs: Vec<_> = self.thumb_textures.drain().map(|(_, tex)| tex).collect();
        for tex in thumbs {
            self.retire_texture(tex);
        }
        let strips: Vec<_> = self.filmstrip_textures.drain().map(|(_, list)| list).collect();
        for list in strips {
            for (_, tex) in list {
                self.retire_texture(tex);
            }
        }
        self.audio_waveforms.clear();
        self.analyzed_asset_ids.clear();
        self.clear_preview_textures();
    }

    pub fn sync_project_specs_from_timeline(&mut self) {
        if let Some((w, h, fps)) = self.project.primary_video_specs() {
            self.project.width = w;
            self.project.height = h;
            self.project.fps = fps;
        }
    }

    pub fn delete_media_assets(&mut self, asset_ids: Vec<Uuid>) {
        if asset_ids.is_empty() {
            return;
        }
        self.push_undo_snapshot();

        let affected_tracks: Vec<usize> = self
            .project
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(ti, track)| {
                track
                    .clips
                    .iter()
                    .any(|c| c.asset_id().is_some_and(|id| asset_ids.contains(&id)))
                    .then_some(ti)
            })
            .collect();

        let removed = remove_media_assets(&mut self.project, &asset_ids);
        if self.auto_close_gaps {
            for ti in affected_tracks {
                let _ = close_gaps_on_track(&mut self.project, ti);
            }
        }

        for id in &asset_ids {
            if let Some(tex) = self.thumb_textures.remove(id) {
                self.retire_texture(tex);
            }
            if let Some(frames) = self.filmstrip_textures.remove(id) {
                for (_, tex) in frames {
                    self.retire_texture(tex);
                }
            }
            self.audio_waveforms.remove(id);
            self.analyzed_asset_ids.remove(id);
            self.frame_cache.remove_asset(*id);
        }

        self.pending_keys.retain(|k| !asset_ids.contains(&k.asset_id));
        let mut retired = Vec::new();
        self.preview_textures.retain(|_, pt| {
            let drop_it = pt
                .current_key()
                .is_some_and(|k| asset_ids.contains(&k.asset_id))
                || self.project.total_duration_us() == 0;
            if drop_it {
                if let Some(h) = pt.take_handle() {
                    retired.push(h);
                }
                false
            } else {
                true
            }
        });
        for h in retired {
            self.retire_texture(h);
        }
        self.video_streams.retain(|_, stream| {
            let drop_it = stream
                .active_key()
                .is_some_and(|k| asset_ids.contains(&k.asset_id));
            if drop_it {
                stream.stop();
                false
            } else {
                true
            }
        });

        self.selected_media_ids.retain(|id| !asset_ids.contains(id));
        if let Some(last) = self.media_last_selected_id {
            if asset_ids.contains(&last) {
                self.media_last_selected_id = None;
            }
        }
        if let Some(drag_id) = self.dragging_asset_id {
            if asset_ids.contains(&drag_id) {
                self.dragging_asset_id = None;
            }
        }
        if let Some(sel) = self.selected_clip_id {
            if self.project.find_clip(sel).is_none() {
                self.selected_clip_id = None;
            }
        }
        let proj = &self.project;
        self.selected_clip_ids.retain(|id| proj.find_clip(*id).is_some());
        if let Some(ctx_id) = self.context_clip_id {
            if self.project.find_clip(ctx_id).is_none() {
                self.context_clip_id = None;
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
        let drag_clip_id = match self.drag {
            TimelineDrag::MoveClip { clip_id, .. }
            | TimelineDrag::TrimLeft { clip_id, .. }
            | TimelineDrag::TrimRight { clip_id, .. }
            | TimelineDrag::AdjustVolume { clip_id, .. }
            | TimelineDrag::AdjustFadeIn { clip_id, .. }
            | TimelineDrag::AdjustFadeOut { clip_id, .. } => Some(clip_id),
            _ => None,
        };
        if let Some(dcid) = drag_clip_id {
            if self.project.find_clip(dcid).is_none() {
                self.drag = TimelineDrag::None;
                self.snap_guide_us = None;
            }
        }

        let total = self.project.total_duration_us();
        if total == 0 {
            self.playhead_us = 0;
            self.stop_playback();
        } else {
            self.playhead_us = self.playhead_us.min(total);
            self.restart_audio_from_playhead();
        }
        self.refresh_missing_assets();
        self.sync_project_specs_from_timeline();
        tracing::info!("Medios eliminados: {removed}");
    }
}
