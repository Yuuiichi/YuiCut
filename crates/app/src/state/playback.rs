use super::*;
use yuicut_media::VideoStreamKey;

/// Applies brightness, contrast, and saturation matching FFmpeg `eq` onto a `ColorImage`.
pub fn apply_color_adjust_to_image(src: &egui::ColorImage, adj: &ColorAdjust) -> egui::ColorImage {
    let c = adj.clamped();
    if c.is_identity() {
        return src.clone();
    }
    let brightness = c.brightness;
    let contrast = c.contrast;
    let saturation = c.saturation;
    let do_sat = (saturation - 1.0).abs() >= 1e-3;

    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let v = (i as f32 / 255.0 - 0.5) * contrast + 0.5 + brightness;
        *slot = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    let mut pixels = Vec::with_capacity(src.pixels.len());
    if !do_sat {
        for &px in &src.pixels {
            let a = px.a();
            if a == 0 {
                pixels.push(egui::Color32::TRANSPARENT);
                continue;
            }
            if a == 255 {
                pixels.push(egui::Color32::from_rgb(
                    lut[px.r() as usize],
                    lut[px.g() as usize],
                    lut[px.b() as usize],
                ));
            } else {
                let [ri, gi, bi, ai] = px.to_srgba_unmultiplied();
                pixels.push(egui::Color32::from_rgba_unmultiplied(
                    lut[ri as usize],
                    lut[gi as usize],
                    lut[bi as usize],
                    ai,
                ));
            }
        }
    } else {
        for &px in &src.pixels {
            let a = px.a();
            if a == 0 {
                pixels.push(egui::Color32::TRANSPARENT);
                continue;
            }
            let [ri, gi, bi, ai] = if a == 255 {
                [px.r(), px.g(), px.b(), 255]
            } else {
                px.to_srgba_unmultiplied()
            };
            let r = lut[ri as usize] as f32;
            let g = lut[gi as usize] as f32;
            let b = lut[bi as usize] as f32;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let ro = (luma + (r - luma) * saturation).clamp(0.0, 255.0).round() as u8;
            let go = (luma + (g - luma) * saturation).clamp(0.0, 255.0).round() as u8;
            let bo = (luma + (b - luma) * saturation).clamp(0.0, 255.0).round() as u8;
            if ai == 255 {
                pixels.push(egui::Color32::from_rgb(ro, go, bo));
            } else {
                pixels.push(egui::Color32::from_rgba_unmultiplied(ro, go, bo, ai));
            }
        }
    }
    egui::ColorImage {
        size: src.size,
        pixels,
    }
}

