use super::geometry::*;
use crate::state::{TimelineDrag, YuiCutApp};
use crate::theme::*;
use crate::ui::icons::{paint_icon, Icon};
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use yuicut_core::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_track_clips(
    app: &YuiCutApp,
    ui: &mut egui::Ui,
    lane_clip_rect: Rect,
    track: &Track,
    y0: f32,
    y1: f32,
    px_per_us: f32,
    hover_pos: Option<Pos2>,
    time_to_x: &dyn Fn(TimeUs) -> f32,
    x_to_time: &dyn Fn(f32) -> TimeUs,
) {
                let lane_painter = ui.painter_at(lane_clip_rect);

                for clip in &track.clips {
                    let x0 = time_to_x(clip.timeline_start_us);
                    let x1 = time_to_x(clip.timeline_end_us());
                    if x1 < lane_clip_rect.left() || x0 > lane_clip_rect.right() {
                        continue;
                    }
                    let clip_rect = Rect::from_min_max(
                        Pos2::new(x0, y0 + 3.0),
                        Pos2::new(x1.max(x0 + 6.0), y1 - 3.0),
                    );
                    let selected = app.is_clip_selected(clip.id);
                    let has_audio = clip_has_audio(&app.project, clip, track.kind);
                    let is_missing = clip
                        .asset_id()
                        .is_some_and(|id| app.is_asset_missing(id));

                    let fill = if is_missing {
                        if selected {
                            Color32::from_rgb(156, 48, 52)
                        } else {
                            Color32::from_rgb(112, 34, 38)
                        }
                    } else {
                        match (track.kind, selected) {
                            (TrackKind::Video, false) => CLIP_VIDEO,
                            (TrackKind::Video, true) => CLIP_VIDEO_SEL,
                            (TrackKind::Audio, false) => CLIP_AUDIO,
                            (TrackKind::Audio, true) => CLIP_AUDIO_SEL,
                            (TrackKind::Text, false) => CLIP_TEXT,
                            (TrackKind::Text, true) => CLIP_TEXT_SEL,
                        }
                    };
                    let display_label = if is_missing {
                        format!("{}{}", app.t().tl_missing_prefix, clip.label)
                    } else {
                        clip.label.clone()
                    };

                    let incoming_xfade_end_us: Option<TimeUs> = clip
                        .transition_in
                        .filter(|t| t.kind == yuicut_core::TransitionKind::Crossfade)
                        .and_then(|_| {
                            yuicut_core::find_previous_adjacent_or_overlapping_clip(track, clip.id)
                        })
                        .and_then(|pi| {
                            let ov_end = track.clips[pi]
                                .timeline_end_us()
                                .min(clip.timeline_end_us());
                            (ov_end > clip.timeline_start_us).then_some(ov_end)
                        });
                    let has_outgoing_xfade = track.clips.iter().any(|other| {
                        other.id != clip.id
                            && other
                                .transition_in
                                .is_some_and(|t| t.kind == yuicut_core::TransitionKind::Crossfade)
                            && yuicut_core::find_previous_adjacent_or_overlapping_clip(
                                track, other.id,
                            )
                            .is_some_and(|pi| track.clips[pi].id == clip.id)
                            && clip.timeline_end_us() > other.timeline_start_us
                    });
                    let has_incoming_xfade = incoming_xfade_end_us.is_some();
                    let body_rect = if let Some(ov_end) = incoming_xfade_end_us {
                        let ov_x1 = time_to_x(ov_end).clamp(clip_rect.left(), clip_rect.right());
                        Rect::from_min_max(Pos2::new(ov_x1, clip_rect.top()), clip_rect.max)
                    } else {
                        clip_rect
                    };
                    let body_rounding = CornerRadius {
                        nw: if has_incoming_xfade { 0 } else { 4 },
                        sw: if has_incoming_xfade { 0 } else { 4 },
                        ne: if has_outgoing_xfade { 0 } else { 4 },
                        se: if has_outgoing_xfade { 0 } else { 4 },
                    };
                    let header_rounding = CornerRadius {
                        nw: if has_incoming_xfade { 0 } else { 4 },
                        ne: if has_outgoing_xfade { 0 } else { 4 },
                        sw: 0,
                        se: 0,
                    };

                    if body_rect.width() > 0.5 {
                        lane_painter.rect_filled(body_rect, body_rounding, fill);
                    }

                    let wave_rect_opt = if body_rect.width() > 0.5 {
                        clip_audio_wave_rect(body_rect, track.kind, has_audio, track.collapsed)
                    } else {
                        None
                    };

                    if body_rect.width() <= 0.5 {
                        // Entire clip is inside an incoming crossfade zone; Pass 2 renders it.
                    } else if track.collapsed || body_rect.height() < 44.0 {
                        if body_rect.width() > 30.0 {
                            let text_clip_painter =
                                lane_painter.with_clip_rect(body_rect.shrink(3.0));
                            let mut text_x = body_rect.left() + 6.0;
                            let clip_icon = match track.kind {
                                TrackKind::Video => Some(Icon::Film),
                                TrackKind::Audio => Some(Icon::Music),
                                TrackKind::Text => Some(Icon::Type),
                            };
                            if let Some(ic) = clip_icon {
                                let ir = Rect::from_center_size(
                                    Pos2::new(text_x + 5.5, body_rect.center().y),
                                    Vec2::splat(11.0),
                                );
                                paint_icon(&text_clip_painter, ir, ic, Color32::WHITE);
                                text_x += 15.0;
                            }
                            text_clip_painter.text(
                                Pos2::new(text_x, body_rect.center().y),
                                Align2::LEFT_CENTER,
                                &display_label,
                                FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                        }
                    } else if track.kind == TrackKind::Video {
                        let header_h = 18.0_f32.min(body_rect.height());
                        let header_bar = Rect::from_min_max(
                            body_rect.left_top(),
                            Pos2::new(body_rect.right(), body_rect.top() + header_h),
                        );
                        lane_painter.rect_filled(header_bar, header_rounding, fill);

                        if body_rect.width() > 30.0 {
                            let title_painter = lane_painter.with_clip_rect(header_bar.shrink(3.0));
                            let ir = Rect::from_center_size(
                                Pos2::new(header_bar.left() + 10.0, header_bar.center().y),
                                Vec2::splat(11.0),
                            );
                            paint_icon(&title_painter, ir, Icon::Film, Color32::WHITE);
                            title_painter.text(
                                Pos2::new(header_bar.left() + 19.0, header_bar.center().y),
                                Align2::LEFT_CENTER,
                                &display_label,
                                FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                        }

                        // Filmstrip band
                        let strip_bottom = wave_rect_opt
                            .map(|w| w.top())
                            .unwrap_or(body_rect.bottom());
                        let strip_top = header_bar.bottom();
                        if strip_bottom - strip_top >= 12.0 {
                            let video_band = Rect::from_min_max(
                                Pos2::new(body_rect.left(), strip_top),
                                Pos2::new(body_rect.right(), strip_bottom),
                            );
                            lane_painter.rect_filled(
                                video_band,
                                CornerRadius::ZERO,
                                Color32::from_rgb(16, 19, 25),
                            );

                            if let Some(asset_id) = clip.asset_id() {
                                let asset_aspect = app
                                    .project
                                    .find_asset(asset_id)
                                    .map(|a| (a.width.max(1) as f32) / (a.height.max(1) as f32))
                                    .unwrap_or(16.0 / 9.0);
                                let tile_w =
                                    (video_band.height() * asset_aspect).clamp(32.0, 110.0);
                                let vis_left = video_band.left().max(lane_clip_rect.left());
                                let vis_right = video_band.right().min(lane_clip_rect.right());
                                let first_tile =
                                    ((vis_left - video_band.left()) / tile_w).floor().max(0.0)
                                        as i32;
                                let last_tile =
                                    ((vis_right - video_band.left()) / tile_w).ceil().max(0.0)
                                        as i32;
                                let frames = app.filmstrip_textures.get(&asset_id);
                                let fallback = app.thumb_textures.get(&asset_id);
                                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));

                                for ti_idx in first_tile..last_tile {
                                    let tx0 = video_band.left() + ti_idx as f32 * tile_w;
                                    let tx1 = (tx0 + tile_w).min(video_band.right());
                                    if tx1 <= tx0 + 1.0 {
                                        continue;
                                    }
                                    let tile_rect = Rect::from_min_max(
                                        Pos2::new(tx0, video_band.top()),
                                        Pos2::new(tx1, video_band.bottom()),
                                    );
                                    let mid_t = x_to_time((tx0 + tx1) * 0.5);
                                    let src_t = clip.source_time_at(mid_t);
                                    let tex_opt = frames
                                        .and_then(|list| {
                                            if list.is_empty() {
                                                return None;
                                            }
                                            let idx = list.partition_point(|(ft, _)| *ft < src_t);
                                            if idx == 0 {
                                                Some(&list[0].1)
                                            } else if idx >= list.len() {
                                                Some(&list[list.len() - 1].1)
                                            } else if (src_t - list[idx - 1].0).abs()
                                                <= (list[idx].0 - src_t).abs()
                                            {
                                                Some(&list[idx - 1].1)
                                            } else {
                                                Some(&list[idx].1)
                                            }
                                        })
                                        .or(fallback);

                                    if let Some(tex) = tex_opt {
                                        let tex_sz = tex.size_vec2();
                                        let tex_aspect = tex_sz.x / tex_sz.y.max(1.0);
                                        let draw_h = video_band.height();
                                        let draw_w = draw_h * tex_aspect;
                                        let img_rect = Rect::from_center_size(
                                            Pos2::new(tx0 + tile_w * 0.5, video_band.center().y),
                                            Vec2::new(draw_w.max(tile_w), draw_h),
                                        );
                                        let tile_painter = lane_painter
                                            .with_clip_rect(tile_rect.intersect(lane_clip_rect));
                                        tile_painter.image(tex.id(), img_rect, uv, Color32::WHITE);
                                    }

                                    if tx0 > video_band.left() + 0.5 {
                                        lane_painter.line_segment(
                                            [
                                                Pos2::new(tx0, video_band.top()),
                                                Pos2::new(tx0, video_band.bottom()),
                                            ],
                                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 140)),
                                        );
                                    }
                                }
                            }
                        }
                    } else {
                        // Audio or Text header label
                        let label_rect = if track.kind == TrackKind::Audio {
                            Rect::from_min_max(
                                body_rect.left_top(),
                                Pos2::new(body_rect.right(), body_rect.top() + 16.0),
                            )
                        } else {
                            body_rect
                        };
                        if body_rect.width() > 30.0 {
                            let text_clip_painter =
                                lane_painter.with_clip_rect(label_rect.shrink(3.0));
                            let icon = if track.kind == TrackKind::Audio {
                                Icon::Music
                            } else {
                                Icon::Type
                            };
                            let ir = Rect::from_center_size(
                                Pos2::new(label_rect.left() + 10.0, label_rect.center().y),
                                Vec2::splat(11.0),
                            );
                            paint_icon(&text_clip_painter, ir, icon, Color32::WHITE);
                            text_clip_painter.text(
                                Pos2::new(label_rect.left() + 19.0, label_rect.center().y),
                                Align2::LEFT_CENTER,
                                &display_label,
                                FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                        }
                    }

                    // Bottom Audio Waveform + Movable Volume Bar (Video with audio & Audio tracks)
                    if let Some(wave_rect) = wave_rect_opt {
                        let wave_bg = if track.kind == TrackKind::Video {
                            Color32::from_rgb(13, 17, 25)
                        } else {
                            Color32::from_rgb(13, 30, 27)
                        };
                        lane_painter.rect_filled(wave_rect, CornerRadius::ZERO, wave_bg);
                        lane_painter.line_segment(
                            [
                                Pos2::new(wave_rect.left(), wave_rect.top()),
                                Pos2::new(wave_rect.right(), wave_rect.top()),
                            ],
                            Stroke::new(
                                1.2_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 45),
                            ),
                        );

                        let wave_painter =
                            lane_painter.with_clip_rect(wave_rect.intersect(lane_clip_rect));

                        if let Some(asset_id) = clip.asset_id() {
                            if let (Some(peaks), Some(asset)) = (
                                app.audio_waveforms.get(&asset_id),
                                app.project.find_asset(asset_id),
                            ) {
                                if !peaks.is_empty() && asset.duration_us > 0 {
                                    let vis_x0 = wave_rect.left().max(lane_clip_rect.left());
                                    let vis_x1 = wave_rect.right().min(lane_clip_rect.right());
                                    let bar_color = if track.kind == TrackKind::Video {
                                        Color32::from_rgb(184, 138, 255)
                                    } else {
                                        Color32::from_rgb(92, 224, 184)
                                    };
                                    let peak_tip_color = Color32::from_rgb(255, 214, 82);
                                    let max_bar_h = (wave_rect.height() - 4.0).max(2.0);
                                    let base_bar_y = wave_rect.bottom() - 1.0;
                                    let inv_dur = 1.0 / asset.duration_us as f64;
                                    let peaks_len = peaks.len();
                                    let fi = clip.fade_in_us.clamp(0, clip.duration_us);
                                    let fo = clip.fade_out_us.clamp(0, clip.duration_us);
                                    let mut wave_shapes = Vec::with_capacity(
                                        (((vis_x1 - vis_x0).max(0.0) / 3.0).ceil() as usize)
                                            .saturating_add(16),
                                    );

                                    let mut bx = ((vis_x0 - wave_rect.left()) / 3.0).floor() * 3.0
                                        + wave_rect.left();
                                    while bx < vis_x1 {
                                        let t0 = x_to_time(bx);
                                        let t1 = x_to_time(bx + 3.0);
                                        let s0 = clip.source_time_at(t0);
                                        let s1 = clip.source_time_at(t1);
                                        let lo_t = s0.min(s1);
                                        let hi_t = s0.max(s1);
                                        let f0 = (lo_t as f64 * inv_dur).clamp(0.0, 0.9999);
                                        let f1 = (hi_t as f64 * inv_dur).clamp(0.0, 0.9999);
                                        let b0 = ((f0 * peaks_len as f64).floor() as usize)
                                            .min(peaks_len - 1);
                                        let b1 = ((f1 * peaks_len as f64).floor() as usize)
                                            .min(peaks_len - 1);
                                        let peak_val = peaks[b0..=b1]
                                            .iter()
                                            .copied()
                                            .fold(0.0_f32, f32::max);

                                        let t_mid = (t0 + t1) / 2;
                                        let fade_factor = if clip.contains_time(t_mid) {
                                            let local = t_mid - clip.timeline_start_us;
                                            let rem = clip.duration_us - local;
                                            let mut f = 1.0_f32;
                                            if fi > 0 && local < fi {
                                                f = f.min(Clip::vegas_audio_fade_curve(
                                                    local as f32 / fi as f32,
                                                ));
                                            }
                                            if fo > 0 && rem < fo {
                                                f = f.min(Clip::vegas_audio_fade_curve(
                                                    rem as f32 / fo as f32,
                                                ));
                                            }
                                            f
                                        } else {
                                            1.0
                                        };
                                        let raw_amp = (peak_val * clip.volume * fade_factor).clamp(0.0, 1.0);
                                        if raw_amp <= 0.002 {
                                            bx += 3.0;
                                            continue;
                                        }
                                        let vis_amp = raw_amp.powf(0.62).clamp(0.0, 1.0);
                                        let bar_h = (vis_amp * max_bar_h).max(1.5);
                                        let top_y = base_bar_y - bar_h;

                                        if vis_amp > 0.84 {
                                            let tip_h = (vis_amp - 0.84) * max_bar_h;
                                            let split_y = top_y + tip_h;
                                            wave_shapes.push(Shape::rect_filled(
                                                Rect::from_min_max(
                                                    Pos2::new(bx, split_y),
                                                    Pos2::new(bx + 2.4, base_bar_y),
                                                ),
                                                CornerRadius::ZERO,
                                                bar_color,
                                            ));
                                            wave_shapes.push(Shape::rect_filled(
                                                Rect::from_min_max(
                                                    Pos2::new(bx, top_y),
                                                    Pos2::new(bx + 2.4, split_y),
                                                ),
                                                CornerRadius::ZERO,
                                                peak_tip_color,
                                            ));
                                        } else {
                                            wave_shapes.push(Shape::rect_filled(
                                                Rect::from_min_max(
                                                    Pos2::new(bx, top_y),
                                                    Pos2::new(bx + 2.4, base_bar_y),
                                                ),
                                                CornerRadius::ZERO,
                                                bar_color,
                                            ));
                                        }
                                        bx += 3.0;
                                    }
                                    wave_painter.extend(wave_shapes);
                                }
                            }
                        }

                        // Linear volume & fade envelope line
                        let vol_y = volume_to_y(clip.volume, wave_rect);
                        let is_vol_active = matches!(
                            app.drag,
                            TimelineDrag::AdjustVolume { clip_id, .. } if clip_id == clip.id
                        );
                        let vol_hovered = hover_pos.is_some_and(|hp| {
                            wave_rect.x_range().contains(hp.x) && (hp.y - vol_y).abs() <= 5.0
                        });
                        let line_col = if is_vol_active || vol_hovered {
                            Color32::WHITE
                        } else if track.kind == TrackKind::Video {
                            Color32::from_rgb(212, 180, 255)
                        } else {
                            Color32::from_rgb(142, 248, 218)
                        };
                        let line_w = if is_vol_active || vol_hovered {
                            3.0_f32
                        } else {
                            2.2_f32
                        };

                        let fi_w = (clip.fade_in_us.clamp(0, clip.duration_us) as f32 * px_per_us)
                            .min(wave_rect.width());
                        let fo_w = (clip.fade_out_us.clamp(0, clip.duration_us) as f32 * px_per_us)
                            .min(wave_rect.width());
                        let x_start = wave_rect.left() + 1.0;
                        let x_end = (wave_rect.right() - 1.0).max(x_start + 1.0);
                        let x_fi = (wave_rect.left() + fi_w).clamp(x_start, x_end);
                        let x_fo = (wave_rect.right() - fo_w).clamp(x_start, x_end);
                        let y_bot = wave_rect.bottom() - 1.0;

                        const ENV_STEPS: usize = 12;
                        let mut env_pts = Vec::with_capacity(ENV_STEPS * 2 + 4);
                        if fi_w > 1.0 {
                            for i in 0..=ENV_STEPS {
                                let t = i as f32 / ENV_STEPS as f32;
                                let g = Clip::vegas_audio_fade_curve(t);
                                env_pts.push(Pos2::new(
                                    x_start + (x_fi - x_start) * t,
                                    y_bot + (vol_y - y_bot) * g,
                                ));
                            }
                        } else {
                            env_pts.push(Pos2::new(x_fi, vol_y));
                        }
                        if x_fo > x_fi + 0.5 {
                            env_pts.push(Pos2::new(x_fo, vol_y));
                        }
                        if fo_w > 1.0 {
                            for i in 1..=ENV_STEPS {
                                let t = i as f32 / ENV_STEPS as f32;
                                let g = Clip::vegas_audio_fade_curve(1.0 - t);
                                env_pts.push(Pos2::new(
                                    x_fo + (x_end - x_fo) * t,
                                    y_bot + (vol_y - y_bot) * g,
                                ));
                            }
                        } else if env_pts.last().is_some_and(|p| p.x < x_end - 0.5) {
                            env_pts.push(Pos2::new(x_end, vol_y));
                        }
                        wave_painter.add(Shape::line(
                            env_pts.clone(),
                            Stroke::new(line_w + 1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
                        ));
                        wave_painter.add(Shape::line(env_pts, Stroke::new(line_w, line_col)));
                    }

                    // VEGAS Pro default fade overlays: Fast Log (quarter-sine) for Audio, Smooth Cubic for Video/Text
                    let fade_band = clip_fade_band_rect(clip_rect, track.kind, track.collapsed);
                    let body_fade_band =
                        clip_fade_band_rect(body_rect, track.kind, track.collapsed);
                    let fade_curve = if track.kind == TrackKind::Audio {
                        Clip::vegas_audio_fade_curve
                    } else {
                        Clip::vegas_video_fade_curve
                    };
                    const FADE_STEPS: usize = 14;
                    let fade_shade = Color32::from_rgba_unmultiplied(0, 0, 0, 125);
                    let fade_stroke = Stroke::new(
                        1.6_f32,
                        Color32::from_rgba_unmultiplied(235, 240, 246, 215),
                    );
                    if !has_incoming_xfade && clip.fade_in_us > 0 {
                        let fi_w = (clip.fade_in_us.clamp(0, clip.duration_us) as f32 * px_per_us)
                            .min(body_fade_band.width());
                        let mut curve_pts = Vec::with_capacity(FADE_STEPS + 1);
                        for i in 0..=FADE_STEPS {
                            let t = i as f32 / FADE_STEPS as f32;
                            let x = body_fade_band.left() + fi_w * t;
                            let y = body_fade_band.bottom() - body_fade_band.height() * fade_curve(t);
                            curve_pts.push(Pos2::new(x, y));
                        }
                        for w in curve_pts.windows(2) {
                            let quad = vec![
                                Pos2::new(w[0].x, body_fade_band.top()),
                                Pos2::new(w[1].x, body_fade_band.top()),
                                w[1],
                                w[0],
                            ];
                            lane_painter.add(Shape::convex_polygon(quad, fade_shade, Stroke::NONE));
                        }
                        lane_painter.add(Shape::line(curve_pts, fade_stroke));
                    }

                    if body_rect.width() > 0.5 && clip.fade_out_us > 0 {
                        let fo_w = (clip.fade_out_us.clamp(0, clip.duration_us) as f32 * px_per_us)
                            .min(body_fade_band.width());
                        let mut curve_pts = Vec::with_capacity(FADE_STEPS + 1);
                        for i in 0..=FADE_STEPS {
                            let t = i as f32 / FADE_STEPS as f32;
                            let x = body_fade_band.right() - fo_w * (1.0 - t);
                            let y = body_fade_band.bottom()
                                - body_fade_band.height() * fade_curve(1.0 - t);
                            curve_pts.push(Pos2::new(x, y));
                        }
                        for w in curve_pts.windows(2) {
                            let quad = vec![
                                Pos2::new(w[0].x, body_fade_band.top()),
                                Pos2::new(w[1].x, body_fade_band.top()),
                                w[1],
                                w[0],
                            ];
                            lane_painter.add(Shape::convex_polygon(quad, fade_shade, Stroke::NONE));
                        }
                        lane_painter.add(Shape::line(curve_pts, fade_stroke));
                    }

                    // Selection border
                    let stroke = if is_missing {
                        Stroke::new(
                            if selected { 2.0_f32 } else { 1.5_f32 },
                            Color32::from_rgb(248, 113, 113),
                        )
                    } else if selected {
                        Stroke::new(2.0_f32, ACCENT_PURPLE_LIGHT)
                    } else {
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40))
                    };
                    if has_incoming_xfade || has_outgoing_xfade {
                        if body_rect.width() > 0.5 {
                            lane_painter.line_segment(
                                [body_rect.left_top(), body_rect.right_top()],
                                stroke,
                            );
                            lane_painter.line_segment(
                                [body_rect.left_bottom(), body_rect.right_bottom()],
                                stroke,
                            );
                            if !has_incoming_xfade {
                                lane_painter.line_segment(
                                    [body_rect.left_top(), body_rect.left_bottom()],
                                    stroke,
                                );
                            }
                            if !has_outgoing_xfade {
                                lane_painter.line_segment(
                                    [body_rect.right_top(), body_rect.right_bottom()],
                                    stroke,
                                );
                            }
                        }
                    } else {
                        lane_painter.rect_stroke(
                            clip_rect,
                            CornerRadius::same(4),
                            stroke,
                            egui::StrokeKind::Inside,
                        );
                    }

                    // Speed badge pill when speed != 1.0
                    let clip_speed = clip.effective_speed();
                    if (clip_speed - 1.0).abs() > 0.01 && body_rect.width() > 38.0 {
                        let spd_label = if (clip_speed - clip_speed.round()).abs() < 0.01 {
                            format!("{:.0}x", clip_speed.round())
                        } else {
                            format!("{clip_speed:.2}x").trim_end_matches('0').trim_end_matches('.').to_string() + "x"
                        };
                        let clean_spd = if spd_label.ends_with("xx") {
                            spd_label.trim_end_matches('x').to_string() + "x"
                        } else {
                            spd_label
                        };
                        let spd_galley = lane_painter.layout_no_wrap(
                            clean_spd,
                            FontId::monospace(9.5),
                            Color32::WHITE,
                        );
                        let badge_sz = spd_galley.size() + Vec2::new(8.0, 3.0);
                        let badge_rect = Rect::from_min_size(
                            Pos2::new(
                                clip_rect.right() - badge_sz.x - 4.0,
                                clip_rect.top() + 2.0,
                            ),
                            badge_sz,
                        );
                        lane_painter.rect_filled(
                            badge_rect,
                            CornerRadius::same(3),
                            Color32::from_rgba_unmultiplied(12, 14, 20, 215),
                        );
                        lane_painter.rect_stroke(
                            badge_rect,
                            CornerRadius::same(3),
                            Stroke::new(1.0_f32, ACCENT_PURPLE_LIGHT),
                            egui::StrokeKind::Inside,
                        );
                        lane_painter.galley(
                            badge_rect.min + Vec2::new(4.0, 1.5),
                            spd_galley,
                            Color32::WHITE,
                        );
                    }

                    // Filmora-style draggable corner Fade-in & Fade-out handles (Video, Audio & Text)
                    let clip_hovered = hover_pos.is_some_and(|hp| clip_rect.contains(hp));
                    let active_fade_in = matches!(
                        app.drag,
                        TimelineDrag::AdjustFadeIn { clip_id, .. } if clip_id == clip.id
                    );
                    let active_fade_out = matches!(
                        app.drag,
                        TimelineDrag::AdjustFadeOut { clip_id, .. } if clip_id == clip.id
                    );
                    if fade_band.width() >= 28.0
                        && fade_band.height() >= 14.0
                        && (selected
                            || clip_hovered
                            || clip.fade_in_us > 0
                            || clip.fade_out_us > 0
                            || active_fade_in
                            || active_fade_out)
                    {
                        if !has_incoming_xfade {
                            let fi_rect =
                                fade_in_handle_rect(fade_band, clip.fade_in_us, px_per_us);
                            let fi_hovered =
                                hover_pos.is_some_and(|hp| fi_rect.expand(3.0).contains(hp));
                            let fi_poly = vec![
                                Pos2::new(fi_rect.left(), fi_rect.top()),
                                Pos2::new(fi_rect.right(), fi_rect.top() + 4.0),
                                Pos2::new(fi_rect.right(), fi_rect.bottom()),
                                Pos2::new(fi_rect.left(), fi_rect.bottom()),
                            ];
                            let (fi_fill, fi_stroke) = if active_fade_in || fi_hovered {
                                (Color32::WHITE, Stroke::new(1.2_f32, ACCENT_PURPLE))
                            } else if clip.fade_in_us > 0 {
                                (ACCENT_PURPLE_LIGHT, Stroke::new(1.0_f32, Color32::WHITE))
                            } else {
                                (
                                    Color32::from_rgba_unmultiplied(235, 240, 246, 185),
                                    Stroke::new(1.0_f32, Color32::WHITE),
                                )
                            };
                            lane_painter.add(Shape::convex_polygon(fi_poly, fi_fill, fi_stroke));
                        }

                        let fo_rect = fade_out_handle_rect(fade_band, clip.fade_out_us, px_per_us);
                        let fo_hovered = hover_pos.is_some_and(|hp| fo_rect.expand(3.0).contains(hp));
                        let fo_poly = vec![
                            Pos2::new(fo_rect.right(), fo_rect.top()),
                            Pos2::new(fo_rect.left(), fo_rect.top() + 4.0),
                            Pos2::new(fo_rect.left(), fo_rect.bottom()),
                            Pos2::new(fo_rect.right(), fo_rect.bottom()),
                        ];
                        let (fo_fill, fo_stroke) = if active_fade_out || fo_hovered {
                            (Color32::WHITE, Stroke::new(1.2_f32, ACCENT_PURPLE))
                        } else if clip.fade_out_us > 0 {
                            (ACCENT_PURPLE_LIGHT, Stroke::new(1.0_f32, Color32::WHITE))
                        } else {
                            (
                                Color32::from_rgba_unmultiplied(235, 240, 246, 185),
                                Stroke::new(1.0_f32, Color32::WHITE),
                            )
                        };
                        lane_painter.add(Shape::convex_polygon(fo_poly, fo_fill, fo_stroke));
                    }
                }

                // Second pass: draw transition indicators on top of both clips A and B
                for clip in &track.clips {
                    let Some(tr) = clip.transition_in else {
                        continue;
                    };
                    let prev_idx =
                        yuicut_core::find_previous_adjacent_or_overlapping_clip(track, clip.id);
                    let (zone_start_us, zone_end_us) = match tr.kind {
                        yuicut_core::TransitionKind::Crossfade => {
                            let Some(pi) = prev_idx else {
                                continue;
                            };
                            let overlap_end = track.clips[pi]
                                .timeline_end_us()
                                .min(clip.timeline_end_us());
                            if overlap_end <= clip.timeline_start_us {
                                continue;
                            }
                            (clip.timeline_start_us, overlap_end)
                        }
                        yuicut_core::TransitionKind::DipToBlack => {
                            let Some(pi) = prev_idx else {
                                continue;
                            };
                            let half = tr.duration_us / 2;
                            let start = (clip.timeline_start_us - half)
                                .max(track.clips[pi].timeline_start_us);
                            let end = (clip.timeline_start_us + half).min(clip.timeline_end_us());
                            (start, end)
                        }
                    };

                    let mut zx0 = time_to_x(zone_start_us);
                    let mut zx1 = time_to_x(zone_end_us);
                    if zx1 - zx0 < 10.0 {
                        let mid = (zx0 + zx1) * 0.5;
                        zx0 = mid - 5.0;
                        zx1 = mid + 5.0;
                    }
                    let zone_rect = Rect::from_min_max(
                        Pos2::new(zx0, y0 + 3.0),
                        Pos2::new(zx1, y1 - 3.0),
                    );
                    if !zone_rect.intersects(lane_clip_rect) {
                        continue;
                    }

                    match tr.kind {
                        yuicut_core::TransitionKind::Crossfade => {
                            lane_painter.rect_filled(
                                zone_rect,
                                CornerRadius::ZERO,
                                Color32::from_rgba_unmultiplied(124, 58, 237, 42),
                            );

                            let has_audio = clip_has_audio(&app.project, clip, track.kind)
                                || prev_idx.is_some_and(|pi| {
                                    clip_has_audio(&app.project, &track.clips[pi], track.kind)
                                });
                            let wave_rect_opt = clip_audio_wave_rect(
                                zone_rect,
                                track.kind,
                                has_audio,
                                track.collapsed,
                            );
                            let (video_band, audio_band) = match track.kind {
                                TrackKind::Audio => {
                                    (None, Some(wave_rect_opt.unwrap_or(zone_rect)))
                                }
                                _ => {
                                    if let Some(wr) = wave_rect_opt {
                                        let vb = (wr.top() - zone_rect.top() >= 4.0).then_some(
                                            Rect::from_min_max(
                                                zone_rect.min,
                                                Pos2::new(zone_rect.right(), wr.top()),
                                            ),
                                        );
                                        (vb, Some(wr))
                                    } else {
                                        (Some(zone_rect), None)
                                    }
                                }
                            };

                            if let Some(vb) = video_band {
                                draw_vegas_crossfade_band(&lane_painter, vb, false);
                            }
                            if let Some(ab) = audio_band {
                                draw_vegas_crossfade_band(&lane_painter, ab, true);
                            }

                            let is_sel = app.is_clip_selected(clip.id)
                                || prev_idx.is_some_and(|pi| {
                                    app.is_clip_selected(track.clips[pi].id)
                                });
                            let outer_stroke = if is_sel {
                                Stroke::new(1.6_f32, ACCENT_PURPLE_LIGHT)
                            } else {
                                Stroke::new(
                                    1.2_f32,
                                    Color32::from_rgba_unmultiplied(196, 181, 253, 200),
                                )
                            };
                            lane_painter.rect_stroke(
                                zone_rect,
                                CornerRadius::same(2),
                                outer_stroke,
                                egui::StrokeKind::Inside,
                            );

                            if zone_rect.width() >= 26.0 {
                                let label =
                                    format!("{:.1}s", tr.duration_us as f64 / 1_000_000.0);
                                let galley = lane_painter.layout_no_wrap(
                                    label,
                                    FontId::proportional(9.5),
                                    TEXT_PRIMARY,
                                );
                                let pill_sz = galley.size() + Vec2::new(8.0, 3.0);
                                let pill_center = video_band
                                    .filter(|b| b.height() >= 16.0)
                                    .unwrap_or(zone_rect)
                                    .center();
                                let pill_rect = Rect::from_center_size(pill_center, pill_sz);
                                lane_painter.rect_filled(
                                    pill_rect,
                                    CornerRadius::same(3),
                                    Color32::from_rgba_unmultiplied(15, 17, 23, 220),
                                );
                                lane_painter.rect_stroke(
                                    pill_rect,
                                    CornerRadius::same(3),
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(196, 181, 253, 120),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                lane_painter.galley(
                                    pill_rect.min + Vec2::new(4.0, 1.5),
                                    galley,
                                    TEXT_PRIMARY,
                                );
                            }
                        }
                        yuicut_core::TransitionKind::DipToBlack => {
                            let fill_col = Color32::from_rgba_unmultiplied(18, 18, 28, 132);
                            let border_col = Color32::from_rgba_unmultiplied(180, 184, 210, 200);
                            let x_col = Color32::from_rgba_unmultiplied(220, 224, 240, 175);
                            lane_painter.rect_filled(zone_rect, CornerRadius::same(3), fill_col);
                            lane_painter.rect_stroke(
                                zone_rect,
                                CornerRadius::same(3),
                                Stroke::new(1.2_f32, border_col),
                                egui::StrokeKind::Inside,
                            );
                            lane_painter.line_segment(
                                [zone_rect.left_top(), zone_rect.right_bottom()],
                                Stroke::new(1.2_f32, x_col),
                            );
                            lane_painter.line_segment(
                                [zone_rect.left_bottom(), zone_rect.right_top()],
                                Stroke::new(1.2_f32, x_col),
                            );

                            if zone_rect.width() >= 26.0 {
                                let label =
                                    format!("{:.1}s", tr.duration_us as f64 / 1_000_000.0);
                                let galley = lane_painter.layout_no_wrap(
                                    label,
                                    FontId::proportional(9.5),
                                    TEXT_PRIMARY,
                                );
                                let pill_sz = galley.size() + Vec2::new(8.0, 3.0);
                                let pill_rect = Rect::from_center_size(zone_rect.center(), pill_sz);
                                lane_painter.rect_filled(
                                    pill_rect,
                                    CornerRadius::same(3),
                                    Color32::from_rgba_unmultiplied(15, 17, 23, 210),
                                );
                                lane_painter.galley(
                                    pill_rect.min + Vec2::new(4.0, 1.5),
                                    galley,
                                    TEXT_PRIMARY,
                                );
                            }
                        }
                    }
                }

                // Third pass: draw keyframe diamonds on top of clips and transition overlays
                if !track.collapsed {
                    let ky = (y1 - 3.0) - 8.0;
                    let r = 4.5_f32;
                    let kf_stroke = Stroke::new(1.2_f32, Color32::from_rgb(15, 18, 26));
                    for clip in &track.clips {
                        if clip.keyframes.is_empty() {
                            continue;
                        }
                        let x0 = time_to_x(clip.timeline_start_us);
                        let x1 = time_to_x(clip.timeline_end_us());
                        if x1 < lane_clip_rect.left() || x0 > lane_clip_rect.right() {
                            continue;
                        }
                        let clip_right = x1.max(x0 + 6.0);
                        for kf_time_us in clip.keyframes.all_keyframe_times() {
                            let kx = time_to_x(clip.timeline_start_us + kf_time_us);
                            if kx < x0 || kx > clip_right {
                                continue;
                            }
                            let is_dragged = matches!(
                                app.drag,
                                TimelineDrag::MoveKeyframe {
                                    clip_id,
                                    current_time_us,
                                    ..
                                } if clip_id == clip.id
                                    && (current_time_us - kf_time_us).abs() <= KEYFRAME_TIME_TOL_US
                            );
                            let is_at_playhead = ((clip.timeline_start_us + kf_time_us)
                                - app.playhead_us)
                                .abs()
                                <= KEYFRAME_TIME_TOL_US;
                            let fill_col = if is_dragged || is_at_playhead {
                                ACCENT_PURPLE_LIGHT
                            } else {
                                Color32::from_rgb(250, 204, 21)
                            };
                            let diamond = vec![
                                Pos2::new(kx, ky - r),
                                Pos2::new(kx + r, ky),
                                Pos2::new(kx, ky + r),
                                Pos2::new(kx - r, ky),
                            ];
                            lane_painter.add(Shape::convex_polygon(diamond, fill_col, kf_stroke));
                        }
                    }
                }
}

