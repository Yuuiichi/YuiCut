use super::*;
use yuicut_media::VideoStreamKey;

impl YuiCutApp {
    pub fn stop_all_video_streams(&mut self) {
        for stream in self.video_streams.values_mut() {
            stream.stop();
        }
        self.video_streams.clear();
    }

    pub fn all_video_streams_ready(&self) -> bool {
        self.video_streams.values().all(|s| s.is_ready())
    }

    pub fn clear_preview_textures(&mut self) {
        let mut removed = Vec::new();
        for mut pt in self.preview_textures.drain().map(|(_, v)| v) {
            if let Some(h) = pt.take_handle() {
                removed.push(h);
            }
        }
        for h in removed {
            self.retire_texture(h);
        }
        self.pending_keys.clear();
    }

    fn top_visible_video_clip_at(&self, time_us: TimeUs) -> Option<(&Clip, f32)> {
        for track in &self.project.tracks {
            if track.hidden || track.kind != TrackKind::Video {
                continue;
            }
            for clip in track.clips.iter().rev() {
                if clip.contains_time(time_us) {
                    return Some((clip, clip.effective_opacity_at(time_us)));
                }
            }
        }
        None
    }

    pub fn active_media_fps(&self) -> f64 {
        if let Some((clip, _)) = self.top_visible_video_clip_at(self.playhead_us) {
            if let Some(asset_id) = clip.asset_id() {
                if let Some(asset) = self.project.find_asset(asset_id) {
                    if asset.kind == MediaKind::Video && asset.fps > 1.0 && asset.fps <= 144.0 {
                        return asset.fps.clamp(12.0, 144.0);
                    }
                }
            }
        }
        self.project.fps.clamp(12.0, 144.0)
    }

    fn start_video_streams_at_playhead(&mut self) {
        let active_clips = active_visual_clips_at(&self.project, self.playhead_us);
        let mut wanted_ids: HashSet<Uuid> = HashSet::new();
        let mut to_start: Vec<(Uuid, MediaAsset, TimeUs, TimeUs, f32)> = Vec::new();

        for item in &active_clips {
            if item.track_kind != TrackKind::Video {
                continue;
            }
            let Some(asset_id) = item.clip.asset_id() else {
                continue;
            };
            if self.missing_asset_ids.contains(&asset_id) {
                continue;
            }
            let Some(asset) = self.project.find_asset(asset_id).cloned() else {
                continue;
            };
            if asset.kind != MediaKind::Video {
                continue;
            }
            let src_start_us = item.clip.source_time_at(self.playhead_us);
            let remaining_us = (item.clip.timeline_end_us() - self.playhead_us).max(16_000);
            let speed = item.clip.effective_speed();
            wanted_ids.insert(item.clip.id);
            to_start.push((item.clip.id, asset, src_start_us, remaining_us, speed));
        }

        let stale_ids: Vec<Uuid> = self
            .video_streams
            .keys()
            .filter(|id| !wanted_ids.contains(id))
            .copied()
            .collect();
        for id in stale_ids {
            if let Some(mut s) = self.video_streams.remove(&id) {
                s.stop();
            }
        }

        for (clip_id, asset, src_start_us, remaining_us, speed) in to_start {
            let key = VideoStreamKey {
                clip_id,
                asset_id: asset.id,
                max_width: self.preview_max_width,
                speed_milli: (speed * 1000.0).round() as u32,
            };
            let notify_ctx = self.egui_ctx.clone();
            let stream = self.video_streams.entry(clip_id).or_default();
            stream.start(
                &self.backend.ffmpeg_path,
                key,
                &asset,
                self.playhead_us,
                src_start_us,
                remaining_us,
                speed,
                move || {
                    notify_ctx.request_repaint();
                },
            );
        }
    }

    pub fn sync_preview_audio_volume(&self) {
        let vol = if self.preview_muted {
            0.0
        } else {
            self.preview_volume.clamp(0.0, 1.0)
        };
        self.audio_player.set_volume(vol);
    }

    pub fn start_playback(&mut self) {
        let total = self.project.total_duration_us();
        if total == 0 {
            self.stop_playback();
            return;
        }
        if self.playhead_us >= total {
            self.playhead_us = 0;
        }
        self.is_playing = true;
        self.playback_anchor = None;
        self.preview_text_drag = None;
        self.preview_clip_drag = None;
        if let Some(edit) = self.editing_preview_text.take() {
            self.egui_ctx.memory_mut(|m| {
                m.surrender_focus(egui::Id::new(("preview_text_editor_field", edit.clip_id)));
            });
        }
        self.sync_preview_audio_volume();
        let audio_ctx = self.egui_ctx.clone();
        self.audio_player.start(
            &self.backend.ffmpeg_path,
            &self.project,
            self.playhead_us,
            move || {
                audio_ctx.request_repaint();
            },
        );
        self.start_video_streams_at_playhead();
        self.egui_ctx.request_repaint();
    }