/// Applies blur or pixelate post-processing onto a preview `ColorImage`.
pub fn apply_blur_to_image(
    src: &egui::ColorImage,
    kind: BlurKind,
    strength: f32,
) -> egui::ColorImage {
    if kind == BlurKind::None || !strength.is_finite() || strength <= 0.01 {
        return src.clone();
    }
    let s = strength.clamp(0.0, 1.0);
    let [w, h] = src.size;
    if w < 2 || h < 2 {
        return src.clone();
    }

    match kind {
        BlurKind::None => src.clone(),
        BlurKind::Pixelate => {
            let base_f = 4.0 + s * 36.0;
            let block = ((base_f * (w as f32 / 1280.0)).round() as usize).clamp(2, w.max(h).max(2));
            let mut pixels = vec![egui::Color32::TRANSPARENT; w * h];
            for by in (0..h).step_by(block) {
                let bh = (by + block).min(h) - by;
                let sy = by + bh / 2;
                for bx in (0..w).step_by(block) {
                    let bw = (bx + block).min(w) - bx;
                    let sx = bx + bw / 2;
                    let sample = src.pixels[sy * w + sx];
                    for y in by..(by + bh) {
                        let row = y * w;
                        pixels[row + bx..row + bx + bw].fill(sample);
                    }
                }
            }
            egui::ColorImage {
                size: src.size,
                pixels,
            }
        }
        BlurKind::Blur => {
            let raw_r = ((2.0 + s * 22.0) * (w as f32 / 1280.0)).round() as usize;
            let r = raw_r.clamp(1, (w.min(h) / 4).max(1));
            let r_i = r as isize;
            let w_max = (w - 1) as isize;
            let h_max = (h - 1) as isize;
            let win = (2 * r + 1) as u32;

            let mut tmp = vec![egui::Color32::TRANSPARENT; w * h];
            for y in 0..h {
                let row_off = y * w;
                let mut sr: u32 = 0;
                let mut sg: u32 = 0;
                let mut sb: u32 = 0;
                let mut sa: u32 = 0;
                for dx in -r_i..=r_i {
                    let ix = dx.clamp(0, w_max) as usize;
                    let px = src.pixels[row_off + ix];
                    sr += px.r() as u32;
                    sg += px.g() as u32;
                    sb += px.b() as u32;
                    sa += px.a() as u32;
                }
                for x in 0..w {
                    tmp[row_off + x] = egui::Color32::from_rgba_premultiplied(
                        (sr / win) as u8,
                        (sg / win) as u8,
                        (sb / win) as u8,
                        (sa / win) as u8,
                    );
                    let out_x = (x as isize - r_i).clamp(0, w_max) as usize;
                    let in_x = (x as isize + r_i + 1).clamp(0, w_max) as usize;
                    let p_out = src.pixels[row_off + out_x];
                    let p_in = src.pixels[row_off + in_x];
                    sr = sr + p_in.r() as u32 - p_out.r() as u32;
                    sg = sg + p_in.g() as u32 - p_out.g() as u32;
                    sb = sb + p_in.b() as u32 - p_out.b() as u32;
                    sa = sa + p_in.a() as u32 - p_out.a() as u32;
                }
            }

            let mut out = vec![egui::Color32::TRANSPARENT; w * h];
            let mut col_sum: Vec<[u32; 4]> = vec![[0; 4]; w];
            for dy in -r_i..=r_i {
                let iy = dy.clamp(0, h_max) as usize;
                let row = &tmp[iy * w..(iy + 1) * w];
                for (x, px) in row.iter().enumerate() {
                    let s = &mut col_sum[x];
                    s[0] += px.r() as u32;
                    s[1] += px.g() as u32;
                    s[2] += px.b() as u32;
                    s[3] += px.a() as u32;
                }
            }
            for y in 0..h {
                let out_row = &mut out[y * w..(y + 1) * w];
                for (x, dst) in out_row.iter_mut().enumerate() {
                    let s = col_sum[x];
                    *dst = egui::Color32::from_rgba_premultiplied(
                        (s[0] / win) as u8,
                        (s[1] / win) as u8,
                        (s[2] / win) as u8,
                        (s[3] / win) as u8,
                    );
                }
                let out_y = (y as isize - r_i).clamp(0, h_max) as usize;
                let in_y = (y as isize + r_i + 1).clamp(0, h_max) as usize;
                let row_out = &tmp[out_y * w..(out_y + 1) * w];
                let row_in = &tmp[in_y * w..(in_y + 1) * w];
                for x in 0..w {
                    let p_out = row_out[x];
                    let p_in = row_in[x];
                    let s = &mut col_sum[x];
                    s[0] = s[0] + p_in.r() as u32 - p_out.r() as u32;
                    s[1] = s[1] + p_in.g() as u32 - p_out.g() as u32;
                    s[2] = s[2] + p_in.b() as u32 - p_out.b() as u32;
                    s[3] = s[3] + p_in.a() as u32 - p_out.a() as u32;
                }
            }

            egui::ColorImage {
                size: src.size,
                pixels: out,
            }
        }
    }
}

