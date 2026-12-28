use super::clips::draw_track_clips;
use super::geometry::*;
use crate::state::{TimelineDrag, YuiCutApp};
use crate::theme::*;
use crate::ui::icons::{icon_button, Icon};
use egui::{Button, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use yuicut_core::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tracks_and_clips(
    app: &mut YuiCutApp,
    ui: &mut egui::Ui,
    _ctx: &egui::Context,
    painter: &egui::Painter,
    full_rect: Rect,
    tracks_rect: Rect,
    base_y: f32,
    px_per_us: f32,
    _scroll_x: f32,
    hover_pos: Option<Pos2>,
    time_to_x: &dyn Fn(TimeUs) -> f32,
    x_to_time: &dyn Fn(f32) -> TimeUs,
) -> bool {
    let t = app.t();
    let body_clip_rect = Rect::from_min_max(
        Pos2::new(full_rect.left(), tracks_rect.top()),
        full_rect.max,
    );
    let body_painter = painter.with_clip_rect(body_clip_rect);
    let mut any_header_btn_hovered = false;
    let mut toggle_hide: Option<usize> = None;
    let mut toggle_mute: Option<usize> = None;
    let mut toggle_solo: Option<usize> = None;
    let mut toggle_lock: Option<usize> = None;
    let mut toggle_collapse: Option<usize> = None;
    let mut add_text_on_track: Option<usize> = None;
    #[derive(Clone, Copy)]
    enum TrackHeaderAction {
        InsertAt(usize, TrackKind),
        Delete(usize),
        ToggleCollapse(usize),
    }
    let pending_track_action: std::cell::Cell<Option<TrackHeaderAction>> =
        std::cell::Cell::new(None);
            for (ti, track) in app.project.tracks.iter().enumerate() {
                let (y0, y1) = track_y_range(&app.project.tracks, ti, base_y);
                if y1 < tracks_rect.top() || y0 > tracks_rect.bottom() {
                    continue;
                }

                let header_rect = Rect::from_min_max(
                    Pos2::new(full_rect.left(), y0),
                    Pos2::new(full_rect.left() + HEADER_WIDTH, y1),
                );
                let lane_rect = Rect::from_min_max(
                    Pos2::new(tracks_rect.left(), y0),
                    Pos2::new(tracks_rect.right(), y1),
                );

                let lane_bg = if ti % 2 == 0 {
                    Color32::from_rgb(19, 22, 28)
                } else {
                    Color32::from_rgb(23, 27, 35)
                };
                body_painter.rect_filled(lane_rect, CornerRadius::ZERO, lane_bg);
                body_painter.rect_filled(header_rect, CornerRadius::ZERO, BG_CARD);
                if matches!(
                    app.drag,
                    TimelineDrag::ReorderTrack {
                        track_idx,
                        started: true,
                        ..
                    } if track_idx == ti
                ) {
                    let drag_tint = Color32::from_rgba_unmultiplied(157, 78, 221, 34);
                    body_painter.rect_filled(header_rect, CornerRadius::ZERO, drag_tint);
                    body_painter.rect_filled(lane_rect, CornerRadius::ZERO, drag_tint);
                }
                // Distinct left header border + subtle lane border
                body_painter.line_segment(
                    [
                        Pos2::new(tracks_rect.left(), y1),
                        Pos2::new(full_rect.right(), y1),
                    ],
                    Stroke::new(1.0_f32, Color32::from_rgb(58, 66, 84)),
                );
                body_painter.line_segment(
                    [
                        Pos2::new(full_rect.left(), y1),
                        Pos2::new(full_rect.left() + HEADER_WIDTH, y1),
                    ],
                    Stroke::new(1.5_f32, Color32::from_rgb(86, 98, 122)),
                );
                body_painter.line_segment(
                    [
                        Pos2::new(header_rect.center().x - 14.0, y1 - 2.0),
                        Pos2::new(header_rect.center().x + 14.0, y1 - 2.0),
                    ],
                    Stroke::new(1.5_f32, Color32::from_rgb(132, 144, 170)),
                );
                if ti == 0 {
                    body_painter.line_segment(
                        [
                            Pos2::new(full_rect.left(), y0),
                            Pos2::new(full_rect.left() + HEADER_WIDTH, y0),
                        ],
                        Stroke::new(1.0_f32, Color32::from_rgb(86, 98, 122)),
                    );
                }

                let badge_col = match track.kind {
                    TrackKind::Text => CLIP_TEXT_SEL,
                    TrackKind::Video => CLIP_VIDEO_SEL,
                    TrackKind::Audio => CLIP_AUDIO_SEL,
                };
                body_painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(header_rect.left(), y0 + 2.0),
                        Pos2::new(header_rect.left() + 4.0, y1 - 2.0),
                    ),
                    CornerRadius::ZERO,
                    badge_col,
                );

                // Subtle 6-dot drag grip indicating tracks can be reordered vertically
                if app.project.tracks.len() > 1 && (y1 - y0) >= 22.0 {
                    let grip_cy = (y0 + y1) * 0.5;
                    let is_holding_this = matches!(
                        app.drag,
                        TimelineDrag::ReorderTrack { track_idx, .. } if track_idx == ti
                    );
                    let grip_col = if is_holding_this {
                        ACCENT_PURPLE_LIGHT
                    } else {
                        Color32::from_rgb(108, 118, 140)
                    };
                    for gx in [header_rect.left() + 8.0, header_rect.left() + 11.2] {
                        for dy in [-4.5_f32, 0.0, 4.5] {
                            body_painter.circle_filled(Pos2::new(gx, grip_cy + dy), 1.05, grip_col);
                        }
                    }
                }

                let header_vis_rect = Rect::from_min_max(
                    header_rect.min,
                    Pos2::new(
                        header_rect.right(),
                        (header_rect.bottom() - 4.0).max(header_rect.top()),
                    ),
                )
                .intersect(body_clip_rect);
                let header_bg_resp = ui.interact(
                    header_vis_rect,
                    ui.make_persistent_id(("track_hdr_ctx", track.id)),
                    Sense::click(),
                );
                let same_kind_count = app
                    .project
                    .tracks
                    .iter()
                    .filter(|t| t.kind == track.kind)
                    .count();
                let track_name_str = track.name.clone();
                let track_locked = track.locked;
                let track_collapsed = track.collapsed;
                let build_track_menu = |ui: &mut egui::Ui| {
                    ui.label(
                        RichText::new(&track_name_str)
                            .strong()
                            .size(12.0)
                            .color(ACCENT_PURPLE_LIGHT),
                    );
                    ui.separator();
                    let collapse_txt = if track_collapsed {
                        t.tl_expand_tip
                    } else {
                        t.tl_collapse_tip
                    };
                    if ui.button(collapse_txt).clicked() {
                        pending_track_action.set(Some(TrackHeaderAction::ToggleCollapse(ti)));
                        ui.close_menu();
                    }
                    if ui.button(t.tl_add_video_above).clicked() {
                        pending_track_action
                            .set(Some(TrackHeaderAction::InsertAt(ti, TrackKind::Video)));
                        ui.close_menu();
                    }
                    if ui.button(t.tl_add_text_above).clicked() {
                        pending_track_action
                            .set(Some(TrackHeaderAction::InsertAt(ti, TrackKind::Text)));
                        ui.close_menu();
                    }
                    if ui.button(t.tl_add_audio_above).clicked() {
                        pending_track_action
                            .set(Some(TrackHeaderAction::InsertAt(ti, TrackKind::Audio)));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(t.tl_add_video_below).clicked() {
                        pending_track_action
                            .set(Some(TrackHeaderAction::InsertAt(ti + 1, TrackKind::Video)));
                        ui.close_menu();
                    }
                    if ui.button(t.tl_add_text_below).clicked() {
                        pending_track_action
                            .set(Some(TrackHeaderAction::InsertAt(ti + 1, TrackKind::Text)));
                        ui.close_menu();
                    }
                    if ui.button(t.tl_add_audio_below).clicked() {
                        pending_track_action
                            .set(Some(TrackHeaderAction::InsertAt(ti + 1, TrackKind::Audio)));
                        ui.close_menu();
                    }
                    ui.separator();
                    let can_delete = same_kind_count > 1 && !track_locked;
                    if ui
                        .add_enabled(can_delete, Button::new(t.tl_delete_track))
                        .clicked()
                    {
                        pending_track_action.set(Some(TrackHeaderAction::Delete(ti)));
                        ui.close_menu();
                    }
                };
                header_bg_resp.context_menu(build_track_menu);

                let header_inner_raw = Rect::from_min_max(
                    Pos2::new(header_rect.left() + 16.0, header_rect.top() + 3.0),
                    Pos2::new(header_rect.right() - 10.0, header_rect.bottom() - 3.0),
                );
                let header_clip = header_inner_raw.intersect(body_clip_rect);
                if header_clip.height() >= 18.0 {
                    ui.allocate_new_ui(
                        egui::UiBuilder::new()
                            .id_salt(("track_hdr_ui", track.id))
                            .max_rect(header_inner_raw),
                        |ui| {
                            ui.set_clip_rect(header_clip);
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.spacing_mut().button_padding = Vec2::new(4.0, 2.0);
                            ui.horizontal_centered(|ui| {
                                let btn_side = header_inner_raw.height().clamp(18.0, 22.0);
                                let collapse_sz = Vec2::splat(btn_side.min(20.0));
                                let micro_sz = Vec2::splat(btn_side);
                                let right_btn_count = if track.kind == TrackKind::Audio {
                                    3
                                } else {
                                    4
                                };
                                let right_w = right_btn_count as f32 * btn_side
                                    + (right_btn_count - 1) as f32 * 4.0;
                                let max_name_w =
                                    (header_inner_raw.width() - collapse_sz.x - 4.0 - 4.0 - right_w)
                                        .max(20.0);

                                let collapse_icon = if track.collapsed {
                                    Icon::ChevronRight
                                } else {
                                    Icon::ChevronDown
                                };
                                let collapse_resp = icon_button(
                                    ui,
                                    collapse_icon,
                                    collapse_sz,
                                    12.0,
                                    true,
                                    false,
                                    if track.collapsed {
                                        t.tl_expand_tip
                                    } else {
                                        t.tl_collapse_tip
                                    },
                                );
                                any_header_btn_hovered |= collapse_resp.hovered();
                                if collapse_resp.clicked() {
                                    toggle_collapse = Some(ti);
                                }
                                collapse_resp.context_menu(build_track_menu);

                                ui.add_sized(
                                    Vec2::new(max_name_w, btn_side),
                                    egui::Label::new(
                                        RichText::new(&track.name)
                                            .strong()
                                            .size(12.5)
                                            .color(TEXT_PRIMARY),
                                    )
                                    .truncate(),
                                );

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let lck_icon = if track.locked {
                                        Icon::Lock
                                    } else {
                                        Icon::LockOpen
                                    };
                                    let lck_resp = icon_button(
                                        ui,
                                        lck_icon,
                                        micro_sz,
                                        13.0,
                                        true,
                                        track.locked,
                                        if track.locked {
                                            t.tl_unlock_tip
                                        } else {
                                            t.tl_lock_tip
                                        },
                                    );
                                    any_header_btn_hovered |= lck_resp.hovered();
                                    if lck_resp.clicked() {
                                        toggle_lock = Some(ti);
                                    }
                                    lck_resp.context_menu(build_track_menu);

                                    let solo_tip = if track.solo {
                                        t.tl_unsolo_tip
                                    } else {
                                        t.tl_solo_tip
                                    };
                                    let (solo_rect, solo_raw) =
                                        ui.allocate_exact_size(micro_sz, Sense::click());
                                    if ui.is_rect_visible(solo_rect) {
                                        let hovered = solo_raw.hovered();
                                        let solo_fill = if track.solo {
                                            ACCENT_PURPLE_SUBTLE
                                        } else if hovered {
                                            BG_ELEVATED
                                        } else {
                                            BG_CARD
                                        };
                                        let solo_border = if track.solo {
                                            ACCENT_PURPLE
                                        } else if hovered {
                                            ACCENT_PURPLE_HOVER
                                        } else {
                                            BORDER_SUBTLE
                                        };
                                        let solo_fg = if track.solo || hovered {
                                            Color32::WHITE
                                        } else {
                                            TEXT_PRIMARY
                                        };
                                        let p = ui.painter();
                                        p.rect_filled(solo_rect, CornerRadius::same(5), solo_fill);
                                        p.rect_stroke(
                                            solo_rect,
                                            CornerRadius::same(5),
                                            Stroke::new(1.0_f32, solo_border),
                                            egui::StrokeKind::Inside,
                                        );
                                        p.text(
                                            solo_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "S",
                                            egui::FontId::proportional(11.5),
                                            solo_fg,
                                        );
                                    }
                                    let solo_resp = solo_raw
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(solo_tip);
                                    any_header_btn_hovered |= solo_resp.hovered();
                                    if solo_resp.clicked() {
                                        toggle_solo = Some(ti);
                                    }
                                    solo_resp.context_menu(build_track_menu);

                                    if track.kind != TrackKind::Text {
                                        let spk_icon = if track.muted {
                                            Icon::VolumeMuted
                                        } else {
                                            Icon::VolumeOn
                                        };
                                        let spk_resp = icon_button(
                                            ui,
                                            spk_icon,
                                            micro_sz,
                                            13.0,
                                            true,
                                            track.muted,
                                            if track.muted {
                                                t.tl_unmute_tip
                                            } else {
                                                t.tl_mute_tip
                                            },
                                        );
                                        any_header_btn_hovered |= spk_resp.hovered();
                                        if spk_resp.clicked() {
                                            toggle_mute = Some(ti);
                                        }
                                        spk_resp.context_menu(build_track_menu);
                                    } else {
                                        let plus_resp = icon_button(
                                            ui,
                                            Icon::Plus,
                                            micro_sz,
                                            13.0,
                                            !track.locked,
                                            false,
                                            if track.locked {
                                                t.tl_track_locked_tip
                                            } else {
                                                t.tl_add_text_tip
                                            },
                                        );
                                        any_header_btn_hovered |= plus_resp.hovered();
                                        if plus_resp.clicked() {
                                            add_text_on_track = Some(ti);
                                        }
                                        plus_resp.context_menu(build_track_menu);
                                    }

                                    if track.kind != TrackKind::Audio {
                                        let eye_icon = if track.hidden {
                                            Icon::EyeOff
                                        } else {
                                            Icon::Eye
                                        };
                                        let eye_resp = icon_button(
                                            ui,
                                            eye_icon,
                                            micro_sz,
                                            13.0,
                                            true,
                                            track.hidden,
                                            if track.hidden {
                                                t.tl_show_tip
                                            } else {
                                                t.tl_hide_tip
                                            },
                                        );
                                        any_header_btn_hovered |= eye_resp.hovered();
                                        if eye_resp.clicked() {
                                            toggle_hide = Some(ti);
                                        }
                                        eye_resp.context_menu(build_track_menu);
                                    }
                                });
                            });
                        },
                    );
                }

                let lane_clip_rect = lane_rect.intersect(tracks_rect);
                draw_track_clips(app, ui, lane_clip_rect, track, y0, y1, px_per_us, hover_pos, time_to_x, x_to_time);
            }

            if let Some(ti) = toggle_hide {
                app.push_undo_snapshot();
                app.project.tracks[ti].hidden = !app.project.tracks[ti].hidden;
            }
            if let Some(ti) = toggle_mute {
                app.push_undo_snapshot();
                app.project.tracks[ti].muted = !app.project.tracks[ti].muted;
                app.restart_audio_from_playhead();
            }
            if let Some(ti) = toggle_solo {
                app.push_undo_snapshot();
                app.project.tracks[ti].solo = !app.project.tracks[ti].solo;
                app.restart_audio_from_playhead();
            }
            if let Some(ti) = toggle_lock {
                app.push_undo_snapshot();
                app.project.tracks[ti].locked = !app.project.tracks[ti].locked;
            }
            if let Some(ti) = toggle_collapse {
                toggle_track_collapse(&mut app.project.tracks[ti]);
            }
            if let Some(ti) = add_text_on_track {
                app.add_text_preset_to_track(ti, t.titles_center_name, TextStyle::title_center(t.titles_center_default));
            }
            if let Some(action) = pending_track_action.get() {
                match action {
                    TrackHeaderAction::InsertAt(idx, kind) => app.add_track_at(idx, kind),
                    TrackHeaderAction::Delete(idx) => app.delete_track_at(idx),
                    TrackHeaderAction::ToggleCollapse(idx) => {
                        if let Some(t) = app.project.tracks.get_mut(idx) {
                            toggle_track_collapse(t);
                        }
                    }
                }
            }

            // Divider between track headers and timeline lanes
            painter.line_segment(
                [
                    Pos2::new(full_rect.left() + HEADER_WIDTH, full_rect.top()),
                    Pos2::new(full_rect.left() + HEADER_WIDTH, full_rect.bottom()),
                ],
                Stroke::new(1.5_f32, Color32::from_rgb(86, 98, 122)),
            );
    any_header_btn_hovered
}
