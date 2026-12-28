mod clips;
mod geometry;
mod interaction;
mod toolbar;
mod tracks;

use crate::state::YuiCutApp;
use crate::theme::*;
use egui::{Align2, Context, CornerRadius, FontId, Frame, Pos2, Rect, Sense, Stroke, TopBottomPanel, Vec2};
use geometry::*;
pub(crate) use geometry::y_to_track_index;
use yuicut_core::*;

pub fn show_timeline_panel(app: &mut YuiCutApp, ctx: &Context) {
    TopBottomPanel::bottom("yuicut_timeline_panel")
        .resizable(true)
        .default_height(316.0)
        .min_height(180.0)
        .max_height(540.0)
        .frame(
            Frame::NONE
                .fill(BG_PANEL)
                .inner_margin(egui::Margin::same(8)),
        )
        .show(ctx, |ui| {
            toolbar::show_timeline_toolbar(app, ui);

            ui.separator();
            // 2. Main Timeline Canvas (Headers + Ruler + Tracks)
            let avail = ui.available_size();
            let total_tracks_h = total_tracks_height(&app.project.tracks);
            let content_h = (RULER_HEIGHT + total_tracks_h).max(avail.y);
            let (full_rect, _) = ui.allocate_exact_size(
                Vec2::new(avail.x, content_h.min(avail.y)),
                Sense::hover(),
            );

            let ruler_rect = Rect::from_min_max(
                Pos2::new(full_rect.left() + HEADER_WIDTH, full_rect.top()),
                Pos2::new(full_rect.right(), full_rect.top() + RULER_HEIGHT),
            );
            let tracks_rect = Rect::from_min_max(
                Pos2::new(full_rect.left() + HEADER_WIDTH, full_rect.top() + RULER_HEIGHT),
                full_rect.max,
            );
            app.timeline_viewport_width = tracks_rect.width();
            let canvas_rect = Rect::from_min_max(ruler_rect.min, tracks_rect.max);
            let response = ui.interact(
                canvas_rect,
                ui.make_persistent_id("timeline_canvas_interact"),
                Sense::click_and_drag(),
            );

            let max_scroll_y = (total_tracks_h - tracks_rect.height()).max(0.0);
            app.scroll_y_px = app.scroll_y_px.clamp(0.0, max_scroll_y);

            // Mouse wheel handling:
            // - Over timestamp ruler (or Ctrl + Wheel anywhere in timeline): zoom anchored at cursor
            // - Over timeline tracks: horizontal/vertical scroll
            let (hover_pos, scroll_delta, ctrl, shift, zoom_delta) = ctx.input(|i| {
                let raw = i.raw_scroll_delta;
                let smooth = i.smooth_scroll_delta;
                let delta = if raw.length_sq() > 0.0 { raw } else { smooth };
                (
                    i.pointer.hover_pos(),
                    delta,
                    i.modifiers.ctrl,
                    i.modifiers.shift,
                    i.zoom_delta(),
                )
            });

            let hovering_ruler = hover_pos.is_some_and(|p| ruler_rect.contains(p));
            let hovering_timeline = hover_pos.is_some_and(|p| full_rect.contains(p));
            let wants_zoom = (hovering_ruler && scroll_delta.y.abs() > 0.01)
                || (hovering_timeline
                    && ctrl
                    && (scroll_delta.y.abs() > 0.01 || (zoom_delta - 1.0).abs() > 0.001));

            if wants_zoom {
                let old_zoom = app.zoom_px_per_sec;
                let factor = if scroll_delta.y.abs() > 0.01 {
                    (1.15_f32).powf(scroll_delta.y / 40.0)
                } else {
                    zoom_delta
                };
                let new_zoom = (old_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);

                if let Some(pos) = hover_pos {
                    let local_x = (pos.x - tracks_rect.left()).max(0.0);
                    let time_at_cursor_s = (local_x + app.scroll_x_px) / old_zoom;
                    app.scroll_x_px = (time_at_cursor_s * new_zoom - local_x).max(0.0);
                }
                app.zoom_px_per_sec = new_zoom;
            } else if hovering_timeline {
                if scroll_delta.x.abs() > 0.01 {
                    app.scroll_x_px = (app.scroll_x_px - scroll_delta.x).max(0.0);
                } else if shift && scroll_delta.y.abs() > 0.01 {
                    app.scroll_x_px = (app.scroll_x_px - scroll_delta.y).max(0.0);
                } else if max_scroll_y > 0.0 && scroll_delta.y.abs() > 0.01 {
                    app.scroll_y_px = (app.scroll_y_px - scroll_delta.y).clamp(0.0, max_scroll_y);
                }
            }

            let base_y = tracks_rect.top() - app.scroll_y_px;
            app.timeline_tracks_rect = Some(tracks_rect);
            app.timeline_base_y = base_y;

            let painter = ui.painter_at(full_rect);
            painter.rect_filled(full_rect, CornerRadius::same(4), BG_DARKEST);

            let px_per_us = app.zoom_px_per_sec / 1_000_000.0;
            let scroll_x = app.scroll_x_px;
            let time_to_x = |t: TimeUs| -> f32 { tracks_rect.left() + (t as f32 * px_per_us) - scroll_x };
            let x_to_time = |x: f32| -> TimeUs {
                (((x - tracks_rect.left() + scroll_x) / px_per_us).round() as TimeUs).max(0)
            };

            // Draw Header corner & Ruler background & ticks
            let header_corner_rect = Rect::from_min_max(
                full_rect.left_top(),
                Pos2::new(full_rect.left() + HEADER_WIDTH, full_rect.top() + RULER_HEIGHT),
            );
            painter.rect_filled(header_corner_rect, CornerRadius::ZERO, BG_CARD);
            painter.text(
                Pos2::new(full_rect.left() + 10.0, ruler_rect.center().y),
                Align2::LEFT_CENTER,
                app.t().tl_tracks_corner,
                FontId::proportional(11.0),
                TEXT_MUTED,
            );
            painter.rect_filled(ruler_rect, CornerRadius::ZERO, BG_CARD);
            painter.line_segment(
                [
                    Pos2::new(full_rect.left(), ruler_rect.bottom()),
                    Pos2::new(full_rect.right(), ruler_rect.bottom()),
                ],
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );

            let step_secs: f32 = if app.zoom_px_per_sec >= 900.0 {
                0.1
            } else if app.zoom_px_per_sec >= 450.0 {
                0.2
            } else if app.zoom_px_per_sec >= 200.0 {
                0.5
            } else if app.zoom_px_per_sec >= 90.0 {
                1.0
            } else if app.zoom_px_per_sec >= 45.0 {
                2.0
            } else if app.zoom_px_per_sec >= 18.0 {
                5.0
            } else if app.zoom_px_per_sec >= 9.0 {
                10.0
            } else if app.zoom_px_per_sec >= 4.5 {
                15.0
            } else {
                30.0
            };
            let start_sec = (app.scroll_x_px / app.zoom_px_per_sec).floor().max(0.0);
            let end_sec =
                ((app.scroll_x_px + ruler_rect.width()) / app.zoom_px_per_sec).ceil() + step_secs;
            let mut s = (start_sec / step_secs).floor() * step_secs;
            while s <= end_sec {
                let x = time_to_x(secs_to_us(s as f64));
                if x >= ruler_rect.left() && x <= ruler_rect.right() {
                    painter.line_segment(
                        [
                            Pos2::new(x, ruler_rect.bottom() - 10.0),
                            Pos2::new(x, ruler_rect.bottom()),
                        ],
                        Stroke::new(1.0_f32, TEXT_MUTED),
                    );
                    let total_tenths = (s * 10.0).round() as i32;
                    let whole_secs = total_tenths / 10;
                    let frac_tenths = total_tenths % 10;
                    let mins = whole_secs / 60;
                    let secs = whole_secs % 60;
                    let label = if frac_tenths != 0 {
                        format!("{mins:02}:{secs:02}.{frac_tenths}")
                    } else {
                        format!("{mins:02}:{secs:02}")
                    };
                    painter.text(
                        Pos2::new(x + 3.0, ruler_rect.top() + 4.0),
                        Align2::LEFT_TOP,
                        label,
                        FontId::monospace(10.0),
                        TEXT_MUTED,
                    );
                }
                let mid_x = time_to_x(secs_to_us((s + step_secs * 0.5) as f64));
                if mid_x >= ruler_rect.left() && mid_x <= ruler_rect.right() {
                    painter.line_segment(
                        [
                            Pos2::new(mid_x, ruler_rect.bottom() - 5.0),
                            Pos2::new(mid_x, ruler_rect.bottom()),
                        ],
                        Stroke::new(1.0_f32, BORDER_SUBTLE),
                    );
                }
                s += step_secs;
            }

            let any_header_btn_hovered = tracks::draw_tracks_and_clips(app, ui, ctx, &painter, full_rect, tracks_rect, base_y, px_per_us, scroll_x, hover_pos, &time_to_x, &x_to_time);
            interaction::handle_interactions_and_overlays(app, ui, ctx, &painter, &response, full_rect, ruler_rect, tracks_rect, base_y, px_per_us, any_header_btn_hovered, hover_pos, &time_to_x, &x_to_time);

            let has_hovered_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
            if has_hovered_files {
                let drop_painter = painter.with_clip_rect(tracks_rect);
                drop_painter.rect_filled(
                    tracks_rect,
                    CornerRadius::same(4),
                    egui::Color32::from_rgba_unmultiplied(139, 92, 246, 26),
                );
                drop_painter.rect_stroke(
                    tracks_rect,
                    CornerRadius::same(4),
                    Stroke::new(2.0_f32, ACCENT_PURPLE_LIGHT),
                    egui::StrokeKind::Inside,
                );
                if let Some(pos) = hover_pos {
                    if tracks_rect.contains(pos) {
                        drop_painter.line_segment(
                            [
                                Pos2::new(pos.x, tracks_rect.top()),
                                Pos2::new(pos.x, tracks_rect.bottom()),
                            ],
                            Stroke::new(2.0_f32, ACCENT_PURPLE_LIGHT),
                        );
                    }
                }
            }
        });
}
