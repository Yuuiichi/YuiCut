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

    #[cfg(test)]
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

        let asset_clip_ids: HashSet<Uuid> = self
            .project
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| c.asset_id().is_some_and(|aid| relinked_ids.contains(&aid)))
            .map(|c| c.id)
            .collect();
        let mut retired_preview = Vec::new();
        self.preview_textures.retain(|clip_id, pt| {
            let drop_it = asset_clip_ids.contains(clip_id)
                || pt
                    .current_key()
                    .is_some_and(|k| relinked_ids.contains(&k.asset_id));
            if drop_it {
                if let Some(h) = pt.take_handle() {
                    retired_preview.push(h);
                }
                false
            } else {
                true
            }
        });
        for h in retired_preview {
            self.retire_texture(h);
        }
        self.video_streams.retain(|clip_id, stream| {
            let drop_it = asset_clip_ids.contains(clip_id)
                || stream
                    .active_key()
                    .is_some_and(|k| relinked_ids.contains(&k.asset_id));
            if drop_it {
                stream.stop();
                false
            } else {
                true
            }
        });

        for id in &relinked_ids {
            self.missing_asset_ids.remove(id);
            self.proxy_paths.remove(id);
            self.proxy_generating.remove(id);
            let stale_proxy = self.proxies_dir.join(format!("{id}.mp4"));
            if stale_proxy.exists() {
                let _ = std::fs::remove_file(stale_proxy);
            }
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
        let _ = self.import_job_tx.send(ImportJob::ThumbOnly {
            asset,
            project_gen: self.project_gen,
        });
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

    pub fn is_supported_media_path(path: &std::path::Path) -> bool {
        if path.is_dir() {
            return false;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        let lower = ext.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "mp4"
                | "mkv"
                | "mov"
                | "avi"
                | "webm"
                | "mp3"
                | "wav"
                | "flac"
                | "ogg"
                | "m4a"
                | "aac"
                | "png"
                | "jpg"
                | "jpeg"
                | "webp"
        )
    }

    pub fn import_paths_to_timeline(
        &mut self,
        ctx: &Context,
        paths: Vec<PathBuf>,
        target_track_idx: usize,
        start_time_us: TimeUs,
    ) {
        let supported: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| Self::is_supported_media_path(p))
            .collect();
        if supported.is_empty() {
            return;
        }
        self.pending_drop_batches.push(PendingTimelineDropBatch {
            project_gen: self.project_gen,
            target_track_idx,
            start_time_us: start_time_us.max(0),
            slots: supported.iter().cloned().map(|p| (p, None)).collect(),
        });
        self.import_paths(ctx, supported);
    }

    pub fn import_paths(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        let mut queued = 0usize;
        for path in paths {
            if path.is_dir() {
                continue;
            }
            if self
                .import_job_tx
                .send(ImportJob::ProbeAndThumb {
                    path,
                    project_gen: self.project_gen,
                })
                .is_ok()
            {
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
            if !self.project.custom_canvas {
                self.project.width = w;
                self.project.height = h;
            }
            self.project.fps = fps;
        }
    }

    /// Sets the project canvas preset (`None` = Auto from timeline, `Some((w, h))` = fixed custom canvas).
    pub fn set_canvas_preset(&mut self, preset: Option<(u32, u32)>) {
        match preset {
            None => {
                let (target_w, target_h, target_fps) = self
                    .project
                    .primary_video_specs()
                    .unwrap_or((1920, 1080, self.project.fps));
                if !self.project.custom_canvas
                    && self.project.width == target_w
                    && self.project.height == target_h
                {
                    return;
                }
                self.push_undo_snapshot();
                self.project.custom_canvas = false;
                self.project.width = target_w;
                self.project.height = target_h;
                self.project.fps = target_fps;
            }
            Some((w, h)) => {
                if self.project.custom_canvas
                    && self.project.width == w
                    && self.project.height == h
                {
                    return;
                }
                self.push_undo_snapshot();
                self.project.custom_canvas = true;
                self.project.width = w;
                self.project.height = h;
            }
        }
    }

    pub fn delete_media_assets(&mut self, asset_ids: Vec<Uuid>) {
        if asset_ids.is_empty() {
            return;
        }
        let has_any = self
            .project
            .assets
            .iter()
            .any(|a| asset_ids.contains(&a.id))
            || self.project.tracks.iter().any(|t| {
                t.clips
                    .iter()
                    .any(|c| c.asset_id().is_some_and(|id| asset_ids.contains(&id)))
            });
        if !has_any {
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
            self.proxy_paths.remove(id);
            self.proxy_generating.remove(id);
            self.frame_cache.remove_asset(*id);
        }

        self.clipboard_clips
            .retain(|(_, c)| c.asset_id().is_none_or(|id| !asset_ids.contains(&id)));

        self.pending_keys.retain(|k| !asset_ids.contains(&k.asset_id));
        let mut retired = Vec::new();
        {
            let proj = &self.project;
            self.preview_textures.retain(|clip_id, pt| {
                let drop_it = proj.find_clip(*clip_id).is_none()
                    || pt
                        .current_key()
                        .is_some_and(|k| asset_ids.contains(&k.asset_id))
                    || proj.total_duration_us() == 0;
                if drop_it {
                    if let Some(h) = pt.take_handle() {
                        retired.push(h);
                    }
                    false
                } else {
                    true
                }
            });
            self.video_streams.retain(|clip_id, stream| {
                let drop_it = proj.find_clip(*clip_id).is_none()
                    || stream
                        .active_key()
                        .is_some_and(|k| asset_ids.contains(&k.asset_id));
                if drop_it {
                    stream.stop();
                    false
                } else {
                    true
                }
            });
        }
        for h in retired {
            self.retire_texture(h);
        }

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
        let drag_clip_id = match self.drag {
            TimelineDrag::MoveClip { clip_id, .. }
            | TimelineDrag::TrimLeft { clip_id, .. }
            | TimelineDrag::TrimRight { clip_id, .. }
            | TimelineDrag::AdjustVolume { clip_id, .. }
            | TimelineDrag::AdjustFadeIn { clip_id, .. }
            | TimelineDrag::AdjustFadeOut { clip_id, .. }
            | TimelineDrag::MoveKeyframe { clip_id, .. } => Some(clip_id),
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

    pub fn queue_proxy_for_asset(&mut self, asset_id: Uuid) {
        if !self.ffmpeg_ready || self.missing_asset_ids.contains(&asset_id) {
            return;
        }
        let Some(asset) = self.project.find_asset(asset_id).cloned() else {
            return;
        };
        if asset.kind != MediaKind::Video {
            return;
        }
        if self.proxy_generating.contains(&asset_id)
            || self
                .proxy_paths
                .get(&asset_id)
                .is_some_and(|(p, _, _)| p.is_file())
        {
            return;
        }
        let dst_path = self.proxies_dir.join(format!("{asset_id}.mp4"));
        if dst_path.is_file() {
            let (width, height) = self
                .backend
                .probe_asset(&dst_path)
                .map(|a| (a.width, a.height))
                .unwrap_or((0, 0));
            self.proxy_paths
                .insert(asset_id, (dst_path, width, height));
            if self.prefs.use_proxies {
                self.invalidate_asset_preview_cache(asset_id);
            }
            return;
        }
        self.proxy_generating.insert(asset_id);
        let _ = self.proxy_job_tx.send(ProxyJob {
            asset_id,
            src_path: asset.path,
            dst_path,
            proxy_cache_gen: self.proxy_cache_gen,
            project_gen: self.project_gen,
        });
    }

    pub fn refresh_existing_proxies(&mut self) {
        self.proxy_paths.clear();
        for asset in &self.project.assets {
            if asset.kind == MediaKind::Video {
                let candidate = self.proxies_dir.join(format!("{}.mp4", asset.id));
                if candidate.is_file() {
                    let (width, height) = self
                        .backend
                        .probe_asset(&candidate)
                        .map(|a| (a.width, a.height))
                        .unwrap_or((0, 0));
                    self.proxy_paths
                        .insert(asset.id, (candidate, width, height));
                }
            }
        }
    }

    pub fn invalidate_asset_preview_cache(&mut self, asset_id: Uuid) {
        self.frame_cache.remove_asset(asset_id);
        self.pending_keys.retain(|k| k.asset_id != asset_id);
        let asset_clip_ids: HashSet<Uuid> = self
            .project
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| c.asset_id() == Some(asset_id))
            .map(|c| c.id)
            .collect();
        let mut retired = Vec::new();
        self.preview_textures.retain(|clip_id, pt| {
            let drop_it = asset_clip_ids.contains(clip_id)
                || pt.current_key().is_some_and(|k| k.asset_id == asset_id);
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
        self.video_streams.retain(|clip_id, stream| {
            let drop_it = asset_clip_ids.contains(clip_id)
                || stream
                    .active_key()
                    .is_some_and(|k| k.asset_id == asset_id);
            if drop_it {
                stream.stop();
                false
            } else {
                true
            }
        });
        if self.is_playing {
            self.restart_audio_from_playhead();
        }
    }

    pub fn invalidate_all_video_preview_caches(&mut self) {
        let video_ids: Vec<Uuid> = self
            .project
            .assets
            .iter()
            .filter(|a| a.kind == MediaKind::Video)
            .map(|a| a.id)
            .collect();
        for id in video_ids {
            self.frame_cache.remove_asset(id);
        }
        self.clear_preview_textures();
        self.stop_all_video_streams();
        if self.is_playing {
            self.restart_audio_from_playhead();
        }
    }

    pub fn clear_proxy_cache(&mut self) {
        self.proxy_cache_gen = self.proxy_cache_gen.wrapping_add(1);
        self.proxy_paths.clear();
        self.proxy_generating.clear();
        self.stop_all_video_streams();
        self.clear_preview_textures();
        if let Ok(entries) = std::fs::read_dir(&self.proxies_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        self.invalidate_all_video_preview_caches();
    }
}