    pub fn stop_playback(&mut self) {
        self.is_playing = false;
        self.playback_anchor = None;
        self.audio_player.stop();
        self.stop_all_video_streams();
    }

    pub fn toggle_playback(&mut self) {
        if self.is_playing {
            self.stop_playback();
        } else {
            self.start_playback();
        }
    }

    pub fn restart_audio_from_playhead(&mut self) {
        if self.is_playing {
            self.playback_anchor = None;
            let audio_ctx = self.egui_ctx.clone();
            self.audio_player.start(
                &self.backend.ffmpeg_path,
                &self.project,
                self.playhead_us,
                move || {
                    audio_ctx.request_repaint();
                },
            );
            self.start_video_streams_at_playhead();
            self.egui_ctx.request_repaint();
        }
    }

    /// Ensures every active video/image clip at `playhead_us` has an up-to-date GPU texture
    /// in `preview_textures`, pruning and retiring handles for inactive layers.
    pub fn sync_preview_frames(&mut self, ctx: &Context) -> Vec<ActiveVisualClip> {
        let active_clips = active_visual_clips_at(&self.project, self.playhead_us);
        let active_video_ids: HashSet<Uuid> = active_clips
            .iter()
            .filter(|c| c.track_kind == TrackKind::Video)
            .map(|c| c.clip.id)
            .collect();

        // Prune & safely retire GPU textures for inactive clips
        let mut retired = Vec::new();
        self.preview_textures.retain(|id, pt| {
            if !active_video_ids.contains(id) {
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

        // Stop & prune streams for inactive video clips
        let stale_streams: Vec<Uuid> = self
            .video_streams
            .keys()
            .filter(|id| !active_video_ids.contains(id))
            .copied()
            .collect();
        for id in stale_streams {
            if let Some(mut s) = self.video_streams.remove(&id) {
                s.stop();
            }
        }

        for item in &active_clips {
            if item.track_kind != TrackKind::Video {
                continue;
            }
            let Some(asset_id) = item.clip.asset_id() else {
                continue;
            };
            if self.missing_asset_ids.contains(&asset_id) {
                continue;
            }
            let Some(asset) = self.project.find_asset(asset_id).cloned() else {
                continue;
            };

            let clip_id = item.clip.id;
            let src_time_us = item.clip.source_time_at(self.playhead_us);

            if self.is_playing && asset.kind == MediaKind::Video {
                let speed = item.clip.effective_speed();
                let key = VideoStreamKey {
                    clip_id,
                    asset_id: asset.id,
                    max_width: self.preview_max_width,
                    speed_milli: (speed * 1000.0).round() as u32,
                };
                let needs_start = self
                    .video_streams
                    .get(&clip_id)
                    .is_none_or(|s| s.active_key() != Some(key));
                if needs_start {
                    self.playback_anchor = None;
                    let remaining_us = (item.clip.timeline_end_us() - self.playhead_us).max(16_000);
                    let notify_ctx = self.egui_ctx.clone();
                    let stream = self.video_streams.entry(clip_id).or_default();
                    stream.start(
                        &self.backend.ffmpeg_path,
                        key,
                        &asset,
                        self.playhead_us,
                        src_time_us,
                        remaining_us,
                        speed,
                        move || {
                            notify_ctx.request_repaint();
                        },
                    );
                }
                if let Some(stream) = self.video_streams.get_mut(&clip_id) {
                    if let Some(frame) = stream.poll_frame_at(self.playhead_us) {
                        self.preview_textures
                            .entry(clip_id)
                            .or_default()
                            .update_streaming(ctx, rgba_frame_to_color_image(&frame));
                        stream.recycle_buffer(frame.data);
                    }
                }
                continue;
            }

            let key = FrameKey::from_time_us(asset.id, src_time_us, self.preview_max_width);
            if self
                .preview_textures
                .get(&clip_id)
                .is_some_and(|pt| pt.current_key() == Some(key) && pt.texture().is_some())
            {
                continue;
            }

            if let Some(cached) = self.frame_cache.get(&key) {
                self.preview_textures
                    .entry(clip_id)
                    .or_default()
                    .update(ctx, key, cached);
            } else if self.pending_keys.insert(key) {
                let _ = self.decode_tx.send(DecodeRequest {
                    key,
                    asset,
                    time_us: src_time_us,
                    max_width: self.preview_max_width,
                });
            }
        }

        active_clips
    }
}
