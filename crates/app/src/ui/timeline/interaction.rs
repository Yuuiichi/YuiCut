use super::geometry::*;
use crate::state::{LeftTab, TimelineDrag, YuiCutApp};
use crate::theme::*;
use crate::ui::icons::{paint_icon, Icon};
use egui::{Align2, Button, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2};
use yuicut_core::*;

fn hit_test_marker(
    markers: &[TimelineMarker],
    pos: Pos2,
    ruler_rect: Rect,
    time_to_x: &dyn Fn(TimeUs) -> f32,
) -> Option<uuid::Uuid> {
    if !ruler_rect.contains(pos) {
        return None;
    }
    for marker in markers.iter().rev() {
        let mx = time_to_x(marker.time_us);
        let pin_rect = Rect::from_min_max(
            Pos2::new(mx - 7.0, ruler_rect.top()),
            Pos2::new(mx + 7.0, ruler_rect.bottom()),
        );
        if pin_rect.contains(pos) {
            return Some(marker.id);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_interactions_and_overlays(
    app: &mut YuiCutApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    painter: &egui::Painter,
    response: &egui::Response,
    full_rect: Rect,
    ruler_rect: Rect,
    tracks_rect: Rect,
    base_y: f32,
    px_per_us: f32,
    any_header_btn_hovered: bool,
    hover_pos: Option<Pos2>,
    time_to_x: &dyn Fn(TimeUs) -> f32,
    x_to_time: &dyn Fn(f32) -> TimeUs,
) {
    let t = app.t();
    let modal_open = app.export_modal.open
        || app.preferences_modal_open
        || app.help_modal_open
        || app.pending_confirm.is_some()
        || app.pending_autosave_recovery;
    let body_clip_rect = Rect::from_min_max(
        Pos2::new(full_rect.left(), tracks_rect.top()),
        full_rect.max,
    );
    let body_painter = painter.with_clip_rect(body_clip_rect);
            // 3. Pointer Interactions (Media Drag Drop, Track Resize, Scrubbing, Clip Select, Drag, Trim, Volume)
            let (primary_pressed, primary_down, primary_double_clicked, latest_pos) =
                ctx.input(|i| {
                    (
                        i.pointer.primary_pressed(),
                        i.pointer.primary_down(),
                        i.pointer.button_double_clicked(egui::PointerButton::Primary),
                        i.pointer.latest_pos(),
                    )
                });

            // 3a. Dragging media from Medios bin -> Live placement preview & drop
            if let Some(drag_asset_id) = app.dragging_asset_id {
                let asset_opt = app.project.find_asset(drag_asset_id).cloned();
                if let (Some(pos), Some(asset)) = (latest_pos, asset_opt) {
                    let over_drop_zone =
                        pos.x >= tracks_rect.left() && full_rect.y_range().contains(pos.y);
                    if over_drop_zone {
                        let expected_kind = match asset.kind {
                            MediaKind::Audio => TrackKind::Audio,
                            _ => TrackKind::Video,
                        };
                        let hovered_ti = y_to_track_index(&app.project.tracks, pos.y, base_y)
                            .filter(|&ti| {
                                let t = &app.project.tracks[ti];
                                !t.locked && t.kind == expected_kind
                            });
                        let target_ti = hovered_ti.or_else(|| {
                            app.project
                                .first_track_index(expected_kind)
                                .filter(|&ti| !app.project.tracks[ti].locked)
                        });

                        if let Some(ti) = target_ti {
                            let raw_start = x_to_time(pos.x);
                            let (snapped_start, guide) = if app.snap_enabled {
                                snap_time(
                                    &app.project,
                                    raw_start,
                                    None,
                                    app.playhead_us,
                                    (12.0 / px_per_us).round() as TimeUs,
                                )
                            } else {
                                (raw_start, None)
                            };
                            app.snap_guide_us = guide;

                            let (y0, y1) = track_y_range(&app.project.tracks, ti, base_y);
                            let px0 = time_to_x(snapped_start);
                            let px1 = time_to_x(snapped_start + asset.duration_us).max(px0 + 16.0);
                            let preview_rect = Rect::from_min_max(
                                Pos2::new(px0, y0 + 3.0),
                                Pos2::new(px1, y1 - 3.0),
                            );
                            let drop_painter = ui.painter_at(tracks_rect);
                            drop_painter.rect_filled(
                                preview_rect,
                                CornerRadius::same(4),
                                Color32::from_rgba_unmultiplied(142, 68, 236, 95),
                            );
                            drop_painter.rect_stroke(
                                preview_rect,
                                CornerRadius::same(4),
                                Stroke::new(2.0_f32, ACCENT_PURPLE_LIGHT),
                                egui::StrokeKind::Inside,
                            );
                            let drop_text = format!(
                                "+ {} ({})",
                                asset.name,
                                format_timecode(asset.duration_us, app.project.fps)
                            );
                            drop_painter
                                .with_clip_rect(preview_rect.shrink(4.0))
                                .text(
                                    Pos2::new(preview_rect.left() + 8.0, preview_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    drop_text,
                                    FontId::proportional(11.5),
                                    Color32::WHITE,
                                );

                            if !primary_down {
                                app.add_asset_at_track_time(drag_asset_id, ti, snapped_start);
                                app.dragging_asset_id = None;
                                app.snap_guide_us = None;
                            }
                        } else if !primary_down {
                            app.dragging_asset_id = None;
                            app.snap_guide_us = None;
                        }
                    } else if !primary_down {
                        app.dragging_asset_id = None;
                        app.snap_guide_us = None;
                    }
                } else if !primary_down {
                    app.dragging_asset_id = None;
                    app.snap_guide_us = None;
                }
            }

            let playhead_px = time_to_x(app.playhead_us);
            let playhead_visible =
                playhead_px >= tracks_rect.left() && playhead_px <= tracks_rect.right();
            let min_pill_cy = tracks_rect.top() + 20.0;
            let max_pill_cy = (tracks_rect.bottom() - 20.0).max(min_pill_cy);
            let split_pill_cy =
                (tracks_rect.top() + app.split_pill_y_offset).clamp(min_pill_cy, max_pill_cy);
            let split_pill_rect = if playhead_visible && tracks_rect.height() >= 40.0 {
                Some(Rect::from_center_size(
                    Pos2::new(playhead_px, split_pill_cy),
                    Vec2::new(26.0, 36.0),
                ))
            } else {
                None
            };
            let mut hovering_split_pill = false;
            let mut started_split_pill_drag = false;
            if let Some(pill_r) = split_pill_rect {
                if matches!(app.drag, TimelineDrag::None) && app.dragging_asset_id.is_none() {
                    let pill_resp = ui
                        .interact(
                            pill_r,
                            ui.make_persistent_id("playhead_split_btn"),
                            Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(t.tl_split_pill_tip);
                    hovering_split_pill = pill_resp.hovered();
                    if primary_pressed
                        && !modal_open
                        && !ctx.memory(|m| m.any_popup_open())
                        && latest_pos.is_some_and(|pos| pill_r.contains(pos))
                    {
                        if let Some(pos) = latest_pos {
                            app.selected_media_ids.clear();
                            app.drag = TimelineDrag::ScrubbingFromSplitPill {
                                was_playing: app.is_playing,
                                press_x: pos.x,
                                press_y: pos.y,
                                grab_offset_y: pos.y - split_pill_cy,
                                dragged: false,
                                scrubbed_x: false,
                            };
                            started_split_pill_drag = true;
                        }
                    }
                }
            }

            // Hover cursor feedback & highlight for track borders, clip edges, fade handles & volume line
            let hovered_resize_ti = if !hovering_split_pill
                && !any_header_btn_hovered
                && app.dragging_asset_id.is_none()
                && matches!(app.drag, TimelineDrag::None)
            {
                hover_pos.and_then(|hp| {
                    hit_track_resize_border(&app.project.tracks, hp, full_rect, tracks_rect, base_y)
                })
            } else {
                None
            };
            let active_resize_ti = match app.drag {
                TimelineDrag::ResizeTrack { track_idx, .. } => Some(track_idx),
                _ => hovered_resize_ti,
            };
            if let Some(ti) = active_resize_ti {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                let (_, ry1) = track_y_range(&app.project.tracks, ti, base_y);
                if ry1 >= tracks_rect.top() && ry1 <= tracks_rect.bottom() + RESIZE_BORDER_HIT_PX {
                    let line_right = if matches!(app.drag, TimelineDrag::ResizeTrack { .. }) {
                        full_rect.right()
                    } else {
                        full_rect.left() + HEADER_WIDTH
                    };
                    body_painter.line_segment(
                        [Pos2::new(full_rect.left(), ry1), Pos2::new(line_right, ry1)],
                        Stroke::new(2.5_f32, ACCENT_PURPLE_LIGHT),
                    );
                }
            } else if let TimelineDrag::ReorderTrack {
                track_idx,
                started,
                insert_slot,
                ..
            } = app.drag
            {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                if started
                    && insert_slot_to_target_idx(track_idx, insert_slot).is_some()
                    && !app.project.tracks.is_empty()
                {
                    let raw_y = if insert_slot == 0 {
                        track_y_range(&app.project.tracks, 0, base_y).0
                    } else if insert_slot >= app.project.tracks.len() {
                        track_y_range(&app.project.tracks, app.project.tracks.len() - 1, base_y).1
                    } else {
                        track_y_range(&app.project.tracks, insert_slot, base_y).0
                    };
                    let slot_y = raw_y.clamp(tracks_rect.top() + 1.5, tracks_rect.bottom() - 1.5);
                    body_painter.line_segment(
                        [
                            Pos2::new(full_rect.left(), slot_y),
                            Pos2::new(full_rect.right(), slot_y),
                        ],
                        Stroke::new(3.0_f32, ACCENT_PURPLE_LIGHT),
                    );
                    body_painter.circle_filled(
                        Pos2::new(full_rect.left() + 4.0, slot_y),
                        4.0,
                        ACCENT_PURPLE_LIGHT,
                    );
                }
            } else if matches!(
                app.drag,
                TimelineDrag::ScrubbingFromSplitPill { dragged: true, .. }
                    | TimelineDrag::MoveKeyframe { .. }
            ) {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if matches!(app.drag, TimelineDrag::AdjustVolume { .. }) {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
            } else if matches!(
                app.drag,
                TimelineDrag::TrimLeft { .. }
                    | TimelineDrag::TrimRight { .. }
                    | TimelineDrag::AdjustFadeIn { .. }
                    | TimelineDrag::AdjustFadeOut { .. }
            ) {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            } else if !hovering_split_pill && app.dragging_asset_id.is_none() {
                if let Some(hp) = hover_pos {
                    if tracks_rect.contains(hp) {
                        if hit_test_keyframe(app, hp, tracks_rect, base_y, time_to_x).is_some() {
                            ctx.set_cursor_icon(egui::CursorIcon::Grab);
                        } else if let Some((_, hit_kind)) =
                            hit_test_clip(app, hp, tracks_rect, base_y, time_to_x, px_per_us)
                        {
                            match hit_kind {
                                HitKind::LeftEdge
                                | HitKind::RightEdge
                                | HitKind::FadeIn
                                | HitKind::FadeOut => {
                                    ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                }
                                HitKind::VolumeLine => {
                                    ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                                }
                                HitKind::Body => {}
                            }
                        }
                    }
                }
            }

            if primary_double_clicked
                && !modal_open
                && !any_header_btn_hovered
                && !hovering_split_pill
            {
                if let Some(pos) = latest_pos {
                    if let Some(ti) = hit_track_resize_border(
                        &app.project.tracks,
                        pos,
                        full_rect,
                        tracks_rect,
                        base_y,
                    ) {
                        app.project.tracks[ti].custom_height = None;
                        app.project.tracks[ti].collapsed = false;
                    }
                }
            }

            if response.double_clicked() && !modal_open && !hovering_split_pill {
                if let Some(pos) = response.interact_pointer_pos().or(latest_pos) {
                    if let Some((clip_id, _kf_time_us)) =
                        hit_test_keyframe(app, pos, tracks_rect, base_y, time_to_x)
                    {
                        app.select_single_clip(clip_id);
                        app.left_tab = LeftTab::Inspector;
                    } else if let Some((clip_id, hit_kind)) =
                        hit_test_clip(app, pos, tracks_rect, base_y, time_to_x, px_per_us)
                    {
                        if matches!(hit_kind, HitKind::VolumeLine) {
                            let needs_reset =
                                app.project.find_clip(clip_id).is_some_and(|(ti, c)| {
                                    !app.project.tracks[ti].locked && (c.volume - 1.0).abs() > 1e-4
                                });
                            if needs_reset {
                                app.push_undo_snapshot();
                                if let Some((_, c)) = app.project.find_clip_mut(clip_id) {
                                    c.volume = 1.0;
                                }
                                app.restart_audio_from_playhead();
                            }
                        } else {
                            app.select_single_clip(clip_id);
                            app.left_tab = LeftTab::Inspector;
                        }
                    }
                }
            }

            let mut started_track_resize = false;
            if !modal_open
                && !any_header_btn_hovered
                && !hovering_split_pill
                && !started_split_pill_drag
                && app.dragging_asset_id.is_none()
                && primary_pressed
                && !ctx.memory(|m| m.any_popup_open())
            {
                if let Some(pos) = latest_pos {
                    if let Some(ti) = hit_track_resize_border(
                        &app.project.tracks,
                        pos,
                        full_rect,
                        tracks_rect,
                        base_y,
                    ) {
                        let start_height = track_height(&app.project.tracks[ti]);
                        app.drag = TimelineDrag::ResizeTrack {
                            track_idx: ti,
                            start_y: pos.y,
                            start_height,
                        };
                        started_track_resize = true;
                    }
                }
            }

            let mut started_track_reorder = false;
            if !modal_open
                && !started_track_resize
                && !any_header_btn_hovered
                && !hovering_split_pill
                && !started_split_pill_drag
                && app.dragging_asset_id.is_none()
                && primary_pressed
                && !ctx.memory(|m| m.any_popup_open())
                && app.project.tracks.len() > 1
            {
                if let Some(pos) = latest_pos {
                    if let Some(ti) = hit_track_drag_grip(
                        &app.project.tracks,
                        pos,
                        full_rect,
                        tracks_rect,
                        base_y,
                    ) {
                        app.drag = TimelineDrag::ReorderTrack {
                            track_idx: ti,
                            press_y: pos.y,
                            started: false,
                            insert_slot: ti,
                        };
                        started_track_reorder = true;
                    }
                }
            }

            if !started_track_resize
                && !started_track_reorder
                && !hovering_split_pill
                && !started_split_pill_drag
                && app.dragging_asset_id.is_none()
                && primary_pressed
                && response.is_pointer_button_down_on()
            {
                if let Some(pos) = latest_pos {
                    let playhead_snap_threshold_us = (10.0 / px_per_us).round() as TimeUs;
                    if ruler_rect.contains(pos) {
                        app.selected_media_ids.clear();
                        if let Some(marker_id) =
                            hit_test_marker(&app.project.markers, pos, ruler_rect, time_to_x)
                        {
                            if let Some(target_us) = app
                                .project
                                .markers
                                .iter()
                                .find(|m| m.id == marker_id)
                                .map(|m| m.time_us)
                            {
                                app.jump_to_time(target_us);
                                app.snap_guide_us = None;
                            }
                        } else {
                            let was_playing = app.is_playing;
                            app.stop_playback();
                            let raw = x_to_time(pos.x);
                            let (snapped, guide) = if app.snap_enabled {
                                snap_playhead_time(&app.project, raw, playhead_snap_threshold_us)
                            } else {
                                (raw, None)
                            };
                            app.playhead_us = snapped;
                            app.snap_guide_us = guide;
                            app.drag = TimelineDrag::ScrubbingPlayhead { was_playing };
                        }
                    } else if tracks_rect.contains(pos) {
                        app.selected_media_ids.clear();
                        let multi_mod = ctx.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                        if let Some((clip_id, kf_time_us)) =
                            hit_test_keyframe(app, pos, tracks_rect, base_y, time_to_x)
                        {
                            app.select_single_clip(clip_id);
                            if let Some((ti, clip)) = app.project.find_clip(clip_id) {
                                let clip_start = clip.timeline_start_us;
                                let orig_keyframes = clip.keyframes.clone();
                                let track_locked = app.project.tracks[ti].locked;
                                app.jump_to_time(clip_start + kf_time_us);
                                if !track_locked {
                                    app.drag = TimelineDrag::MoveKeyframe {
                                        clip_id,
                                        orig_time_us: kf_time_us,
                                        current_time_us: kf_time_us,
                                        orig_keyframes,
                                        snapshot_pushed: false,
                                    };
                                }
                            }
                        } else if let Some((clip_id, hit_kind)) =
                            hit_test_clip(app, pos, tracks_rect, base_y, time_to_x, px_per_us)
                        {
                            if multi_mod {
                                app.toggle_clip_selection(clip_id);
                            } else {
                                if !app.is_clip_selected(clip_id) {
                                    app.select_single_clip(clip_id);
                                } else {
                                    app.selected_clip_id = Some(clip_id);
                                    app.selected_media_ids.clear();
                                }
                                let (track_locked, cur_fade_in, cur_fade_out) = app
                                    .project
                                    .find_clip(clip_id)
                                    .map(|(ti, c)| {
                                        (
                                            app.project.tracks[ti].locked,
                                            c.fade_in_us,
                                            c.fade_out_us,
                                        )
                                    })
                                    .unwrap_or((false, 0, 0));
                                match hit_kind {
                                    HitKind::FadeIn => {
                                        if !track_locked {
                                            app.drag = TimelineDrag::AdjustFadeIn {
                                                clip_id,
                                                start_x: pos.x,
                                                start_fade_us: cur_fade_in,
                                                snapshot_pushed: false,
                                            };
                                        }
                                    }
                                    HitKind::FadeOut => {
                                        if !track_locked {
                                            app.drag = TimelineDrag::AdjustFadeOut {
                                                clip_id,
                                                start_x: pos.x,
                                                start_fade_us: cur_fade_out,
                                                snapshot_pushed: false,
                                            };
                                        }
                                    }
                                    HitKind::LeftEdge => {
                                        if !track_locked {
                                            app.drag = TimelineDrag::TrimLeft {
                                                clip_id,
                                                snapshot_pushed: false,
                                            };
                                        }
                                    }
                                    HitKind::RightEdge => {
                                        if !track_locked {
                                            app.drag = TimelineDrag::TrimRight {
                                                clip_id,
                                                snapshot_pushed: false,
                                            };
                                        }
                                    }
                                    HitKind::VolumeLine => {
                                        if !track_locked {
                                            app.drag = TimelineDrag::AdjustVolume {
                                                clip_id,
                                                press_y: pos.y,
                                                started: false,
                                                snapshot_pushed: false,
                                            };
                                        }
                                    }
                                    HitKind::Body => {
                                        let clip_start = app
                                            .project
                                            .find_clip(clip_id)
                                            .map(|(_, c)| c.timeline_start_us)
                                            .unwrap_or(0);
                                        let group_origins = if app.selected_clip_ids.len() > 1
                                            && app.selected_clip_ids.contains(&clip_id)
                                        {
                                            app.selected_clip_ids
                                                .iter()
                                                .filter_map(|&cid| {
                                                    app.project.find_clip(cid).and_then(|(ti, c)| {
                                                        (!app.project.tracks[ti].locked)
                                                            .then_some((cid, c.timeline_start_us))
                                                    })
                                                })
                                                .collect()
                                        } else if !track_locked {
                                            vec![(clip_id, clip_start)]
                                        } else {
                                            Vec::new()
                                        };
                                        if !group_origins.is_empty() {
                                            let offset_us = x_to_time(pos.x) - clip_start;
                                            app.drag = TimelineDrag::MoveClip {
                                                clip_id,
                                                offset_us,
                                                press_x: pos.x,
                                                started: false,
                                                snapshot_pushed: false,
                                                group_origins,
                                            };
                                        }
                                    }
                                }
                            }
                        } else {
                            app.drag = TimelineDrag::MarqueeSelect {
                                anchor: pos,
                                current: pos,
                                additive: multi_mod,
                                initial_selection: if multi_mod {
                                    app.selected_clip_ids.clone()
                                } else {
                                    Vec::new()
                                },
                                was_playing: app.is_playing,
                                dragged: false,
                            };
                        }
                    }
                }
            }

            if primary_down && !matches!(app.drag, TimelineDrag::None) {
                if let Some(pos) = latest_pos {
                    let snap_threshold_us = (12.0 / px_per_us).round() as TimeUs;
                    let playhead_snap_threshold_us = (10.0 / px_per_us).round() as TimeUs;
                    match app.drag.clone() {
                        TimelineDrag::ScrubbingPlayhead { .. } => {
                            let raw = x_to_time(pos.x);
                            let (snapped, guide) = if app.snap_enabled {
                                snap_playhead_time(&app.project, raw, playhead_snap_threshold_us)
                            } else {
                                (raw, None)
                            };
                            app.playhead_us = snapped;
                            app.snap_guide_us = guide;
                        }
                        TimelineDrag::ScrubbingFromSplitPill {
                            was_playing,
                            press_x,
                            press_y,
                            grab_offset_y,
                            mut dragged,
                            mut scrubbed_x,
                        } => {
                            let moved_x = (pos.x - press_x).abs() > 3.0;
                            let moved_y = (pos.y - press_y).abs() > 3.0;
                            let prev_dragged = dragged;
                            let prev_scrubbed_x = scrubbed_x;
                            if !dragged && (moved_x || moved_y) {
                                dragged = true;
                            }
                            if !scrubbed_x && moved_x {
                                scrubbed_x = true;
                                app.stop_playback();
                            }
                            if dragged != prev_dragged || scrubbed_x != prev_scrubbed_x {
                                app.drag = TimelineDrag::ScrubbingFromSplitPill {
                                    was_playing,
                                    press_x,
                                    press_y,
                                    grab_offset_y,
                                    dragged,
                                    scrubbed_x,
                                };
                            }
                            if dragged {
                                let max_off = (tracks_rect.height() - 20.0).max(20.0);
                                app.split_pill_y_offset =
                                    (pos.y - grab_offset_y - tracks_rect.top()).clamp(20.0, max_off);
                                if scrubbed_x {
                                    let raw = x_to_time(pos.x);
                                    let (snapped, guide) = if app.snap_enabled {
                                        snap_playhead_time(&app.project, raw, playhead_snap_threshold_us)
                                    } else {
                                        (raw, None)
                                    };
                                    app.playhead_us = snapped;
                                    app.snap_guide_us = guide;
                                }
                            }
                        }
                        TimelineDrag::MoveClip {
                            clip_id,
                            offset_us,
                            press_x,
                            mut started,
                            mut snapshot_pushed,
                            group_origins,
                        } => {
                            if !started && (pos.x - press_x).abs() > 3.0 {
                                started = true;
                            }
                            if started && !group_origins.is_empty() {
                                if !snapshot_pushed {
                                    app.push_undo_snapshot();
                                    snapshot_pushed = true;
                                }
                                let raw_start = (x_to_time(pos.x) - offset_us).max(0);
                                let (new_start, guide) = if app.snap_enabled {
                                    let exclude_ids: Vec<uuid::Uuid> = if group_origins.len() > 1 {
                                        group_origins.iter().map(|(cid, _)| *cid).collect()
                                    } else {
                                        vec![clip_id]
                                    };
                                    snap_time_excluding(
                                        &app.project,
                                        raw_start,
                                        &exclude_ids,
                                        app.playhead_us,
                                        snap_threshold_us,
                                    )
                                } else {
                                    (raw_start, None)
                                };
                                app.snap_guide_us = guide;

                                if group_origins.len() > 1 {
                                    if let Some((_, primary_origin)) =
                                        group_origins.iter().find(|(cid, _)| *cid == clip_id)
                                    {
                                        let delta_us = new_start - *primary_origin;
                                        app.move_clip_group(&group_origins, delta_us);
                                    }
                                } else if let Some(target_ti) =
                                    y_to_track_index(&app.project.tracks, pos.y, base_y)
                                {
                                    let prev_ti =
                                        app.project.find_clip(clip_id).map(|(ti, _)| ti);
                                    if move_clip(&mut app.project, clip_id, target_ti, new_start)
                                        .is_ok()
                                    {
                                        yuicut_core::sync_transitions_on_track(
                                            &mut app.project,
                                            target_ti,
                                            app.auto_crossfade,
                                        );
                                        if let Some(old_ti) = prev_ti {
                                            if old_ti != target_ti {
                                                yuicut_core::sync_transitions_on_track(
                                                    &mut app.project,
                                                    old_ti,
                                                    app.auto_crossfade,
                                                );
                                            }
                                        }
                                    }
                                }

                                app.drag = TimelineDrag::MoveClip {
                                    clip_id,
                                    offset_us,
                                    press_x,
                                    started,
                                    snapshot_pushed,
                                    group_origins,
                                };
                            }
                        }
                        TimelineDrag::TrimLeft {
                            clip_id,
                            snapshot_pushed,
                        } => {
                            let is_unlocked = app
                                .project
                                .find_clip(clip_id)
                                .is_some_and(|(ti, _)| !app.project.tracks[ti].locked);
                            if is_unlocked {
                                if !snapshot_pushed {
                                    app.push_undo_snapshot();
                                    app.drag = TimelineDrag::TrimLeft {
                                        clip_id,
                                        snapshot_pushed: true,
                                    };
                                }
                                let raw = x_to_time(pos.x);
                                let (snapped, guide) = if app.snap_enabled {
                                    snap_time(
                                        &app.project,
                                        raw,
                                        Some(clip_id),
                                        app.playhead_us,
                                        snap_threshold_us,
                                    )
                                } else {
                                    (raw, None)
                                };
                                app.snap_guide_us = guide;
                                if trim_clip_left(&mut app.project, clip_id, snapped).is_ok() {
                                    if let Some((ti, _)) = app.project.find_clip(clip_id) {
                                        yuicut_core::sync_transitions_on_track(
                                            &mut app.project,
                                            ti,
                                            app.auto_crossfade,
                                        );
                                    }
                                }
                            }
                        }
                        TimelineDrag::TrimRight {
                            clip_id,
                            snapshot_pushed,
                        } => {
                            let is_unlocked = app
                                .project
                                .find_clip(clip_id)
                                .is_some_and(|(ti, _)| !app.project.tracks[ti].locked);
                            if is_unlocked {
                                if !snapshot_pushed {
                                    app.push_undo_snapshot();
                                    app.drag = TimelineDrag::TrimRight {
                                        clip_id,
                                        snapshot_pushed: true,
                                    };
                                }
                                let raw = x_to_time(pos.x);
                                let (snapped, guide) = if app.snap_enabled {
                                    snap_time(
                                        &app.project,
                                        raw,
                                        Some(clip_id),
                                        app.playhead_us,
                                        snap_threshold_us,
                                    )
                                } else {
                                    (raw, None)
                                };
                                app.snap_guide_us = guide;
                                if trim_clip_right(&mut app.project, clip_id, snapped).is_ok() {
                                    if let Some((ti, _)) = app.project.find_clip(clip_id) {
                                        yuicut_core::sync_transitions_on_track(
                                            &mut app.project,
                                            ti,
                                            app.auto_crossfade,
                                        );
                                    }
                                }
                            }
                        }
                        TimelineDrag::AdjustVolume {
                            clip_id,
                            press_y,
                            mut started,
                            mut snapshot_pushed,
                        } => {
                            let is_unlocked = app
                                .project
                                .find_clip(clip_id)
                                .is_some_and(|(ti, _)| !app.project.tracks[ti].locked);
                            if is_unlocked {
                                if !started && (pos.y - press_y).abs() >= 3.0 {
                                    started = true;
                                }
                                if started {
                                    if !snapshot_pushed {
                                        app.push_undo_snapshot();
                                        snapshot_pushed = true;
                                    }
                                    app.drag = TimelineDrag::AdjustVolume {
                                        clip_id,
                                        press_y,
                                        started,
                                        snapshot_pushed,
                                    };
                                    let wave_info =
                                        app.project.find_clip(clip_id).and_then(|(ti, c)| {
                                            let (y0, y1) =
                                                track_y_range(&app.project.tracks, ti, base_y);
                                            let cx0 = time_to_x(c.timeline_start_us);
                                            let cx1 =
                                                time_to_x(c.timeline_end_us()).max(cx0 + 6.0);
                                            let crect = Rect::from_min_max(
                                                Pos2::new(cx0, y0 + 3.0),
                                                Pos2::new(cx1, y1 - 3.0),
                                            );
                                            let has_aud = clip_has_audio(
                                                &app.project,
                                                c,
                                                app.project.tracks[ti].kind,
                                            );
                                            clip_audio_wave_rect(
                                                crect,
                                                app.project.tracks[ti].kind,
                                                has_aud,
                                                app.project.tracks[ti].collapsed,
                                            )
                                        });
                                    if let Some(wave_rect) = wave_info {
                                        let new_vol = y_to_volume(pos.y, wave_rect);
                                        if let Some((_, c)) = app.project.find_clip_mut(clip_id) {
                                            c.volume = new_vol;
                                        }
                                        // Floating volume percentage pill
                                        let tip_painter = ctx.layer_painter(egui::LayerId::new(
                                            egui::Order::Tooltip,
                                            egui::Id::new("volume_drag_tooltip"),
                                        ));
                                        let label = t.fmt_volume_drag(new_vol);
                                        let galley = tip_painter.layout_no_wrap(
                                            label,
                                            FontId::proportional(11.5),
                                            TEXT_PRIMARY,
                                        );
                                        let tip_rect = Rect::from_min_size(
                                            pos + Vec2::new(12.0, -24.0),
                                            galley.size() + Vec2::new(14.0, 8.0),
                                        );
                                        tip_painter.rect_filled(
                                            tip_rect,
                                            CornerRadius::same(4),
                                            BG_DARKEST,
                                        );
                                        tip_painter.rect_stroke(
                                            tip_rect,
                                            CornerRadius::same(4),
                                            Stroke::new(1.0_f32, ACCENT_PURPLE_LIGHT),
                                            egui::StrokeKind::Inside,
                                        );
                                        tip_painter.galley(
                                            tip_rect.min + Vec2::new(7.0, 4.0),
                                            galley,
                                            TEXT_PRIMARY,
                                        );
                                    }
                                }
                            }
                        }
                        TimelineDrag::AdjustFadeIn {
                            clip_id,
                            start_x,
                            start_fade_us,
                            mut snapshot_pushed,
                        } => {
                            let is_unlocked = app
                                .project
                                .find_clip(clip_id)
                                .is_some_and(|(ti, _)| !app.project.tracks[ti].locked);
                            if is_unlocked {
                                if !snapshot_pushed {
                                    app.push_undo_snapshot();
                                    snapshot_pushed = true;
                                    app.drag = TimelineDrag::AdjustFadeIn {
                                        clip_id,
                                        start_x,
                                        start_fade_us,
                                        snapshot_pushed,
                                    };
                                }
                                if let Some((_, clip)) = app.project.find_clip_mut(clip_id) {
                                    let delta_us = ((pos.x - start_x) / px_per_us).round() as TimeUs;
                                    let raw_us = (start_fade_us + delta_us).max(0);
                                    let snapped_us = if (raw_us as f32 * px_per_us) < 4.0 {
                                        0
                                    } else {
                                        raw_us
                                    };
                                    let max_fi = clip.duration_us.saturating_sub(clip.fade_out_us);
                                    let new_fi = snapped_us.min(max_fi);
                                    clip.fade_in_us = new_fi;

                                    let tip_painter = ctx.layer_painter(egui::LayerId::new(
                                        egui::Order::Tooltip,
                                        egui::Id::new("fade_drag_tooltip"),
                                    ));
                                    let label = format!("Fade-in: +{}", format_fade_duration(new_fi));
                                    let galley = tip_painter.layout_no_wrap(
                                        label,
                                        FontId::proportional(11.5),
                                        TEXT_PRIMARY,
                                    );
                                    let tip_rect = Rect::from_min_size(
                                        pos + Vec2::new(12.0, -24.0),
                                        galley.size() + Vec2::new(14.0, 8.0),
                                    );
                                    tip_painter.rect_filled(tip_rect, CornerRadius::same(4), BG_DARKEST);
                                    tip_painter.rect_stroke(
                                        tip_rect,
                                        CornerRadius::same(4),
                                        Stroke::new(1.0_f32, ACCENT_PURPLE_LIGHT),
                                        egui::StrokeKind::Inside,
                                    );
                                    tip_painter.galley(
                                        tip_rect.min + Vec2::new(7.0, 4.0),
                                        galley,
                                        TEXT_PRIMARY,
                                    );
                                }
                            }
                        }
                        TimelineDrag::AdjustFadeOut {
                            clip_id,
                            start_x,
                            start_fade_us,
                            mut snapshot_pushed,
                        } => {
                            let is_unlocked = app
                                .project
                                .find_clip(clip_id)
                                .is_some_and(|(ti, _)| !app.project.tracks[ti].locked);
                            if is_unlocked {
                                if !snapshot_pushed {
                                    app.push_undo_snapshot();
                                    snapshot_pushed = true;
                                    app.drag = TimelineDrag::AdjustFadeOut {
                                        clip_id,
                                        start_x,
                                        start_fade_us,
                                        snapshot_pushed,
                                    };
                                }
                                if let Some((_, clip)) = app.project.find_clip_mut(clip_id) {
                                    let delta_us = ((start_x - pos.x) / px_per_us).round() as TimeUs;
                                    let raw_us = (start_fade_us + delta_us).max(0);
                                    let snapped_us = if (raw_us as f32 * px_per_us) < 4.0 {
                                        0
                                    } else {
                                        raw_us
                                    };
                                    let max_fo = clip.duration_us.saturating_sub(clip.fade_in_us);
                                    let new_fo = snapped_us.min(max_fo);
                                    clip.fade_out_us = new_fo;

                                    let tip_painter = ctx.layer_painter(egui::LayerId::new(
                                        egui::Order::Tooltip,
                                        egui::Id::new("fade_drag_tooltip"),
                                    ));
                                    let label = format!("Fade-out: -{}", format_fade_duration(new_fo));
                                    let galley = tip_painter.layout_no_wrap(
                                        label,
                                        FontId::proportional(11.5),
                                        TEXT_PRIMARY,
                                    );
                                    let tip_rect = Rect::from_min_size(
                                        pos + Vec2::new(12.0, -24.0),
                                        galley.size() + Vec2::new(14.0, 8.0),
                                    );
                                    tip_painter.rect_filled(tip_rect, CornerRadius::same(4), BG_DARKEST);
                                    tip_painter.rect_stroke(
                                        tip_rect,
                                        CornerRadius::same(4),
                                        Stroke::new(1.0_f32, ACCENT_PURPLE_LIGHT),
                                        egui::StrokeKind::Inside,
                                    );
                                    tip_painter.galley(
                                        tip_rect.min + Vec2::new(7.0, 4.0),
                                        galley,
                                        TEXT_PRIMARY,
                                    );
                                }
                            }
                        }
                        TimelineDrag::MoveKeyframe {
                            clip_id,
                            orig_time_us,
                            mut current_time_us,
                            orig_keyframes,
                            mut snapshot_pushed,
                        } => {
                            let clip_info = app.project.find_clip(clip_id).and_then(|(ti, c)| {
                                (!app.project.tracks[ti].locked)
                                    .then_some((c.timeline_start_us, c.duration_us))
                            });
                            if let Some((clip_start, clip_dur)) = clip_info {
                                let new_local =
                                    (x_to_time(pos.x) - clip_start).clamp(0, clip_dur.max(0));
                                if (new_local - current_time_us).abs() > 0 {
                                    if !snapshot_pushed {
                                        app.push_undo_snapshot();
                                        snapshot_pushed = true;
                                    }
                                    if let Some((_, clip_mut)) = app.project.find_clip_mut(clip_id)
                                    {
                                        clip_mut.keyframes =
                                            yuicut_core::ClipKeyframes::move_keyframes_from_snapshot(
                                                &orig_keyframes,
                                                orig_time_us,
                                                new_local,
                                                clip_dur,
                                                KEYFRAME_TIME_TOL_US,
                                            );
                                    }
                                    current_time_us = new_local;
                                    app.playhead_us = clip_start + new_local;
                                    app.mark_dirty();
                                }
                                app.drag = TimelineDrag::MoveKeyframe {
                                    clip_id,
                                    orig_time_us,
                                    current_time_us,
                                    orig_keyframes,
                                    snapshot_pushed,
                                };
                            }
                        }
                        TimelineDrag::ResizeTrack {
                            track_idx,
                            start_y,
                            start_height,
                        } => {
                            if let Some(track) = app.project.tracks.get_mut(track_idx) {
                                let min_h = min_track_height(track.kind);
                                let new_h =
                                    (start_height + (pos.y - start_y)).clamp(min_h, MAX_TRACK_HEIGHT);
                                if new_h <= min_h + 1.0 {
                                    track.collapsed = true;
                                } else {
                                    track.collapsed = false;
                                    track.custom_height = Some(new_h);
                                }
                            }
                        }
                        TimelineDrag::ReorderTrack {
                            track_idx,
                            press_y,
                            mut started,
                            ..
                        } => {
                            if !started && (pos.y - press_y).abs() >= 5.0 {
                                started = true;
                            }
                            let insert_slot =
                                track_insert_slot_at_y(&app.project.tracks, pos.y, base_y);
                            app.drag = TimelineDrag::ReorderTrack {
                                track_idx,
                                press_y,
                                started,
                                insert_slot,
                            };
                        }
                        TimelineDrag::MarqueeSelect {
                            anchor,
                            current: _,
                            additive,
                            initial_selection,
                            was_playing,
                            mut dragged,
                        } => {
                            let current = pos;
                            if !dragged && (current - anchor).length() > 4.0 {
                                dragged = true;
                            }
                            if dragged {
                                let marquee_rect =
                                    Rect::from_two_pos(anchor, current).intersect(tracks_rect);
                                let mut next_sel = if additive {
                                    initial_selection.clone()
                                } else {
                                    Vec::new()
                                };
                                let mut y_cursor = base_y;
                                for track in &app.project.tracks {
                                    let h = track_height(track);
                                    let y0 = y_cursor;
                                    let y1 = y_cursor + h;
                                    y_cursor = y1;
                                    if track.hidden
                                        || y1 < tracks_rect.top()
                                        || y0 > tracks_rect.bottom()
                                    {
                                        continue;
                                    }
                                    for clip in &track.clips {
                                        let cx0 = time_to_x(clip.timeline_start_us);
                                        let cx1 = time_to_x(clip.timeline_end_us()).max(cx0 + 6.0);
                                        let clip_rect = Rect::from_min_max(
                                            Pos2::new(cx0, y0 + 3.0),
                                            Pos2::new(cx1, y1 - 3.0),
                                        );
                                        if clip_rect.intersects(marquee_rect)
                                            && !next_sel.contains(&clip.id)
                                        {
                                            next_sel.push(clip.id);
                                        }
                                    }
                                }
                                app.selected_clip_ids = next_sel;
                                app.selected_clip_id = app.selected_clip_ids.last().copied();
                                app.selected_media_ids.clear();
                            }
                            app.drag = TimelineDrag::MarqueeSelect {
                                anchor,
                                current,
                                additive,
                                initial_selection,
                                was_playing,
                                dragged,
                            };
                        }
                        TimelineDrag::None => {}
                    }
                }
            } else if !primary_down && !matches!(app.drag, TimelineDrag::None) {
                let reorder_commit = match &app.drag {
                    TimelineDrag::ReorderTrack {
                        track_idx,
                        started: true,
                        insert_slot,
                        ..
                    } => insert_slot_to_target_idx(*track_idx, *insert_slot)
                        .map(|to_idx| (*track_idx, to_idx)),
                    _ => None,
                };
                let marquee_click_seek: Option<(Pos2, bool, bool)> = match &app.drag {
                    TimelineDrag::MarqueeSelect {
                        anchor,
                        additive,
                        was_playing,
                        dragged: false,
                        ..
                    } => Some((*anchor, *additive, *was_playing)),
                    _ => None,
                };
                let split_on_release = matches!(
                    app.drag,
                    TimelineDrag::ScrubbingFromSplitPill { dragged: false, .. }
                );
                let resume_playback = matches!(
                    app.drag,
                    TimelineDrag::ScrubbingPlayhead { was_playing: true }
                        | TimelineDrag::ScrubbingFromSplitPill {
                            scrubbed_x: true,
                            was_playing: true,
                            ..
                        }
                );
                let trimmed_clip_track = match &app.drag {
                    TimelineDrag::TrimLeft { clip_id, .. }
                    | TimelineDrag::TrimRight { clip_id, .. } => {
                        app.project.find_clip(*clip_id).map(|(ti, _)| ti)
                    }
                    _ => None,
                };
                let clicked_without_drag_clip = match &app.drag {
                    TimelineDrag::MoveClip {
                        clip_id,
                        started: false,
                        ..
                    } => Some(*clip_id),
                    _ => None,
                };
                let modified_timeline = matches!(
                    app.drag,
                    TimelineDrag::MoveClip { started: true, .. }
                        | TimelineDrag::TrimLeft { .. }
                        | TimelineDrag::TrimRight { .. }
                        | TimelineDrag::AdjustVolume { started: true, .. }
                        | TimelineDrag::AdjustFadeIn { .. }
                        | TimelineDrag::AdjustFadeOut { .. }
                        | TimelineDrag::MoveKeyframe {
                            snapshot_pushed: true,
                            ..
                        }
                );
                app.drag = TimelineDrag::None;
                app.snap_guide_us = None;
                if let Some(cid) = clicked_without_drag_clip {
                    if app.selected_clip_ids.len() > 1 {
                        app.select_single_clip(cid);
                    }
                }
                if let Some((from_idx, to_idx)) = reorder_commit {
                    app.move_track(from_idx, to_idx);
                } else if let Some((anchor, additive, was_playing)) = marquee_click_seek {
                    if !additive {
                        app.clear_clip_selection();
                    }
                    let _ = was_playing;
                    app.stop_playback();
                    let raw = x_to_time(anchor.x);
                    let playhead_snap_threshold_us = (10.0 / px_per_us).round() as TimeUs;
                    let (snapped, _guide) = if app.snap_enabled {
                        snap_playhead_time(&app.project, raw, playhead_snap_threshold_us)
                    } else {
                        (raw, None)
                    };
                    app.playhead_us = snapped;
                } else if split_on_release {
                    app.split_at_playhead();
                } else if resume_playback {
                    app.start_playback();
                } else if modified_timeline {
                    if let Some(ti) = trimmed_clip_track {
                        app.close_gaps_and_focus_playhead(ti);
                    }
                    if app.is_playing {
                        app.stop_all_video_streams();
                    }
                    app.restart_audio_from_playhead();
                }
            }

            // 4. Right-click Clip Context Menu ("Separar audio y video", "Unir audio y video", Cortar, Inspector, Eliminar)
            if response.secondary_clicked() {
                if let Some(pos) = response.interact_pointer_pos().or(latest_pos) {
                    if let Some(marker_id) =
                        hit_test_marker(&app.project.markers, pos, ruler_rect, time_to_x)
                    {
                        app.context_marker_id = Some(marker_id);
                        app.context_clip_id = None;
                        app.context_empty_gap = None;
                        app.context_keyframe = None;
                    } else if let Some((clip_id, kf_time_us)) =
                        hit_test_keyframe(app, pos, tracks_rect, base_y, time_to_x)
                    {
                        app.context_keyframe = Some((clip_id, kf_time_us));
                        app.context_clip_id = None;
                        app.context_marker_id = None;
                        app.context_empty_gap = None;
                        app.selected_media_ids.clear();
                        app.select_single_clip(clip_id);
                    } else if let Some((clip_id, _)) =
                        hit_test_clip(app, pos, tracks_rect, base_y, time_to_x, px_per_us)
                    {
                        app.context_marker_id = None;
                        app.context_empty_gap = None;
                        app.context_keyframe = None;
                        app.context_clip_id = Some(clip_id);
                        app.selected_media_ids.clear();
                        if app.is_clip_selected(clip_id) {
                            app.selected_clip_id = Some(clip_id);
                        } else {
                            app.select_single_clip(clip_id);
                        }
                    } else {
                        app.context_marker_id = None;
                        app.context_clip_id = None;
                        app.context_keyframe = None;
                        if tracks_rect.contains(pos) {
                            if let Some(ti) =
                                y_to_track_index(&app.project.tracks, pos.y, base_y)
                            {
                                let time_us = x_to_time(pos.x);
                                if yuicut_core::ops::gap_at(&app.project, ti, time_us).is_some() {
                                    app.context_empty_gap = Some((ti, time_us));
                                } else {
                                    app.context_empty_gap = None;
                                }
                            } else {
                                app.context_empty_gap = None;
                            }
                        } else {
                            app.context_empty_gap = None;
                        }
                    }
                } else {
                    app.context_marker_id = None;
                    app.context_clip_id = None;
                    app.context_empty_gap = None;
                    app.context_keyframe = None;
                }
            }

            let mut pending_kf_easing: Option<(uuid::Uuid, TimeUs, Easing)> = None;
            let mut pending_kf_delete: Option<(uuid::Uuid, TimeUs)> = None;
            if let Some((kf_clip_id, kf_time_us)) = app.context_keyframe {
                if let Some((kf_ti, kf_clip)) = app
                    .project
                    .find_clip(kf_clip_id)
                    .map(|(ti, c)| (ti, c.clone()))
                {
                    let kf_locked = app.project.tracks[kf_ti].locked;
                    let cur_easing = kf_clip
                        .keyframes
                        .easing_any_near(kf_time_us, KEYFRAME_TIME_TOL_US)
                        .unwrap_or(Easing::Linear);
                    let kf_tc =
                        format_timecode(kf_clip.timeline_start_us + kf_time_us, app.project.fps);
                    response.context_menu(|ui| {
                        ui.label(
                            RichText::new(format!("◆ {} · {}", t.insp_keyframes, kf_tc))
                                .strong()
                                .size(12.0)
                                .color(ACCENT_PURPLE_LIGHT),
                        );
                        ui.separator();
                        ui.add_enabled_ui(!kf_locked, |ui| {
                            ui.menu_button(t.insp_kf_easing, |ui| {
                                for (lbl, ease) in [
                                    (t.insp_kf_easing_linear, Easing::Linear),
                                    (t.insp_kf_easing_ease_in, Easing::EaseIn),
                                    (t.insp_kf_easing_ease_out, Easing::EaseOut),
                                    (t.insp_kf_easing_ease_in_out, Easing::EaseInOut),
                                ] {
                                    if ui.selectable_label(cur_easing == ease, lbl).clicked() {
                                        pending_kf_easing = Some((kf_clip_id, kf_time_us, ease));
                                        ui.close_menu();
                                    }
                                }
                            });
                            if ui.button(t.tl_ctx_delete_keyframe).clicked() {
                                pending_kf_delete = Some((kf_clip_id, kf_time_us));
                                ui.close_menu();
                            }
                        });
                    });
                } else {
                    app.context_keyframe = None;
                }
            }
            if let Some((cid, kf_t, ease)) = pending_kf_easing {
                app.push_undo_snapshot();
                if let Some((_, clip_mut)) = app.project.find_clip_mut(cid) {
                    clip_mut
                        .keyframes
                        .set_easing_all_near(kf_t, KEYFRAME_TIME_TOL_US, ease);
                }
                app.mark_dirty();
                app.restart_audio_from_playhead();
            } else if let Some((cid, kf_t)) = pending_kf_delete {
                app.push_undo_snapshot();
                if let Some((_, clip_mut)) = app.project.find_clip_mut(cid) {
                    clip_mut
                        .keyframes
                        .remove_all_keyframes_near(kf_t, KEYFRAME_TIME_TOL_US);
                }
                app.context_keyframe = None;
                app.mark_dirty();
                app.restart_audio_from_playhead();
            }

            let mut pending_jump_marker: Option<TimeUs> = None;
            let mut pending_delete_marker: Option<uuid::Uuid> = None;
            if app.context_keyframe.is_none() && app.context_clip_id.is_none() {
                if let Some(ctx_marker_id) = app.context_marker_id {
                    if let Some(marker) = app
                        .project
                        .markers
                        .iter()
                        .find(|m| m.id == ctx_marker_id)
                        .cloned()
                    {
                        response.context_menu(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    marker.label,
                                    format_timecode(marker.time_us, app.project.fps)
                                ))
                                .strong()
                                .size(12.0)
                                .color(Color32::from_rgba_unmultiplied(
                                    marker.color[0],
                                    marker.color[1],
                                    marker.color[2],
                                    marker.color[3],
                                )),
                            );
                            ui.separator();
                            if ui.button(t.tl_marker_jump).clicked() {
                                pending_jump_marker = Some(marker.time_us);
                                ui.close_menu();
                            }
                            if ui.button(t.tl_marker_delete).clicked() {
                                pending_delete_marker = Some(marker.id);
                                ui.close_menu();
                            }
                        });
                    } else {
                        app.context_marker_id = None;
                    }
                }
            }
            if let Some(time_us) = pending_jump_marker {
                app.jump_to_time(time_us);
            } else if let Some(marker_id) = pending_delete_marker {
                app.delete_marker(marker_id);
            }

            let mut pending_detach_clip: Option<uuid::Uuid> = None;
            let mut pending_freeze_clip: Option<uuid::Uuid> = None;
            let mut pending_whisper_clip: Option<uuid::Uuid> = None;
            let mut pending_reattach_pair: Option<(uuid::Uuid, uuid::Uuid)> = None;
            let mut pending_relink_asset: Option<uuid::Uuid> = None;
            let mut pending_copy = false;
            let mut pending_paste = false;
            let mut pending_copy_attrs = false;
            let mut pending_paste_attrs = false;
            let mut pending_duplicate = false;
            let mut pending_split_clip = false;
            let mut pending_delete_clip = false;
            let mut pending_ripple_delete_clip = false;
            let mut pending_close_gap: Option<(usize, TimeUs)> = None;
            let mut pending_export_clip: Option<uuid::Uuid> = None;
            let mut pending_transition: Option<(uuid::Uuid, Option<yuicut_core::ClipTransition>)> =
                None;
            if let Some(ctx_clip_id) = app.context_clip_id {
                if let Some((ctx_ti, ctx_clip)) = app.project.find_clip(ctx_clip_id).map(|(ti, c)| (ti, c.clone())) {
                    let ctx_track_kind = app.project.tracks[ctx_ti].kind;
                    let ctx_track_locked = app.project.tracks[ctx_ti].locked;
                    let has_predecessor = yuicut_core::find_previous_adjacent_or_overlapping_clip(
                        &app.project.tracks[ctx_ti],
                        ctx_clip_id,
                    )
                    .is_some();
                    let has_transition = ctx_clip.transition_in.is_some();
                    let ctx_asset_id = ctx_clip.asset_id();
                    let ctx_asset_missing = ctx_asset_id.is_some_and(|id| app.is_asset_missing(id));
                    let is_video_asset = ctx_clip
                        .asset_id()
                        .and_then(|id| app.project.find_asset(id))
                        .is_some_and(|a| a.kind == yuicut_core::MediaKind::Video);
                    let clip_has_asset_audio = ctx_clip
                        .asset_id()
                        .and_then(|id| app.project.find_asset(id))
                        .is_some_and(|a| a.has_audio);
                    let can_detach = ctx_track_kind == TrackKind::Video
                        && !ctx_track_locked
                        && !ctx_clip.audio_detached
                        && clip_has_asset_audio;
                    let can_whisper_audio = !ctx_asset_missing
                        && clip_has_asset_audio
                        && !(ctx_track_kind == TrackKind::Video && ctx_clip.audio_detached);
                    let reattach_pair = find_reattachable_pair(&app.project, &app.selected_clip_ids);
                    let has_reattach_candidate = !ctx_track_locked
                        && ((ctx_track_kind == TrackKind::Video && ctx_clip.audio_detached)
                            || (ctx_track_kind == TrackKind::Audio
                                && ctx_clip.asset_id().is_some_and(|aid| {
                                    app.project.tracks.iter().any(|t| {
                                        t.kind == TrackKind::Video
                                            && !t.locked
                                            && t.clips.iter().any(|c| {
                                                c.audio_detached && c.asset_id() == Some(aid)
                                            })
                                    })
                                })));
                    let can_split = !ctx_track_locked && ctx_clip.contains_time(app.playhead_us);
                    let clip_label = ctx_clip.label.clone();

                    response.context_menu(|ui| {
                        ui.label(
                            RichText::new(&clip_label)
                                .strong()
                                .size(12.0)
                                .color(ACCENT_PURPLE_LIGHT),
                        );
                        ui.separator();
                        if ctx_asset_missing {
                            if let Some(aid) = ctx_asset_id {
                                if ui.button(t.tl_ctx_relocate).clicked() {
                                    pending_relink_asset = Some(aid);
                                    ui.close_menu();
                                }
                            }
                        }
                        if let Some((vid, aid)) = reattach_pair {
                            if ui.button(t.tl_ctx_reattach).clicked() {
                                pending_reattach_pair = Some((vid, aid));
                                ui.close_menu();
                            }
                        } else if has_reattach_candidate {
                            ui.add_enabled(
                                false,
                                Button::new(t.tl_ctx_reattach_disabled),
                            )
                            .on_disabled_hover_text(t.tl_ctx_reattach_tip);
                        }
                        if ctx_track_kind == TrackKind::Video {
                            let detach_label = if ctx_clip.audio_detached {
                                t.tl_ctx_already_detached
                            } else {
                                t.tl_ctx_detach
                            };
                            if ui
                                .add_enabled(can_detach, Button::new(detach_label))
                                .clicked()
                            {
                                pending_detach_clip = Some(ctx_clip_id);
                                ui.close_menu();
                            }
                        }
                        if ctx_track_kind == TrackKind::Video
                            && !ctx_track_locked
                            && !ctx_asset_missing
                            && is_video_asset
                            && ui
                                .add_enabled(
                                    ctx_clip.contains_time(app.playhead_us),
                                    Button::new(t.tl_ctx_freeze_frame),
                                )
                                .clicked()
                        {
                            pending_freeze_clip = Some(ctx_clip_id);
                            ui.close_menu();
                        }
                        if can_whisper_audio
                            && ui
                                .add_enabled(
                                    !app.is_whisper_running(),
                                    Button::new(t.tl_ctx_generate_subtitles),
                                )
                                .clicked()
                        {
                            pending_whisper_clip = Some(ctx_clip_id);
                            ui.close_menu();
                        }
                        if (has_predecessor || has_transition) && !ctx_track_locked {
                            if has_transition {
                                if ui.button(t.tl_ctx_remove_transition).clicked() {
                                    pending_transition = Some((ctx_clip_id, None));
                                    ui.close_menu();
                                }
                            } else if has_predecessor
                                && ui.button(t.tl_ctx_add_crossfade).clicked()
                            {
                                pending_transition = Some((
                                    ctx_clip_id,
                                    Some(yuicut_core::ClipTransition {
                                        kind: yuicut_core::TransitionKind::Crossfade,
                                        duration_us: yuicut_core::DEFAULT_TRANSITION_DURATION_US,
                                    }),
                                ));
                                ui.close_menu();
                            }
                        }
                        if ui
                            .add_enabled(can_split, Button::new(t.tl_ctx_split))
                            .clicked()
                        {
                            pending_split_clip = true;
                            ui.close_menu();
                        }
                        if ui.button(t.tl_ctx_copy).clicked() {
                            pending_copy = true;
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(
                                !app.clipboard_clips.is_empty(),
                                Button::new(t.tl_ctx_paste),
                            )
                            .clicked()
                        {
                            pending_paste = true;
                            ui.close_menu();
                        }
                        if ui.button(t.tl_ctx_copy_attrs).clicked() {
                            pending_copy_attrs = true;
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(
                                !ctx_track_locked && app.clipboard_attributes.is_some(),
                                Button::new(t.tl_ctx_paste_attrs),
                            )
                            .clicked()
                        {
                            pending_paste_attrs = true;
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(!ctx_track_locked, Button::new(t.tl_ctx_duplicate))
                            .clicked()
                        {
                            pending_duplicate = true;
                            ui.close_menu();
                        }
                        if ui.button(t.tl_ctx_open_inspector).clicked() {
                            app.select_single_clip(ctx_clip_id);
                            app.left_tab = LeftTab::Inspector;
                            ui.close_menu();
                        }
                        if ui.button(t.tl_ctx_export_clip).clicked() {
                            pending_export_clip = Some(ctx_clip_id);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(!ctx_track_locked, Button::new(t.tl_ctx_delete))
                            .clicked()
                        {
                            pending_delete_clip = true;
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(!ctx_track_locked, Button::new(t.tl_ctx_ripple_delete))
                            .clicked()
                        {
                            pending_ripple_delete_clip = true;
                            ui.close_menu();
                        }
                    });
                }
            } else if app.context_keyframe.is_none() && app.context_marker_id.is_none() {
                if let Some((gap_ti, gap_time_us)) = app.context_empty_gap {
                    response.context_menu(|ui| {
                        if ui.button(t.tl_ctx_close_gap).clicked() {
                            pending_close_gap = Some((gap_ti, gap_time_us));
                            ui.close_menu();
                        }
                    });
                }
            }
            if let Some(asset_id) = pending_relink_asset {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        t.filter_multimedia,
                        &[
                            "mp4", "mkv", "mov", "avi", "webm", "mp3", "wav", "flac", "ogg",
                            "png", "jpg", "jpeg",
                        ],
                    )
                    .pick_file()
                {
                    app.relink_missing_asset(asset_id, path);
                }
            } else if let Some((vid, aid)) = pending_reattach_pair {
                app.reattach_audio_to_video(vid, aid);
            } else if let Some(clip_id) = pending_detach_clip {
                app.detach_audio_from_clip(clip_id);
            } else if let Some(cid) = pending_freeze_clip {
                if let Err(e) = app.insert_freeze_frame(cid) {
                    tracing::warn!("freeze frame failed: {}", e);
                }
            } else if let Some(cid) = pending_whisper_clip {
                app.generate_subtitles_for_clip(cid);
            } else if pending_split_clip {
                app.split_at_playhead();
            } else if pending_copy {
                app.copy_selected_clips();
            } else if pending_paste {
                app.paste_clipboard_clips();
            } else if pending_copy_attrs {
                app.copy_clip_attributes();
            } else if pending_paste_attrs {
                app.paste_clip_attributes();
            } else if pending_duplicate {
                app.duplicate_selected_clips();
            } else if let Some(cid) = pending_export_clip {
                app.open_export_modal_for_clip(cid);
            } else if pending_ripple_delete_clip {
                app.ripple_delete_selected_clips();
            } else if pending_delete_clip {
                app.delete_selected_clip();
            } else if let Some((ti, time_us)) = pending_close_gap {
                app.close_gap_at(ti, time_us);
                app.context_empty_gap = None;
            }
            if let Some((cid, tr)) = pending_transition {
                app.set_clip_transition(cid, tr);
            }

            // 5a. Draw Export Range [In..Out] highlight on ruler and subtle boundary lines
            if let Some((rin, rout)) = app.project.resolved_export_range() {
                let x_in = time_to_x(rin);
                let x_out = time_to_x(rout);
                let clamped_l = x_in.max(ruler_rect.left());
                let clamped_r = x_out.min(ruler_rect.right());
                if clamped_r > clamped_l {
                    let hi_rect = Rect::from_min_max(
                        Pos2::new(clamped_l, ruler_rect.top()),
                        Pos2::new(clamped_r, ruler_rect.bottom()),
                    );
                    painter.rect_filled(
                        hi_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(142, 68, 236, 72),
                    );
                }
                let marker_col = ACCENT_PURPLE_LIGHT;
                if x_in >= ruler_rect.left() && x_in <= ruler_rect.right() {
                    painter.line_segment(
                        [Pos2::new(x_in, ruler_rect.top()), Pos2::new(x_in, tracks_rect.bottom())],
                        Stroke::new(1.5_f32, marker_col),
                    );
                    painter.text(
                        Pos2::new(x_in + 3.0, ruler_rect.top() + 7.0),
                        Align2::LEFT_CENTER,
                        "I",
                        FontId::monospace(9.5),
                        Color32::WHITE,
                    );
                }
                if x_out >= ruler_rect.left() && x_out <= ruler_rect.right() {
                    painter.line_segment(
                        [Pos2::new(x_out, ruler_rect.top()), Pos2::new(x_out, tracks_rect.bottom())],
                        Stroke::new(1.5_f32, marker_col),
                    );
                    painter.text(
                        Pos2::new(x_out - 3.0, ruler_rect.top() + 7.0),
                        Align2::RIGHT_CENTER,
                        "O",
                        FontId::monospace(9.5),
                        Color32::WHITE,
                    );
                }
            } else {
                if let Some(rin) = app.project.range_in_us {
                    let x_in = time_to_x(rin);
                    if x_in >= ruler_rect.left() && x_in <= ruler_rect.right() {
                        painter.line_segment(
                            [Pos2::new(x_in, ruler_rect.top()), Pos2::new(x_in, tracks_rect.bottom())],
                            Stroke::new(1.5_f32, ACCENT_PURPLE_LIGHT),
                        );
                    }
                }
                if let Some(rout) = app.project.range_out_us {
                    let x_out = time_to_x(rout);
                    if x_out >= ruler_rect.left() && x_out <= ruler_rect.right() {
                        painter.line_segment(
                            [Pos2::new(x_out, ruler_rect.top()), Pos2::new(x_out, tracks_rect.bottom())],
                            Stroke::new(1.5_f32, ACCENT_PURPLE_LIGHT),
                        );
                    }
                }
            }

            // 5. Draw Magnetic Snap Guide Line
            if let Some(guide_us) = app.snap_guide_us {
                let gx = time_to_x(guide_us);
                if gx >= tracks_rect.left() && gx <= tracks_rect.right() {
                    painter.line_segment(
                        [Pos2::new(gx, ruler_rect.top()), Pos2::new(gx, tracks_rect.bottom())],
                        Stroke::new(1.5_f32, ACCENT_PURPLE_LIGHT),
                    );
                }
            }

            // 5b. Draw Timeline Marker Pins & Hover Tooltip
            let hovered_marker_id = if matches!(app.drag, TimelineDrag::None) {
                hover_pos
                    .and_then(|hp| hit_test_marker(&app.project.markers, hp, ruler_rect, time_to_x))
            } else {
                None
            };
            for marker in &app.project.markers {
                let mx = time_to_x(marker.time_us);
                if mx < ruler_rect.left() || mx > ruler_rect.right() {
                    continue;
                }
                let mcol = Color32::from_rgba_unmultiplied(
                    marker.color[0],
                    marker.color[1],
                    marker.color[2],
                    marker.color[3],
                );
                let line_col = Color32::from_rgba_unmultiplied(
                    marker.color[0],
                    marker.color[1],
                    marker.color[2],
                    70,
                );
                painter.line_segment(
                    [
                        Pos2::new(mx, ruler_rect.bottom()),
                        Pos2::new(mx, tracks_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, line_col),
                );
                let pin = vec![
                    Pos2::new(mx - 5.0, ruler_rect.top() + 2.0),
                    Pos2::new(mx + 5.0, ruler_rect.top() + 2.0),
                    Pos2::new(mx + 5.0, ruler_rect.top() + 12.0),
                    Pos2::new(mx, ruler_rect.top() + 18.0),
                    Pos2::new(mx - 5.0, ruler_rect.top() + 12.0),
                ];
                painter.add(Shape::convex_polygon(
                    pin,
                    mcol,
                    Stroke::new(1.0_f32, BG_DARKEST),
                ));
            }
            if let (Some(mid), Some(hp)) = (hovered_marker_id, hover_pos) {
                if let Some(marker) = app.project.markers.iter().find(|m| m.id == mid) {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    let tip_painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("timeline_marker_tooltip"),
                    ));
                    let label = format!(
                        "{} · {}\n{}",
                        marker.label,
                        format_timecode(marker.time_us, app.project.fps),
                        t.tl_marker_tip
                    );
                    let galley = tip_painter.layout_no_wrap(
                        label,
                        FontId::proportional(11.0),
                        TEXT_PRIMARY,
                    );
                    let tip_rect = Rect::from_min_size(
                        hp + Vec2::new(10.0, -40.0),
                        galley.size() + Vec2::new(12.0, 8.0),
                    );
                    tip_painter.rect_filled(tip_rect, CornerRadius::same(4), BG_DARKEST);
                    tip_painter.rect_stroke(
                        tip_rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0_f32, BORDER_SUBTLE),
                        egui::StrokeKind::Inside,
                    );
                    tip_painter.galley(
                        tip_rect.min + Vec2::new(6.0, 4.0),
                        galley,
                        TEXT_PRIMARY,
                    );
                }
            }

            // 5c. Draw Marquee Selection Box
            if let TimelineDrag::MarqueeSelect {
                anchor,
                current,
                dragged: true,
                ..
            } = app.drag
            {
                let mrect = Rect::from_two_pos(anchor, current).intersect(tracks_rect);
                let marquee_painter = painter.with_clip_rect(tracks_rect);
                marquee_painter.rect_filled(
                    mrect,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(139, 92, 246, 48),
                );
                marquee_painter.rect_stroke(
                    mrect,
                    CornerRadius::same(2),
                    Stroke::new(1.2_f32, ACCENT_PURPLE_LIGHT),
                    egui::StrokeKind::Inside,
                );
            }

            // 6. Draw Playhead Line, Top Cap & Filmora-style Split Pill Button
            let px = time_to_x(app.playhead_us);
            if px >= tracks_rect.left() && px <= tracks_rect.right() {
                let cap = vec![
                    Pos2::new(px - 6.0, ruler_rect.top()),
                    Pos2::new(px + 6.0, ruler_rect.top()),
                    Pos2::new(px + 6.0, ruler_rect.top() + 10.0),
                    Pos2::new(px, ruler_rect.top() + 16.0),
                    Pos2::new(px - 6.0, ruler_rect.top() + 10.0),
                ];
                painter.add(Shape::convex_polygon(cap, PLAYHEAD_RED, Stroke::NONE));
                painter.line_segment(
                    [
                        Pos2::new(px, ruler_rect.top() + 14.0),
                        Pos2::new(px, tracks_rect.bottom()),
                    ],
                    Stroke::new(1.8_f32, PLAYHEAD_RED),
                );

                if tracks_rect.height() >= 40.0 {
                    let cy = (tracks_rect.top() + app.split_pill_y_offset)
                        .clamp(min_pill_cy, max_pill_cy);
                    let pill = Rect::from_center_size(Pos2::new(px, cy), Vec2::new(26.0, 36.0));
                    let pill_active = hovering_split_pill
                        || matches!(app.drag, TimelineDrag::ScrubbingFromSplitPill { .. });
                    let pill_fill = if pill_active {
                        Color32::from_rgb(255, 105, 108)
                    } else {
                        PLAYHEAD_RED
                    };
                    painter.rect_filled(pill, CornerRadius::same(13), pill_fill);
                    if pill_active {
                        painter.rect_stroke(
                            pill,
                            CornerRadius::same(13),
                            Stroke::new(1.2_f32, Color32::WHITE),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let icon_rect = Rect::from_center_size(pill.center(), Vec2::splat(17.0));
                    paint_icon(painter, icon_rect, Icon::ScissorsVertical, Color32::WHITE);
                }
            }
}