impl YuiCutApp {
    pub fn update_vu_levels(&mut self, ctx: &Context) {
        let now = Instant::now();
        let dt = now
            .duration_since(self.vu_last_tick)
            .as_secs_f32()
            .clamp(0.0, 0.2);
        self.vu_last_tick = now;

        let (raw_l, raw_r) = if self.is_playing {
            let (lin_l, lin_r) = self.audio_player.levels();
            (
                yuicut_media::linear_peak_to_vu(lin_l),
                yuicut_media::linear_peak_to_vu(lin_r),
            )
        } else {
            (0.0, 0.0)
        };
        let falloff = (dt * 1.8).min(1.0);

        self.vu_level_l = if raw_l >= self.vu_level_l {
            raw_l
        } else {
            (self.vu_level_l - falloff).max(raw_l)
        };
        self.vu_level_r = if raw_r >= self.vu_level_r {
            raw_r
        } else {
            (self.vu_level_r - falloff).max(raw_r)
        };
        if self.vu_level_l < 0.002 {
            self.vu_level_l = 0.0;
        }
        if self.vu_level_r < 0.002 {
            self.vu_level_r = 0.0;
        }
        if !self.is_playing && (self.vu_level_l > 0.0 || self.vu_level_r > 0.0) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
    pub fn stop_all_video_streams(&mut self) {
        for stream in self.video_streams.values_mut() {
            stream.stop();
        }
        self.video_streams.clear();
    }

    pub fn all_video_streams_ready(&self) -> bool {
        self.video_streams.values().all(|s| s.is_ready())
    }

    pub fn on_preview_resolution_changed(&mut self, ctx: &Context) {
        self.decode_gen.fetch_add(1, Ordering::Relaxed);
        self.pending_keys.clear();
        ctx.request_repaint();
    }

    pub fn clear_preview_textures(&mut self) {
        self.decode_gen.fetch_add(1, Ordering::Relaxed);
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

    pub fn playback_asset(&self, asset_id: Uuid) -> Option<MediaAsset> {
        let mut asset = self.project.find_asset(asset_id)?.clone();
        if self.prefs.use_proxies && asset.kind == MediaKind::Video {
            if let Some((proxy_path, w, h)) = self.proxy_paths.get(&asset_id) {
                asset.path = proxy_path.clone();
                if *w > 0 && *h > 0 {
                    asset.width = *w;
                    asset.height = *h;
                }
            }
        }
        Some(asset)
    }

    pub(super) fn start_video_streams_at_playhead(&mut self) {
        self.live_playhead_us
            .store(self.playhead_us, Ordering::Relaxed);
        let active_clips = active_visual_clips_at(&self.project, self.playhead_us);
        let mut wanted_ids: HashSet<Uuid> = HashSet::new();
        let mut to_start = Vec::new();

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
            let Some(asset) = self.playback_asset(asset_id) else {
                continue;
            };
            if asset.kind != MediaKind::Video {
                continue;
            }
            let src_start_us = item.clip.source_time_at(self.playhead_us);
            let remaining_us = (item.clip.timeline_end_us() - self.playhead_us).max(16_000);
            let speed = item.clip.effective_speed();
            let blur = item.clip.effective_blur();
            let blur_key = item.clip.blur_cache_key();
            wanted_ids.insert(item.clip.id);
            to_start.push((
                item.clip.id,
                asset,
                src_start_us,
                remaining_us,
                speed,
                item.clip.color_adjust,
                blur,
                blur_key,
            ));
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

        for (clip_id, asset, src_start_us, remaining_us, speed, color_adjust, blur, blur_key) in to_start {
            let key = VideoStreamKey {
                clip_id,
                asset_id: asset.id,
                max_width: self.preview_max_width,
                speed_milli: (speed * 1000.0).round() as u32,
                color_key: color_adjust.cache_key(),
                blur_key,
            };
            let notify_ctx = self.egui_ctx.clone();
            let live_playhead = Arc::clone(&self.live_playhead_us);
            let stream = self.video_streams.entry(clip_id).or_default();
            stream.start(
                &self.backend.ffmpeg_path,
                key,
                &asset,
                self.playhead_us,
                src_start_us,
                remaining_us,
                speed,
                color_adjust,
                blur,
                live_playhead,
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
        self.live_playhead_us
            .store(self.playhead_us, Ordering::Relaxed);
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
            let Some(asset_kind) = self.project.find_asset(asset_id).map(|a| a.kind) else {
                continue;
            };

            let clip_id = item.clip.id;
            let src_time_us = item.clip.source_time_at(self.playhead_us);
            let blur = item.clip.effective_blur();
            let blur_key = item.clip.blur_cache_key();

            if self.is_playing && asset_kind == MediaKind::Video {
                let speed = item.clip.effective_speed();
                let color_adjust = item.clip.color_adjust;
                let key = VideoStreamKey {
                    clip_id,
                    asset_id,
                    max_width: self.preview_max_width,
                    speed_milli: (speed * 1000.0).round() as u32,
                    color_key: color_adjust.cache_key(),
                    blur_key,
                };
                let needs_start = self
                    .video_streams
                    .get(&clip_id)
                    .is_none_or(|s| s.active_key() != Some(key));
                if needs_start {
                    let Some(asset) = self.playback_asset(asset_id) else {
                        continue;
                    };
                    let remaining_us = (item.clip.timeline_end_us() - self.playhead_us).max(16_000);
                    let notify_ctx = self.egui_ctx.clone();
                    let live_playhead = Arc::clone(&self.live_playhead_us);
                    let stream = self.video_streams.entry(clip_id).or_default();
                    stream.start(
                        &self.backend.ffmpeg_path,
                        key,
                        &asset,
                        self.playhead_us,
                        src_time_us,
                        remaining_us,
                        speed,
                        color_adjust,
                        blur,
                        live_playhead,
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
                            .update_streaming(ctx, rgba_frame_to_color_image_opaque(&frame));
                        stream.recycle_buffer(frame.data);
                    }
                }
                continue;
            }

            let color_adj = item.clip.color_adjust.clamped();
            let color_key = color_adj.cache_key();
            let key = FrameKey::from_time_us(asset_id, src_time_us, self.preview_max_width);
            if self.preview_textures.get(&clip_id).is_some_and(|pt| {
                pt.current_key() == Some(key)
                    && pt.current_color_key() == color_key
                    && pt.current_blur_key() == blur_key
                    && pt.texture().is_some()
            }) {
                continue;
            }

            if let Some(cached) = self.frame_cache.get(&key) {
                let display_img = if color_adj.is_identity() && blur.0 == BlurKind::None {
                    cached
                } else {
                    let colored = if color_adj.is_identity() {
                        None
                    } else {
                        Some(apply_color_adjust_to_image(&cached, &color_adj))
                    };
                    let final_img = match (colored, blur.0 != BlurKind::None) {
                        (Some(c), true) => apply_blur_to_image(&c, blur.0, blur.1),
                        (Some(c), false) => c,
                        (None, true) => apply_blur_to_image(&cached, blur.0, blur.1),
                        (None, false) => unreachable!(),
                    };
                    Arc::new(final_img)
                };
                self.preview_textures
                    .entry(clip_id)
                    .or_default()
                    .update_with_effects(ctx, key, color_key, blur_key, display_img);
            } else if self.pending_keys.insert(key) {
                if let Some(asset) = self.playback_asset(asset_id) {
                    let _ = self.decode_tx.send(DecodeRequest {
                        key,
                        clip_id,
                        asset,
                        time_us: src_time_us,
                        gen: self.decode_gen.load(Ordering::Relaxed),
                    });
                } else {
                    self.pending_keys.remove(&key);
                }
            }
        }

        active_clips
    }
}