fn draw_vegas_crossfade_band(painter: &egui::Painter, band: Rect, is_audio: bool) {
    if band.width() <= 0.5 || band.height() <= 0.5 {
        return;
    }
    const STEPS: usize = 16;
    let curve = if is_audio {
        Clip::vegas_audio_fade_curve
    } else {
        Clip::vegas_video_fade_curve
    };

    let mut pts_a = Vec::with_capacity(STEPS + 1);
    let mut pts_b = Vec::with_capacity(STEPS + 1);
    for s in 0..=STEPS {
        let u = s as f32 / STEPS as f32;
        let x = band.left() + u * band.width();
        let ya = band.bottom() - curve(1.0 - u) * band.height();
        let yb = band.bottom() - curve(u) * band.height();
        pts_a.push(Pos2::new(x, ya));
        pts_b.push(Pos2::new(x, yb));
    }

    let top_wedge_col = if is_audio {
        Color32::from_rgba_unmultiplied(10, 12, 18, 95)
    } else {
        Color32::from_rgba_unmultiplied(10, 12, 18, 125)
    };
    let side_a_col = if is_audio {
        Color32::from_rgba_unmultiplied(52, 211, 153, 36)
    } else {
        Color32::from_rgba_unmultiplied(139, 92, 246, 52)
    };
    let side_b_col = if is_audio {
        Color32::from_rgba_unmultiplied(110, 231, 183, 46)
    } else {
        Color32::from_rgba_unmultiplied(167, 139, 250, 68)
    };

    for s in 0..STEPS {
        let x0 = pts_a[s].x;
        let x1 = pts_a[s + 1].x;
        if x1 - x0 < 0.25 {
            continue;
        }
        let ya0 = pts_a[s].y;
        let ya1 = pts_a[s + 1].y;
        let yb0 = pts_b[s].y;
        let yb1 = pts_b[s + 1].y;

        let top_min_y0 = ya0.min(yb0);
        let top_min_y1 = ya1.min(yb1);
        if (top_min_y0 - band.top()) > 0.25 || (top_min_y1 - band.top()) > 0.25 {
            let quad = vec![
                Pos2::new(x0, band.top()),
                Pos2::new(x1, band.top()),
                Pos2::new(x1, top_min_y1),
                Pos2::new(x0, top_min_y0),
            ];
            painter.add(Shape::convex_polygon(quad, top_wedge_col, Stroke::NONE));
        }

        if ((yb0 - ya0).abs() > 0.25 || (yb1 - ya1).abs() > 0.25)
            && (ya0 - yb0) * (ya1 - yb1) >= 0.0
        {
            let u_mid = (s as f32 + 0.5) / STEPS as f32;
            let side_col = if u_mid < 0.5 { side_a_col } else { side_b_col };
            let quad = if ya0 <= yb0 && ya1 <= yb1 {
                vec![
                    Pos2::new(x0, ya0),
                    Pos2::new(x1, ya1),
                    Pos2::new(x1, yb1),
                    Pos2::new(x0, yb0),
                ]
            } else {
                vec![
                    Pos2::new(x0, yb0),
                    Pos2::new(x1, yb1),
                    Pos2::new(x1, ya1),
                    Pos2::new(x0, ya0),
                ]
            };
            painter.add(Shape::convex_polygon(quad, side_col, Stroke::NONE));
        }
    }

    let halo_stroke = Stroke::new(2.6_f32, Color32::from_rgba_unmultiplied(10, 12, 18, 155));
    painter.add(Shape::line(pts_a.clone(), halo_stroke));
    painter.add(Shape::line(pts_b.clone(), halo_stroke));

    let (stroke_a, stroke_b) = if is_audio {
        (
            Stroke::new(1.35_f32, Color32::from_rgba_unmultiplied(110, 231, 183, 215)),
            Stroke::new(1.45_f32, Color32::from_rgba_unmultiplied(220, 252, 231, 235)),
        )
    } else {
        (
            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(216, 180, 254, 225)),
            Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(245, 243, 255, 245)),
        )
    };
    painter.add(Shape::line(pts_a, stroke_a));
    painter.add(Shape::line(pts_b, stroke_b));
}
