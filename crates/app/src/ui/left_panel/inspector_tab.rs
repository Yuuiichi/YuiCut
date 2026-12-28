use crate::state::YuiCutApp;
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_HOVER, ACCENT_PURPLE_LIGHT, BG_CARD, BG_DARKEST, BORDER_SUBTLE,
    CLIP_AUDIO_SEL, CLIP_TEXT_SEL, CLIP_VIDEO_SEL, TEXT_MUTED, TEXT_ON_ACCENT, TEXT_PRIMARY,
};
use crate::ui::icons::{paint_icon, section_header, Icon};
use egui::{
    Button, Color32, CornerRadius, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
    Vec2,
};
use yuicut_core::{
    format_timecode, secs_to_us, us_to_secs, BlurKind, ClipContent, Easing, KeyframeProperty,
    MediaKind, TextAnimation, TimeUs, KEYFRAME_TIME_TOL_US,
};
fn inspector_card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn inspector_chip(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let fill = if selected { ACCENT_PURPLE } else { BG_DARKEST };
    let border = if selected {
        ACCENT_PURPLE_LIGHT
    } else {
        BORDER_SUBTLE
    };
    let text_col = if selected {
        TEXT_ON_ACCENT
    } else {
        TEXT_PRIMARY
    };
    ui.add(
        Button::new(RichText::new(label).size(11.0).color(text_col).strong())
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(5))
            .min_size(Vec2::new(0.0, 22.0)),
    )
}

fn color_swatch(ui: &mut Ui, current: [u8; 4], target: [u8; 4], tooltip: &str) -> bool {
    let col = Color32::from_rgba_unmultiplied(target[0], target[1], target[2], target[3]);
    let selected = current[0] == target[0] && current[1] == target[1] && current[2] == target[2];
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let rect = rect.shrink(1.0);
    ui.painter().rect_filled(rect, CornerRadius::same(4), col);
    let stroke = if selected {
        Stroke::new(2.0_f32, ACCENT_PURPLE_LIGHT)
    } else if resp.hovered() {
        Stroke::new(1.5_f32, Color32::WHITE)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };
    ui.painter()
        .rect_stroke(rect, CornerRadius::same(4), stroke, egui::StrokeKind::Inside);
    resp.on_hover_text(tooltip).clicked()
}

struct SliderInteraction {
    changed: bool,
    active: bool,
}

fn easing_label(t: &'static crate::i18n::Strings, easing: Easing) -> &'static str {
    match easing {
        Easing::Linear => t.insp_kf_easing_linear,
        Easing::EaseIn => t.insp_kf_easing_ease_in,
        Easing::EaseOut => t.insp_kf_easing_ease_out,
        Easing::EaseInOut => t.insp_kf_easing_ease_in_out,
    }
}

#[allow(clippy::too_many_arguments)]
fn keyframe_controls(
    ui: &mut Ui,
    t: &'static crate::i18n::Strings,
    edited: &mut yuicut_core::Clip,
    prop: KeyframeProperty,
    local_us: TimeUs,
    current_val: f32,
    pending_jump: &mut Option<TimeUs>,
    changed: &mut bool,
    discrete_change: &mut bool,
) {
    let prev_t = edited.keyframes.prev_keyframe_time(prop, local_us);
    let next_t = edited.keyframes.next_keyframe_time(prop, local_us);
    let on_kf = edited
        .keyframes
        .has_keyframe_near(prop, local_us, KEYFRAME_TIME_TOL_US);
    let has_any = !edited.keyframes.track(prop).is_empty();

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;

        // Previous keyframe button ◀
        let prev_resp = ui
            .add_enabled(
                prev_t.is_some(),
                Button::new(RichText::new("◀").size(9.5))
                    .frame(false)
                    .min_size(Vec2::new(14.0, 20.0)),
            )
            .on_hover_text(t.insp_kf_prev_tip);
        if prev_resp.clicked() {
            if let Some(pt) = prev_t {
                *pending_jump = Some(edited.timeline_start_us + pt);
            }
        }

        // Toggle keyframe diamond ◆
        let (d_rect, d_resp) = ui.allocate_exact_size(Vec2::new(18.0, 20.0), Sense::click());
        let center = d_rect.center();
        let r = 4.5_f32;
        let diamond = vec![
            egui::pos2(center.x, center.y - r),
            egui::pos2(center.x + r, center.y),
            egui::pos2(center.x, center.y + r),
            egui::pos2(center.x - r, center.y),
        ];
        let (fill, stroke) = if on_kf.is_some() {
            (
                ACCENT_PURPLE_LIGHT,
                Stroke::new(1.2_f32, Color32::WHITE),
            )
        } else if has_any {
            (
                Color32::TRANSPARENT,
                Stroke::new(1.5_f32, ACCENT_PURPLE_LIGHT),
            )
        } else if d_resp.hovered() {
            (
                Color32::TRANSPARENT,
                Stroke::new(1.4_f32, TEXT_PRIMARY),
            )
        } else {
            (
                Color32::TRANSPARENT,
                Stroke::new(1.2_f32, TEXT_MUTED),
            )
        };
        ui.painter()
            .add(egui::Shape::convex_polygon(diamond, fill, stroke));
        if d_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if d_resp.on_hover_text(t.insp_kf_toggle_tip).clicked() {
            if on_kf.is_some() {
                edited
                    .keyframes
                    .remove_keyframe_near(prop, local_us, KEYFRAME_TIME_TOL_US);
            } else {
                edited
                    .keyframes
                    .set_keyframe(prop, local_us, current_val, Easing::Linear);
            }
            *changed = true;
            *discrete_change = true;
        }

        // Next keyframe button ▶
        let next_resp = ui
            .add_enabled(
                next_t.is_some(),
                Button::new(RichText::new("▶").size(9.5))
                    .frame(false)
                    .min_size(Vec2::new(14.0, 20.0)),
            )
            .on_hover_text(t.insp_kf_next_tip);
        if next_resp.clicked() {
            if let Some(nt) = next_t {
                *pending_jump = Some(edited.timeline_start_us + nt);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn keyframe_easing_row(
    ui: &mut Ui,
    t: &'static crate::i18n::Strings,
    clip_id: uuid::Uuid,
    edited: &mut yuicut_core::Clip,
    prop: KeyframeProperty,
    local_us: TimeUs,
    changed: &mut bool,
    discrete_change: &mut bool,
) {
    let Some(idx) = edited
        .keyframes
        .has_keyframe_near(prop, local_us, KEYFRAME_TIME_TOL_US)
    else {
        return;
    };
    let cur_easing = edited.keyframes.track(prop)[idx].easing;
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        ui.add(
            egui::Label::new(RichText::new(t.insp_kf_easing).size(10.5).color(TEXT_MUTED))
                .truncate(),
        );
        egui::ComboBox::from_id_salt(("kf_easing", clip_id, prop))
            .width(98.0)
            .selected_text(RichText::new(easing_label(t, cur_easing)).size(11.0))
            .show_ui(ui, |ui| {
                for ease in [
                    Easing::Linear,
                    Easing::EaseIn,
                    Easing::EaseOut,
                    Easing::EaseInOut,
                ] {
                    if ui
                        .selectable_label(cur_easing == ease, easing_label(t, ease))
                        .clicked()
                    {
                        edited.keyframes.track_mut(prop)[idx].easing = ease;
                        *changed = true;
                        *discrete_change = true;
                    }
                }
            });
    });
}

fn set_keyframed_or_static(
    edited: &mut yuicut_core::Clip,
    prop: KeyframeProperty,
    local_us: TimeUs,
    new_val: f32,
    apply_static: impl FnOnce(&mut yuicut_core::Clip, f32),
) {
    if !edited.keyframes.track(prop).is_empty() {
        let easing = edited
            .keyframes
            .has_keyframe_near(prop, local_us, KEYFRAME_TIME_TOL_US)
            .map(|i| edited.keyframes.track(prop)[i].easing)
            .unwrap_or(Easing::Linear);
        edited.keyframes.set_keyframe(prop, local_us, new_val, easing);
    } else {
        apply_static(edited, new_val);
    }
}

fn inspector_slider_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    decimals: usize,
    suffix: &str,
) -> SliderInteraction {
    inspector_slider_row_with_trailing(ui, label, value, range, decimals, suffix, 0.0, |_| {})
}

#[allow(clippy::too_many_arguments)]
fn inspector_slider_row_with_trailing(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    decimals: usize,
    suffix: &str,
    trailing_w: f32,
    trailing: impl FnOnce(&mut Ui),
) -> SliderInteraction {
    let mut changed = false;
    let mut interacting = false;
    let min_v = *range.start();
    let max_v = *range.end();
    let span = (max_v - min_v).max(1e-6);
    let rail_border = Color32::from_rgb(76, 86, 108);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.allocate_ui_with_layout(
            Vec2::new(62.0, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).size(12.0).color(TEXT_MUTED)).truncate(),
                );
            },
        );

        let dv_w = 56.0;
        let extra = if trailing_w > 0.0 {
            trailing_w + 6.0
        } else {
            0.0
        };
        let bar_w = (ui.available_width() - dv_w - 6.0 - extra).max(36.0);
        let (bar_rect, resp) = ui.allocate_exact_size(Vec2::new(bar_w, 22.0), Sense::click_and_drag());
        let rail_rect = Rect::from_center_size(
            bar_rect.center(),
            Vec2::new((bar_w - 14.0).max(20.0), 6.0),
        );

        if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let frac = ((pos.x - rail_rect.left()) / rail_rect.width().max(1.0)).clamp(0.0, 1.0);
                *value = min_v + frac * span;
                changed = true;
            }
        }
        interacting |= resp.dragged() || resp.is_pointer_button_down_on();

        let active = resp.hovered() || resp.dragged();
        let frac = ((*value - min_v) / span).clamp(0.0, 1.0);
        let knob_x = rail_rect.left() + rail_rect.width() * frac;

        let painter = ui.painter();
        painter.rect_filled(rail_rect, CornerRadius::same(3), BG_DARKEST);
        painter.rect_stroke(
            rail_rect,
            CornerRadius::same(3),
            Stroke::new(1.0_f32, rail_border),
            egui::StrokeKind::Inside,
        );
        if frac > 0.001 {
            let fill_rect = Rect::from_min_max(
                rail_rect.min,
                egui::pos2(knob_x, rail_rect.bottom()),
            );
            painter.rect_filled(
                fill_rect,
                CornerRadius::same(3),
                if active {
                    ACCENT_PURPLE_HOVER
                } else {
                    ACCENT_PURPLE
                },
            );
        }
        let knob_r = if active { 7.5 } else { 6.5 };
        let knob_center = egui::pos2(knob_x, rail_rect.center().y);
        painter.circle_filled(knob_center, knob_r, Color32::WHITE);
        painter.circle_stroke(knob_center, knob_r, Stroke::new(1.5_f32, ACCENT_PURPLE));

        if resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.bg_fill = BG_DARKEST;
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0_f32, rail_border);
            ui.visuals_mut().widgets.hovered.bg_fill = BG_DARKEST;
            ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_PURPLE_HOVER);
            let dv_resp = ui.add_sized(
                Vec2::new(dv_w, 22.0),
                egui::DragValue::new(value)
                    .range(range)
                    .fixed_decimals(decimals)
                    .suffix(suffix)
                    .speed(span / 200.0),
            );
            if dv_resp.changed() {
                changed = true;
            }
            interacting |= dv_resp.dragged() || dv_resp.has_focus();
        });

        if trailing_w > 0.0 {
            trailing(ui);
        }
    });

    SliderInteraction {
        changed,
        active: interacting,
    }
}

#[allow(clippy::too_many_arguments)]
fn show_transition_section(
    ui: &mut Ui,
    t: &'static crate::i18n::Strings,
    edited: &yuicut_core::Clip,
    prev_clip_info: Option<(yuicut_core::TimeUs, bool)>,
    pending_transition_edit: &mut Option<(
        Option<yuicut_core::ClipTransition>,
        bool,
        Option<&'static str>,
    )>,
    active_continuous_key: &mut Option<&'static str>,
) {
    let can_apply = prev_clip_info.is_some_and(|(_, locked)| !locked);
    let is_locked = prev_clip_info.is_some_and(|(_, locked)| locked);
    let current_dur_or_500ms = edited
        .transition_in
        .map(|tr| tr.duration_us)
        .unwrap_or(yuicut_core::DEFAULT_TRANSITION_DURATION_US);

    inspector_card(ui, |ui| {
        section_header(ui, Icon::Blend, t.insp_transition_card, ACCENT_PURPLE_LIGHT);
        ui.add_space(2.0);
        ui.label(
            RichText::new(t.insp_transition_tip)
                .size(10.5)
                .color(TEXT_MUTED),
        );
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            if ui
                .add_enabled_ui(!is_locked, |ui| {
                    inspector_chip(ui, t.insp_transition_none, edited.transition_in.is_none())
                })
                .inner
                .clicked()
            {
                *pending_transition_edit = Some((None, true, None));
            }
            let is_crossfade = matches!(
                edited.transition_in.map(|tr| tr.kind),
                Some(yuicut_core::TransitionKind::Crossfade)
            );
            if ui
                .add_enabled_ui(can_apply, |ui| {
                    inspector_chip(ui, t.insp_transition_crossfade, is_crossfade)
                })
                .inner
                .clicked()
            {
                *pending_transition_edit = Some((
                    Some(yuicut_core::ClipTransition {
                        kind: yuicut_core::TransitionKind::Crossfade,
                        duration_us: current_dur_or_500ms,
                    }),
                    true,
                    None,
                ));
            }
            let is_dip = matches!(
                edited.transition_in.map(|tr| tr.kind),
                Some(yuicut_core::TransitionKind::DipToBlack)
            );
            if ui
                .add_enabled_ui(can_apply, |ui| {
                    inspector_chip(ui, t.insp_transition_dip_to_black, is_dip)
                })
                .inner
                .clicked()
            {
                *pending_transition_edit = Some((
                    Some(yuicut_core::ClipTransition {
                        kind: yuicut_core::TransitionKind::DipToBlack,
                        duration_us: current_dur_or_500ms,
                    }),
                    true,
                    None,
                ));
            }
        });

        if let Some(tr) = edited.transition_in {
            ui.add_space(6.0);
            let prev_dur = prev_clip_info
                .map(|(d, _)| d)
                .unwrap_or(edited.duration_us);
            let max_secs = match tr.kind {
                yuicut_core::TransitionKind::Crossfade => {
                    ((prev_dur.min(edited.duration_us) / 2) as f32 / 1_000_000.0).clamp(0.1, 3.0)
                }
                yuicut_core::TransitionKind::DipToBlack => {
                    (prev_dur.min(edited.duration_us) as f32 / 1_000_000.0).clamp(0.1, 3.0)
                }
            };
            let mut dur_s = (tr.duration_us as f32 / 1_000_000.0).clamp(0.1, max_secs);
            let res = inspector_slider_row(
                ui,
                t.insp_transition_duration,
                &mut dur_s,
                0.1..=max_secs,
                2,
                "s",
            );
            if res.active {
                *active_continuous_key = Some("transition_duration");
            }
            if res.changed {
                let dur_us = (dur_s as f64 * 1_000_000.0).round() as yuicut_core::TimeUs;
                *pending_transition_edit = Some((
                    Some(yuicut_core::ClipTransition {
                        kind: tr.kind,
                        duration_us: dur_us,
                    }),
                    false,
                    Some("transition_duration"),
                ));
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for secs in [0.3_f32, 0.5, 1.0, 1.5] {
                    let target_us = (secs as f64 * 1_000_000.0).round() as yuicut_core::TimeUs;
                    let active = (tr.duration_us - target_us).abs() < 25_000;
                    let enabled = secs <= max_secs + 0.001 && !is_locked;
                    if ui
                        .add_enabled_ui(enabled, |ui| {
                            inspector_chip(ui, &format!("{secs:.1}s"), active)
                        })
                        .inner
                        .clicked()
                    {
                        *pending_transition_edit = Some((
                            Some(yuicut_core::ClipTransition {
                                kind: tr.kind,
                                duration_us: target_us,
                            }),
                            true,
                            None,
                        ));
                    }
                }
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn show_fade_section(
    ui: &mut Ui,
    t: &'static crate::i18n::Strings,
    edited: &mut yuicut_core::Clip,
    max_fade_secs: f32,
    changed: &mut bool,
    discrete_change: &mut bool,
    changed_continuous_key: &mut Option<&'static str>,
    active_continuous_key: &mut Option<&'static str>,
) {
    inspector_card(ui, |ui| {
        section_header(
            ui,
            Icon::Sparkles,
            t.insp_fade_card,
            ACCENT_PURPLE_LIGHT,
        );
        ui.add_space(6.0);

        let mut fi_s = us_to_secs(edited.fade_in_us) as f32;
        let fi_res = inspector_slider_row(
            ui,
            t.insp_fade_in,
            &mut fi_s,
            0.0..=max_fade_secs.max(0.1),
            2,
            " s",
        );
        if fi_res.active {
            *active_continuous_key = Some("fade_in");
        }
        if fi_res.changed {
            let max_fi = edited.duration_us.saturating_sub(edited.fade_out_us);
            edited.fade_in_us = secs_to_us(fi_s as f64).min(max_fi);
            *changed = true;
            *changed_continuous_key = Some("fade_in");
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for preset in [0.0_f64, 0.5, 1.0, 2.0] {
                let target_us = secs_to_us(preset);
                let active = (edited.fade_in_us - target_us).abs() < 25_000;
                let lbl = if preset == 0.0 {
                    "0s".to_string()
                } else {
                    format!("{preset:.1}s")
                };
                if inspector_chip(ui, &lbl, active).clicked() {
                    let max_fi = edited.duration_us.saturating_sub(edited.fade_out_us);
                    edited.fade_in_us = target_us.min(max_fi);
                    *changed = true;
                    *discrete_change = true;
                }
            }
        });

        ui.add_space(8.0);

        let mut fo_s = us_to_secs(edited.fade_out_us) as f32;
        let fo_res = inspector_slider_row(
            ui,
            t.insp_fade_out,
            &mut fo_s,
            0.0..=max_fade_secs.max(0.1),
            2,
            " s",
        );
        if fo_res.active {
            *active_continuous_key = Some("fade_out");
        }
        if fo_res.changed {
            let max_fo = edited.duration_us.saturating_sub(edited.fade_in_us);
            edited.fade_out_us = secs_to_us(fo_s as f64).min(max_fo);
            *changed = true;
            *changed_continuous_key = Some("fade_out");
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for preset in [0.0_f64, 0.5, 1.0, 2.0] {
                let target_us = secs_to_us(preset);
                let active = (edited.fade_out_us - target_us).abs() < 25_000;
                let lbl = if preset == 0.0 {
                    "0s".to_string()
                } else {
                    format!("{preset:.1}s")
                };
                if inspector_chip(ui, &lbl, active).clicked() {
                    let max_fo = edited.duration_us.saturating_sub(edited.fade_in_us);
                    edited.fade_out_us = target_us.min(max_fo);
                    *changed = true;
                    *discrete_change = true;
                }
            }
        });
    });
}

pub(super) fn show_inspector_tab(app: &mut YuiCutApp, ui: &mut Ui) {
    let t = app.t();
    let Some(clip_id) = app.selected_clip_id else {
        app.inspector_edit_session = None;
        ui.add_space(12.0);
        inspector_card(ui, |ui| {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                paint_icon(ui.painter(), icon_rect, Icon::SlidersHorizontal, TEXT_MUTED);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(t.insp_no_clip_title)
                        .strong()
                        .size(13.0)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(t.insp_no_clip_sub)
                            .size(11.5)
                            .color(TEXT_MUTED),
                    )
                    .wrap(),
                );
            });
            ui.add_space(8.0);
        });
        return;
    };

    let Some((track_idx, clip_snapshot)) = app.project.find_clip(clip_id) else {
        app.selected_clip_id = None;
        app.inspector_edit_session = None;
        return;
    };
    let track_kind = app.project.tracks[track_idx].kind;
    let track_locked = app.project.tracks[track_idx].locked;
    let original = clip_snapshot.clone();
    let mut edited = original.clone();
    let fps = app.project.fps;
    let local_us = (app.playhead_us - edited.timeline_start_us).clamp(0, edited.duration_us.max(0));
    let max_fade_secs = us_to_secs(edited.duration_us) as f32;
    let mut changed = false;
    let mut discrete_change = false;
    let mut pending_kf_jump: Option<TimeUs> = None;
    let mut changed_continuous_key: Option<&'static str> = None;
    let mut active_continuous_key: Option<&'static str> = None;
    let mut pending_transition_edit: Option<(
        Option<yuicut_core::ClipTransition>,
        bool,
        Option<&'static str>,
    )> = None;
    let prev_clip_info: Option<(yuicut_core::TimeUs, bool)> = app
        .project
        .tracks
        .get(track_idx)
        .and_then(|track| {
            yuicut_core::find_previous_adjacent_or_overlapping_clip(track, clip_id)
                .map(|prev_idx| (track.clips[prev_idx].duration_us, track.locked))
        });

    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        // 1. Compact Header Card
        let (kind_label, kind_color) = if edited.is_text() {
            (t.insp_kind_text, CLIP_TEXT_SEL)
        } else if track_kind == yuicut_core::TrackKind::Audio {
            (t.insp_kind_audio, CLIP_AUDIO_SEL)
        } else {
            (t.insp_kind_video, CLIP_VIDEO_SEL)
        };
        let badge_bg = Color32::from_rgba_unmultiplied(
            kind_color.r(),
            kind_color.g(),
            kind_color.b(),
            48,
        );

        inspector_card(ui, |ui| {
            ui.horizontal(|ui| {
                Frame::NONE
                    .fill(badge_bg)
                    .stroke(Stroke::new(1.0_f32, kind_color))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(kind_label)
                                .size(10.5)
                                .strong()
                                .color(kind_color),
                        );
                    });
                ui.add(
                    egui::Label::new(
                        RichText::new(&edited.label)
                            .strong()
                            .size(13.0)
                            .color(TEXT_PRIMARY),
                    )
                    .truncate(),
                );
            });
            ui.add_space(3.0);
            ui.label(
                RichText::new(format!(
                    "{} {}  ·  {} {:.2}s",
                    t.insp_start,
                    format_timecode(edited.timeline_start_us, fps),
                    t.insp_duration,
                    us_to_secs(edited.duration_us)
                ))
                .monospace()
                .size(11.0)
                .color(TEXT_MUTED),
            );
        });

        // 2. Content-specific primary cards
        ui.add_enabled_ui(!track_locked, |ui| {
        if edited.is_text() {
            // Card A: Contenido y estilo (PRIMARY for text)
            let mut text_label_update: Option<String> = None;
            inspector_card(ui, |ui| {
                section_header(ui, Icon::Type, t.insp_content_style, ACCENT_PURPLE_LIGHT);
                ui.add_space(6.0);

                if let ClipContent::Text(ref mut style) = edited.content {
                    let te_resp = ui.add(
                        egui::TextEdit::multiline(&mut style.text)
                            .desired_width(ui.available_width())
                            .desired_rows(3)
                            .hint_text(t.insp_text_hint),
                    );
                    if te_resp.has_focus() {
                        active_continuous_key = Some("text_content");
                    }
                    if te_resp.changed() {
                        text_label_update = Some(
                            style
                                .text
                                .lines()
                                .next()
                                .unwrap_or(t.insp_kind_text)
                                .chars()
                                .take(24)
                                .collect(),
                        );
                        changed = true;
                        changed_continuous_key = Some("text_content");
                    }

                    ui.add_space(8.0);
                    let font_res = inspector_slider_row(ui, t.insp_size, &mut style.font_size, 16.0..=140.0, 0, " px");
                    if font_res.active {
                        active_continuous_key = Some("text_font_size");
                    }
                    if font_res.changed {
                        changed = true;
                        changed_continuous_key = Some("text_font_size");
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for preset in [32.0_f32, 48.0, 72.0, 96.0] {
                            let active = (style.font_size - preset).abs() < 1.0;
                            if inspector_chip(ui, &format!("{preset:.0} px"), active).clicked() {
                                style.font_size = preset;
                                changed = true;
                                discrete_change = true;
                            }
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t.insp_color).size(12.0).color(TEXT_MUTED));
                        let mut col = Color32::from_rgba_unmultiplied(
                            style.color[0],
                            style.color[1],
                            style.color[2],
                            style.color[3],
                        );
                        let col_resp = ui.color_edit_button_srgba(&mut col);
                        if col_resp.has_focus() || col_resp.clicked() {
                            active_continuous_key = Some("text_color");
                        }
                        if col_resp.changed() {
                            style.color = col.to_array();
                            changed = true;
                            changed_continuous_key = Some("text_color");
                        }
                        ui.add_space(4.0);
                        let swatches: [([u8; 4], &str); 5] = [
                            ([255, 255, 255, 255], t.insp_swatch_white),
                            ([250, 204, 21, 255], t.insp_swatch_yellow),
                            ([192, 132, 252, 255], t.insp_swatch_purple),
                            ([56, 189, 248, 255], t.insp_swatch_cyan),
                            ([17, 24, 39, 255], t.insp_swatch_black),
                        ];
                        for (rgba, name) in swatches {
                            if color_swatch(ui, style.color, rgba, name) {
                                style.color = rgba;
                                changed = true;
                                discrete_change = true;
                            }
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(&mut style.bg_enabled, RichText::new(t.insp_bg_checkbox).size(12.0))
                            .changed()
                        {
                            changed = true;
                            discrete_change = true;
                        }
                        if style.bg_enabled {
                            let mut bg = Color32::from_rgba_unmultiplied(
                                style.bg_color[0],
                                style.bg_color[1],
                                style.bg_color[2],
                                style.bg_color[3],
                            );
                            let bg_resp = ui.color_edit_button_srgba(&mut bg);
                            if bg_resp.has_focus() || bg_resp.clicked() {
                                active_continuous_key = Some("text_bg_color");
                            }
                            if bg_resp.changed() {
                                style.bg_color = bg.to_array();
                                changed = true;
                                changed_continuous_key = Some("text_bg_color");
                            }
                            ui.label(RichText::new(t.insp_bg_color).size(11.0).color(TEXT_MUTED));
                        }
                    });

                    // Font selector
                    ui.add_space(6.0);
                    let selected_font_label = style
                        .font_path
                        .as_deref()
                        .and_then(|p| {
                            app.available_fonts
                                .iter()
                                .find(|f| f.path.to_string_lossy() == p)
                                .map(|f| f.display_name.clone())
                                .or_else(|| {
                                    std::path::Path::new(p)
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .map(|s| s.to_string())
                                })
                        })
                        .unwrap_or_else(|| t.insp_font_default.to_string());
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(62.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(RichText::new(t.insp_font).size(12.0).color(TEXT_MUTED));
                            },
                        );
                        egui::ComboBox::from_id_salt(("text_font_combo", clip_id))
                            .width((ui.available_width() - 4.0).max(120.0))
                            .selected_text(selected_font_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(style.font_path.is_none(), t.insp_font_default)
                                    .clicked()
                                {
                                    style.font_path = None;
                                    changed = true;
                                    discrete_change = true;
                                }
                                for font in &app.available_fonts {
                                    let fpath = font.path.to_string_lossy().into_owned();
                                    let is_sel = style.font_path.as_deref() == Some(fpath.as_str());
                                    if ui.selectable_label(is_sel, &font.display_name).clicked() {
                                        style.font_path = Some(fpath);
                                        changed = true;
                                        discrete_change = true;
                                    }
                                }
                            });
                    });

                    // Outline (Contorno)
                    ui.add_space(6.0);
                    let ol_res = inspector_slider_row(
                        ui,
                        t.insp_outline,
                        &mut style.outline_width,
                        0.0..=16.0,
                        1,
                        " px",
                    );
                    if ol_res.active {
                        active_continuous_key = Some("text_outline_width");
                    }
                    if ol_res.changed {
                        changed = true;
                        changed_continuous_key = Some("text_outline_width");
                    }
                    if style.outline_width > 0.05 {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t.insp_outline_color).size(11.5).color(TEXT_MUTED),
                            );
                            let mut olc = Color32::from_rgba_unmultiplied(
                                style.outline_color[0],
                                style.outline_color[1],
                                style.outline_color[2],
                                style.outline_color[3],
                            );
                            let olc_resp = ui.color_edit_button_srgba(&mut olc);
                            if olc_resp.has_focus() || olc_resp.clicked() {
                                active_continuous_key = Some("text_outline_color");
                            }
                            if olc_resp.changed() {
                                style.outline_color = olc.to_array();
                                changed = true;
                                changed_continuous_key = Some("text_outline_color");
                            }
                        });
                    }

                    // Shadow (Sombra)
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(&mut style.shadow_enabled, RichText::new(t.insp_shadow).size(12.0))
                            .changed()
                        {
                            changed = true;
                            discrete_change = true;
                        }
                        if style.shadow_enabled {
                            let mut sc = Color32::from_rgba_unmultiplied(
                                style.shadow_color[0],
                                style.shadow_color[1],
                                style.shadow_color[2],
                                style.shadow_color[3],
                            );
                            let sc_resp = ui.color_edit_button_srgba(&mut sc);
                            if sc_resp.has_focus() || sc_resp.clicked() {
                                active_continuous_key = Some("text_shadow_color");
                            }
                            if sc_resp.changed() {
                                style.shadow_color = sc.to_array();
                                changed = true;
                                changed_continuous_key = Some("text_shadow_color");
                            }
                            ui.label(RichText::new(t.insp_shadow_color).size(11.0).color(TEXT_MUTED));
                        }
                    });
                    if style.shadow_enabled {
                        let sx_res = inspector_slider_row(
                            ui,
                            t.insp_shadow_x,
                            &mut style.shadow_offset[0],
                            -20.0..=20.0,
                            0,
                            " px",
                        );
                        if sx_res.active {
                            active_continuous_key = Some("text_shadow_x");
                        }
                        if sx_res.changed {
                            changed = true;
                            changed_continuous_key = Some("text_shadow_x");
                        }
                        let sy_res = inspector_slider_row(
                            ui,
                            t.insp_shadow_y,
                            &mut style.shadow_offset[1],
                            -20.0..=20.0,
                            0,
                            " px",
                        );
                        if sy_res.active {
                            active_continuous_key = Some("text_shadow_y");
                        }
                        if sy_res.changed {
                            changed = true;
                            changed_continuous_key = Some("text_shadow_y");
                        }
                    }
                }

                ui.add_space(6.0);
                let cur_op = edited
                    .keyframes
                    .evaluate(KeyframeProperty::Opacity, local_us, edited.opacity);
                let mut opacity_pct = cur_op * 100.0;
                let op_res = inspector_slider_row_with_trailing(
                    ui,
                    t.insp_opacity,
                    &mut opacity_pct,
                    0.0..=100.0,
                    0,
                    "%",
                    58.0,
                    |ui| {
                        keyframe_controls(
                            ui,
                            t,
                            &mut edited,
                            KeyframeProperty::Opacity,
                            local_us,
                            cur_op,
                            &mut pending_kf_jump,
                            &mut changed,
                            &mut discrete_change,
                        );
                    },
                );
                if op_res.active {
                    active_continuous_key = Some("opacity");
                }
                if op_res.changed {
                    let new_op = (opacity_pct / 100.0).clamp(0.0, 1.0);
                    set_keyframed_or_static(
                        &mut edited,
                        KeyframeProperty::Opacity,
                        local_us,
                        new_op,
                        |c, v| c.opacity = v,
                    );
                    changed = true;
                    changed_continuous_key = Some("opacity");
                }
                keyframe_easing_row(
                    ui,
                    t,
                    clip_id,
                    &mut edited,
                    KeyframeProperty::Opacity,
                    local_us,
                    &mut changed,
                    &mut discrete_change,
                );

                ui.add_space(2.0);
                let mut dur_s = us_to_secs(edited.duration_us) as f32;
                let dur_res = inspector_slider_row(ui, t.insp_duration, &mut dur_s, 0.3..=60.0, 1, " s");
                if dur_res.active {
                    active_continuous_key = Some("text_duration");
                }
                if dur_res.changed {
                    edited.duration_us = secs_to_us(dur_s as f64);
                    edited.fade_in_us = edited.fade_in_us.min(edited.duration_us);
                    edited.fade_out_us = edited.fade_out_us.min(edited.duration_us);
                    changed = true;
                    changed_continuous_key = Some("text_duration");
                }
            });
            if let Some(new_label) = text_label_update {
                edited.label = new_label;
            }

            // Card B: Posición en pantalla
            inspector_card(ui, |ui| {
                section_header(
                    ui,
                    Icon::SlidersHorizontal,
                    t.insp_position_card,
                    ACCENT_PURPLE_LIGHT,
                );
                ui.add_space(6.0);

                if let ClipContent::Text(ref mut style) = edited.content {
                    egui::Grid::new(("text_align_grid", clip_id))
                        .num_columns(2)
                        .spacing([8.0, 6.0])
                        .min_col_width(64.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new(t.insp_horizontal).size(11.5).color(TEXT_MUTED));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (lbl, val) in [(t.insp_align_left, 0.18_f32), (t.insp_align_center, 0.50), (t.insp_align_right, 0.82)]
                                {
                                    let active = (style.pos_x - val).abs() < 0.025;
                                    if inspector_chip(ui, lbl, active).clicked() {
                                        style.pos_x = val;
                                        changed = true;
                                        discrete_change = true;
                                    }
                                }
                            });
                            ui.end_row();

                            ui.label(RichText::new(t.insp_vertical).size(11.5).color(TEXT_MUTED));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (lbl, val) in
                                    [(t.insp_align_top, 0.14_f32), (t.insp_align_middle, 0.50), (t.insp_align_bottom, 0.86)]
                                {
                                    let active = (style.pos_y - val).abs() < 0.025;
                                    if inspector_chip(ui, lbl, active).clicked() {
                                        style.pos_y = val;
                                        changed = true;
                                        discrete_change = true;
                                    }
                                }
                            });
                            ui.end_row();
                        });

                    ui.add_space(6.0);
                    let mut px_pct = style.pos_x * 100.0;
                    let px_res = inspector_slider_row(ui, t.insp_pos_x, &mut px_pct, 0.0..=100.0, 0, "%");
                    if px_res.active {
                        active_continuous_key = Some("text_pos_x");
                    }
                    if px_res.changed {
                        style.pos_x = px_pct / 100.0;
                        changed = true;
                        changed_continuous_key = Some("text_pos_x");
                    }

                    ui.add_space(2.0);
                    let mut py_pct = style.pos_y * 100.0;
                    let py_res = inspector_slider_row(ui, t.insp_pos_y, &mut py_pct, 0.0..=100.0, 0, "%");
                    if py_res.active {
                        active_continuous_key = Some("text_pos_y");
                    }
                    if py_res.changed {
                        style.pos_y = py_pct / 100.0;
                        changed = true;
                        changed_continuous_key = Some("text_pos_y");
                    }

                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(t.insp_text_tip)
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                }
            });

            // Card B2: Text Animation (Entry)
            inspector_card(ui, |ui| {
                section_header(
                    ui,
                    Icon::Sparkles,
                    t.insp_text_anim_card,
                    ACCENT_PURPLE_LIGHT,
                );
                ui.add_space(6.0);

                if let ClipContent::Text(ref mut style) = edited.content {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for (lbl, anim) in [
                            (t.insp_text_anim_none, TextAnimation::None),
                            (t.insp_text_anim_fade, TextAnimation::Fade),
                            (t.insp_text_anim_slide_up, TextAnimation::SlideUp),
                            (t.insp_text_anim_slide_down, TextAnimation::SlideDown),
                            (t.insp_text_anim_pop, TextAnimation::Pop),
                        ] {
                            let active = style.animation_in == anim;
                            if inspector_chip(ui, lbl, active).clicked() {
                                style.animation_in = anim;
                                changed = true;
                                discrete_change = true;
                            }
                        }
                    });

                    if style.animation_in != TextAnimation::None {
                        ui.add_space(6.0);
                        let mut dur_s = us_to_secs(style.effective_anim_in_us()) as f32;
                        let dur_res = inspector_slider_row(
                            ui,
                            t.insp_text_anim_duration,
                            &mut dur_s,
                            0.05..=2.0,
                            2,
                            " s",
                        );
                        if dur_res.active {
                            active_continuous_key = Some("text_anim_in_us");
                        }
                        if dur_res.changed {
                            style.anim_in_us = secs_to_us(dur_s.clamp(0.05, 2.0) as f64);
                            changed = true;
                            changed_continuous_key = Some("text_anim_in_us");
                        }
                    }
                }
            });

            // Card C: Transition & Animación (Fade)
            if prev_clip_info.is_some() || edited.transition_in.is_some() {
                show_transition_section(
                    ui,
                    t,
                    &edited,
                    prev_clip_info,
                    &mut pending_transition_edit,
                    &mut active_continuous_key,
                );
            }
            show_fade_section(
                ui,
                t,
                &mut edited,
                max_fade_secs,
                &mut changed,
                &mut discrete_change,
                &mut changed_continuous_key,
                &mut active_continuous_key,
            );
        } else {
            // Video / Audio cards
            inspector_card(ui, |ui| {
                section_header(ui, Icon::SlidersVertical, t.insp_video_audio_card, ACCENT_PURPLE_LIGHT);
                ui.add_space(6.0);
                if track_kind != yuicut_core::TrackKind::Audio {
                    let cur_op = edited.keyframes.evaluate(
                        KeyframeProperty::Opacity,
                        local_us,
                        edited.opacity,
                    );
                    let mut opacity_pct = cur_op * 100.0;
                    let op_res = inspector_slider_row_with_trailing(
                        ui,
                        t.insp_opacity,
                        &mut opacity_pct,
                        0.0..=100.0,
                        0,
                        "%",
                        58.0,
                        |ui| {
                            keyframe_controls(
                                ui,
                                t,
                                &mut edited,
                                KeyframeProperty::Opacity,
                                local_us,
                                cur_op,
                                &mut pending_kf_jump,
                                &mut changed,
                                &mut discrete_change,
                            );
                        },
                    );
                    if op_res.active {
                        active_continuous_key = Some("opacity");
                    }
                    if op_res.changed {
                        let new_op = (opacity_pct / 100.0).clamp(0.0, 1.0);
                        set_keyframed_or_static(
                            &mut edited,
                            KeyframeProperty::Opacity,
                            local_us,
                            new_op,
                            |c, v| c.opacity = v,
                        );
                        changed = true;
                        changed_continuous_key = Some("opacity");
                    }
                    keyframe_easing_row(
                        ui,
                        t,
                        clip_id,
                        &mut edited,
                        KeyframeProperty::Opacity,
                        local_us,
                        &mut changed,
                        &mut discrete_change,
                    );
                }

                if !edited.audio_detached {
                    ui.add_space(2.0);
                    let cur_vol = edited.keyframes.evaluate(
                        KeyframeProperty::Volume,
                        local_us,
                        edited.volume,
                    );
                    let mut vol_pct = cur_vol * 100.0;
                    let vol_res = inspector_slider_row_with_trailing(
                        ui,
                        t.insp_volume,
                        &mut vol_pct,
                        0.0..=200.0,
                        0,
                        "%",
                        58.0,
                        |ui| {
                            keyframe_controls(
                                ui,
                                t,
                                &mut edited,
                                KeyframeProperty::Volume,
                                local_us,
                                cur_vol,
                                &mut pending_kf_jump,
                                &mut changed,
                                &mut discrete_change,
                            );
                        },
                    );
                    if vol_res.active {
                        active_continuous_key = Some("volume");
                    }
                    if vol_res.changed {
                        let new_vol = (vol_pct / 100.0).clamp(0.0, 2.0);
                        set_keyframed_or_static(
                            &mut edited,
                            KeyframeProperty::Volume,
                            local_us,
                            new_vol,
                            |c, v| c.volume = v,
                        );
                        changed = true;
                        changed_continuous_key = Some("volume");
                    }
                    keyframe_easing_row(
                        ui,
                        t,
                        clip_id,
                        &mut edited,
                        KeyframeProperty::Volume,
                        local_us,
                        &mut changed,
                        &mut discrete_change,
                    );
                }

                let is_image_asset = edited
                    .asset_id()
                    .and_then(|id| app.project.find_asset(id))
                    .is_some_and(|a| a.kind == MediaKind::Image);
                if !is_image_asset {
                    ui.add_space(4.0);
                    let old_speed = edited.effective_speed();
                    let mut speed_val = old_speed;
                    let spd_res = inspector_slider_row(
                        ui,
                        t.insp_speed,
                        &mut speed_val,
                        yuicut_core::MIN_CLIP_SPEED..=yuicut_core::MAX_CLIP_SPEED,
                        2,
                        "x",
                    );
                    if spd_res.active {
                        active_continuous_key = Some("clip_speed");
                    }
                    if spd_res.changed {
                        let new_speed = speed_val
                            .clamp(yuicut_core::MIN_CLIP_SPEED, yuicut_core::MAX_CLIP_SPEED);
                        if (new_speed - old_speed).abs() > 0.001 {
                            edited.duration_us = ((edited.duration_us as f64
                                * old_speed as f64
                                / new_speed as f64)
                                .round() as yuicut_core::TimeUs)
                                .max(yuicut_core::MIN_CLIP_DURATION_US);
                            edited.fade_in_us = edited.fade_in_us.min(edited.duration_us);
                            edited.fade_out_us = edited.fade_out_us.min(edited.duration_us);
                            edited.speed = new_speed;
                            changed = true;
                            changed_continuous_key = Some("clip_speed");
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (lbl, preset) in [
                            ("0.5x", 0.5_f32),
                            ("1x", 1.0),
                            ("1.5x", 1.5),
                            ("2x", 2.0),
                            ("4x", 4.0),
                        ] {
                            let active = (edited.effective_speed() - preset).abs() < 0.02;
                            if inspector_chip(ui, lbl, active).clicked() {
                                let cur_speed = edited.effective_speed();
                                if (preset - cur_speed).abs() > 0.001 {
                                    edited.duration_us = ((edited.duration_us as f64
                                        * cur_speed as f64
                                        / preset as f64)
                                        .round() as yuicut_core::TimeUs)
                                        .max(yuicut_core::MIN_CLIP_DURATION_US);
                                    edited.fade_in_us = edited.fade_in_us.min(edited.duration_us);
                                    edited.fade_out_us = edited.fade_out_us.min(edited.duration_us);
                                    edited.speed = preset;
                                    changed = true;
                                    discrete_change = true;
                                }
                            }
                        }
                    });
                }

                let clip_has_audio = track_kind == yuicut_core::TrackKind::Audio
                    || edited
                        .asset_id()
                        .and_then(|id| app.project.find_asset(id))
                        .is_some_and(|a| a.has_audio);
                if !edited.audio_detached && clip_has_audio {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                        if ui
                            .checkbox(
                                &mut edited.audio_denoise,
                                RichText::new(t.insp_audio_denoise).size(11.5),
                            )
                            .on_hover_text(t.insp_audio_denoise_tip)
                            .changed()
                        {
                            changed = true;
                            discrete_change = true;
                        }
                        if ui
                            .checkbox(
                                &mut edited.audio_normalize,
                                RichText::new(t.insp_audio_normalize).size(11.5),
                            )
                            .on_hover_text(t.insp_audio_normalize_tip)
                            .changed()
                        {
                            changed = true;
                            discrete_change = true;
                        }
                    });
                }

                if edited.audio_detached {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(t.insp_audio_detached_note)
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                }
            });

            if track_kind != yuicut_core::TrackKind::Audio {
                let fill_scale = edited
                    .asset_id()
                    .and_then(|id| app.project.find_asset(id))
                    .filter(|a| a.width > 0 && a.height > 0)
                    .map(|a| {
                        let proj_aspect =
                            app.project.width.max(1) as f32 / app.project.height.max(1) as f32;
                        let asset_aspect = a.width as f32 / a.height as f32;
                        let (cl, cr, ct, cb) = edited.transform.clamped_crop();
                        let vis_w = (1.0 - cl - cr).max(0.01);
                        let vis_h = (1.0 - ct - cb).max(0.01);
                        let (fit_w_ratio, fit_h_ratio) = if proj_aspect > asset_aspect {
                            (asset_aspect / proj_aspect, 1.0)
                        } else {
                            (1.0, proj_aspect / asset_aspect)
                        };
                        let scale_x = 1.0 / (fit_w_ratio * vis_w);
                        let scale_y = 1.0 / (fit_h_ratio * vis_h);
                        scale_x.max(scale_y).clamp(0.1, 4.0)
                    })
                    .unwrap_or(1.0);

                inspector_card(ui, |ui| {
                    section_header(
                        ui,
                        Icon::SlidersHorizontal,
                        t.insp_transform_card,
                        ACCENT_PURPLE_LIGHT,
                    );
                    ui.add_space(6.0);

                    let cur_scale = edited.keyframes.evaluate(
                        KeyframeProperty::Scale,
                        local_us,
                        edited.transform.scale,
                    );
                    let mut scale_pct = cur_scale * 100.0;
                    let sc_res = inspector_slider_row_with_trailing(
                        ui,
                        t.insp_scale,
                        &mut scale_pct,
                        10.0..=400.0,
                        0,
                        "%",
                        58.0,
                        |ui| {
                            keyframe_controls(
                                ui,
                                t,
                                &mut edited,
                                KeyframeProperty::Scale,
                                local_us,
                                cur_scale,
                                &mut pending_kf_jump,
                                &mut changed,
                                &mut discrete_change,
                            );
                        },
                    );
                    if sc_res.active {
                        active_continuous_key = Some("transform_scale");
                    }
                    if sc_res.changed {
                        let new_scale = (scale_pct / 100.0).clamp(0.1, 4.0);
                        set_keyframed_or_static(
                            &mut edited,
                            KeyframeProperty::Scale,
                            local_us,
                            new_scale,
                            |c, v| c.transform.scale = v,
                        );
                        changed = true;
                        changed_continuous_key = Some("transform_scale");
                    }
                    keyframe_easing_row(
                        ui,
                        t,
                        clip_id,
                        &mut edited,
                        KeyframeProperty::Scale,
                        local_us,
                        &mut changed,
                        &mut discrete_change,
                    );

                    ui.add_space(2.0);
                    let cur_px = edited.keyframes.evaluate(
                        KeyframeProperty::PosX,
                        local_us,
                        edited.transform.pos_x,
                    );
                    let mut px_pct = cur_px * 100.0;
                    let px_res = inspector_slider_row_with_trailing(
                        ui,
                        t.insp_pos_x,
                        &mut px_pct,
                        -100.0..=100.0,
                        0,
                        "%",
                        58.0,
                        |ui| {
                            keyframe_controls(
                                ui,
                                t,
                                &mut edited,
                                KeyframeProperty::PosX,
                                local_us,
                                cur_px,
                                &mut pending_kf_jump,
                                &mut changed,
                                &mut discrete_change,
                            );
                        },
                    );
                    if px_res.active {
                        active_continuous_key = Some("transform_pos_x");
                    }
                    if px_res.changed {
                        let new_px = (px_pct / 100.0).clamp(-1.0, 1.0);
                        set_keyframed_or_static(
                            &mut edited,
                            KeyframeProperty::PosX,
                            local_us,
                            new_px,
                            |c, v| c.transform.pos_x = v,
                        );
                        changed = true;
                        changed_continuous_key = Some("transform_pos_x");
                    }
                    keyframe_easing_row(
                        ui,
                        t,
                        clip_id,
                        &mut edited,
                        KeyframeProperty::PosX,
                        local_us,
                        &mut changed,
                        &mut discrete_change,
                    );

                    ui.add_space(2.0);
                    let cur_py = edited.keyframes.evaluate(
                        KeyframeProperty::PosY,
                        local_us,
                        edited.transform.pos_y,
                    );
                    let mut py_pct = cur_py * 100.0;
                    let py_res = inspector_slider_row_with_trailing(
                        ui,
                        t.insp_pos_y,
                        &mut py_pct,
                        -100.0..=100.0,
                        0,
                        "%",
                        58.0,
                        |ui| {
                            keyframe_controls(
                                ui,
                                t,
                                &mut edited,
                                KeyframeProperty::PosY,
                                local_us,
                                cur_py,
                                &mut pending_kf_jump,
                                &mut changed,
                                &mut discrete_change,
                            );
                        },
                    );
                    if py_res.active {
                        active_continuous_key = Some("transform_pos_y");
                    }
                    if py_res.changed {
                        let new_py = (py_pct / 100.0).clamp(-1.0, 1.0);
                        set_keyframed_or_static(
                            &mut edited,
                            KeyframeProperty::PosY,
                            local_us,
                            new_py,
                            |c, v| c.transform.pos_y = v,
                        );
                        changed = true;
                        changed_continuous_key = Some("transform_pos_y");
                    }
                    keyframe_easing_row(
                        ui,
                        t,
                        clip_id,
                        &mut edited,
                        KeyframeProperty::PosY,
                        local_us,
                        &mut changed,
                        &mut discrete_change,
                    );

                    ui.add_space(2.0);
                    let cur_rot = edited.keyframes.evaluate(
                        KeyframeProperty::Rotation,
                        local_us,
                        edited.transform.rotation_deg,
                    );
                    let mut rot_val = cur_rot;
                    let rot_res = inspector_slider_row_with_trailing(
                        ui,
                        t.insp_rotation,
                        &mut rot_val,
                        -180.0..=180.0,
                        0,
                        "°",
                        58.0,
                        |ui| {
                            keyframe_controls(
                                ui,
                                t,
                                &mut edited,
                                KeyframeProperty::Rotation,
                                local_us,
                                cur_rot,
                                &mut pending_kf_jump,
                                &mut changed,
                                &mut discrete_change,
                            );
                        },
                    );
                    if rot_res.active {
                        active_continuous_key = Some("transform_rotation");
                    }
                    if rot_res.changed {
                        let new_rot = rot_val.clamp(-180.0, 180.0);
                        set_keyframed_or_static(
                            &mut edited,
                            KeyframeProperty::Rotation,
                            local_us,
                            new_rot,
                            |c, v| c.transform.rotation_deg = v,
                        );
                        changed = true;
                        changed_continuous_key = Some("transform_rotation");
                    }
                    keyframe_easing_row(
                        ui,
                        t,
                        clip_id,
                        &mut edited,
                        KeyframeProperty::Rotation,
                        local_us,
                        &mut changed,
                        &mut discrete_change,
                    );

                    ui.add_space(4.0);
                    let mut crop_l_pct = edited.transform.crop_left * 100.0;
                    let cl_res = inspector_slider_row(
                        ui,
                        t.insp_crop_left,
                        &mut crop_l_pct,
                        0.0..=45.0,
                        1,
                        "%",
                    );
                    if cl_res.active {
                        active_continuous_key = Some("transform_crop_l");
                    }
                    if cl_res.changed {
                        edited.transform.crop_left = (crop_l_pct / 100.0).clamp(0.0, 0.45);
                        changed = true;
                        changed_continuous_key = Some("transform_crop_l");
                    }

                    ui.add_space(2.0);
                    let mut crop_r_pct = edited.transform.crop_right * 100.0;
                    let cr_res = inspector_slider_row(
                        ui,
                        t.insp_crop_right,
                        &mut crop_r_pct,
                        0.0..=45.0,
                        1,
                        "%",
                    );
                    if cr_res.active {
                        active_continuous_key = Some("transform_crop_r");
                    }
                    if cr_res.changed {
                        edited.transform.crop_right = (crop_r_pct / 100.0).clamp(0.0, 0.45);
                        changed = true;
                        changed_continuous_key = Some("transform_crop_r");
                    }

                    ui.add_space(2.0);
                    let mut crop_t_pct = edited.transform.crop_top * 100.0;
                    let ct_res = inspector_slider_row(
                        ui,
                        t.insp_crop_top,
                        &mut crop_t_pct,
                        0.0..=45.0,
                        1,
                        "%",
                    );
                    if ct_res.active {
                        active_continuous_key = Some("transform_crop_t");
                    }
                    if ct_res.changed {
                        edited.transform.crop_top = (crop_t_pct / 100.0).clamp(0.0, 0.45);
                        changed = true;
                        changed_continuous_key = Some("transform_crop_t");
                    }

                    ui.add_space(2.0);
                    let mut crop_b_pct = edited.transform.crop_bottom * 100.0;
                    let cb_res = inspector_slider_row(
                        ui,
                        t.insp_crop_bottom,
                        &mut crop_b_pct,
                        0.0..=45.0,
                        1,
                        "%",
                    );
                    if cb_res.active {
                        active_continuous_key = Some("transform_crop_b");
                    }
                    if cb_res.changed {
                        edited.transform.crop_bottom = (crop_b_pct / 100.0).clamp(0.0, 0.45);
                        changed = true;
                        changed_continuous_key = Some("transform_crop_b");
                    }

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        let is_fit = (edited.transform.scale - 1.0).abs() < 0.01
                            && edited.transform.pos_x.abs() < 0.01
                            && edited.transform.pos_y.abs() < 0.01;
                        if inspector_chip(ui, t.insp_fit, is_fit)
                            .on_hover_text(t.insp_fit_tip)
                            .clicked()
                        {
                            edited.transform.scale = 1.0;
                            edited.transform.pos_x = 0.0;
                            edited.transform.pos_y = 0.0;
                            changed = true;
                            discrete_change = true;
                        }
                        let is_fill = (edited.transform.scale - fill_scale).abs() < 0.01
                            && edited.transform.pos_x.abs() < 0.01
                            && edited.transform.pos_y.abs() < 0.01;
                        if inspector_chip(ui, t.insp_fill, is_fill)
                            .on_hover_text(t.insp_fill_tip)
                            .clicked()
                        {
                            edited.transform.scale = fill_scale;
                            edited.transform.pos_x = 0.0;
                            edited.transform.pos_y = 0.0;
                            changed = true;
                            discrete_change = true;
                        }
                        if inspector_chip(ui, t.insp_flip_h, edited.transform.flip_h).clicked() {
                            edited.transform.flip_h = !edited.transform.flip_h;
                            changed = true;
                            discrete_change = true;
                        }
                        if inspector_chip(ui, t.insp_flip_v, edited.transform.flip_v).clicked() {
                            edited.transform.flip_v = !edited.transform.flip_v;
                            changed = true;
                            discrete_change = true;
                        }
                        if ui
                            .add_enabled(
                                !edited.transform.is_identity(),
                                Button::new(RichText::new(t.reset).size(11.0)),
                            )
                            .clicked()
                        {
                            edited.transform = yuicut_core::ClipTransform::default();
                            changed = true;
                            discrete_change = true;
                        }
                    });
                });

                inspector_card(ui, |ui| {
                    section_header(ui, Icon::Sun, t.insp_color_card, ACCENT_PURPLE_LIGHT);
                    ui.add_space(6.0);

                    let mut bright_pct = edited.color_adjust.brightness * 100.0;
                    let br_res = inspector_slider_row(
                        ui,
                        t.insp_brightness,
                        &mut bright_pct,
                        -50.0..=50.0,
                        0,
                        "%",
                    );
                    if br_res.active {
                        active_continuous_key = Some("color_brightness");
                    }
                    if br_res.changed {
                        edited.color_adjust.brightness = (bright_pct / 100.0).clamp(-0.5, 0.5);
                        changed = true;
                        changed_continuous_key = Some("color_brightness");
                    }

                    ui.add_space(2.0);
                    let mut contrast_pct = edited.color_adjust.contrast * 100.0;
                    let ct_res = inspector_slider_row(
                        ui,
                        t.insp_contrast,
                        &mut contrast_pct,
                        50.0..=200.0,
                        0,
                        "%",
                    );
                    if ct_res.active {
                        active_continuous_key = Some("color_contrast");
                    }
                    if ct_res.changed {
                        edited.color_adjust.contrast = (contrast_pct / 100.0).clamp(0.5, 2.0);
                        changed = true;
                        changed_continuous_key = Some("color_contrast");
                    }

                    ui.add_space(2.0);
                    let mut sat_pct = edited.color_adjust.saturation * 100.0;
                    let st_res = inspector_slider_row(
                        ui,
                        t.insp_saturation,
                        &mut sat_pct,
                        0.0..=200.0,
                        0,
                        "%",
                    );
                    if st_res.active {
                        active_continuous_key = Some("color_saturation");
                    }
                    if st_res.changed {
                        edited.color_adjust.saturation = (sat_pct / 100.0).clamp(0.0, 2.0);
                        changed = true;
                        changed_continuous_key = Some("color_saturation");
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !edited.color_adjust.is_identity(),
                                Button::new(RichText::new(t.reset).size(11.0)),
                            )
                            .clicked()
                        {
                            edited.color_adjust = yuicut_core::ColorAdjust::default();
                            changed = true;
                            discrete_change = true;
                        }
                    });
                });

                inspector_card(ui, |ui| {
                    section_header(ui, Icon::Sparkles, t.insp_effect_card, ACCENT_PURPLE_LIGHT);
                    ui.add_space(6.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        if inspector_chip(ui, t.insp_blur_none, edited.blur_kind == BlurKind::None)
                            .clicked()
                        {
                            edited.blur_kind = BlurKind::None;
                            changed = true;
                            discrete_change = true;
                        }
                        if inspector_chip(ui, t.insp_blur_blur, edited.blur_kind == BlurKind::Blur)
                            .clicked()
                        {
                            edited.blur_kind = BlurKind::Blur;
                            if edited.blur_strength <= 0.01 {
                                edited.blur_strength = 0.35;
                            }
                            changed = true;
                            discrete_change = true;
                        }
                        if inspector_chip(
                            ui,
                            t.insp_blur_pixelate,
                            edited.blur_kind == BlurKind::Pixelate,
                        )
                        .clicked()
                        {
                            edited.blur_kind = BlurKind::Pixelate;
                            if edited.blur_strength <= 0.01 {
                                edited.blur_strength = 0.35;
                            }
                            changed = true;
                            discrete_change = true;
                        }
                    });

                    if edited.blur_kind != BlurKind::None {
                        ui.add_space(6.0);
                        let mut str_pct = edited.blur_strength * 100.0;
                        let str_res = inspector_slider_row(
                            ui,
                            t.insp_blur_strength,
                            &mut str_pct,
                            0.0..=100.0,
                            0,
                            "%",
                        );
                        if str_res.active {
                            active_continuous_key = Some("blur_strength");
                        }
                        if str_res.changed {
                            edited.blur_strength = (str_pct / 100.0).clamp(0.0, 1.0);
                            changed = true;
                            changed_continuous_key = Some("blur_strength");
                        }
                    }
                });
            }

            if prev_clip_info.is_some() || edited.transition_in.is_some() {
                show_transition_section(
                    ui,
                    t,
                    &edited,
                    prev_clip_info,
                    &mut pending_transition_edit,
                    &mut active_continuous_key,
                );
            }
            show_fade_section(
                ui,
                t,
                &mut edited,
                max_fade_secs,
                &mut changed,
                &mut discrete_change,
                &mut changed_continuous_key,
                &mut active_continuous_key,
            );
        }
        });
    });

    if let Some(target_us) = pending_kf_jump {
        app.stop_playback();
        app.jump_to_time(target_us);
    }

    if track_locked {
        app.sync_inspector_edit_session(clip_id, None);
    } else if let Some((new_tr, is_discrete, cont_key)) = pending_transition_edit {
        app.set_clip_transition_with_undo(clip_id, new_tr, is_discrete, cont_key);
    } else if changed {
        let audio_needs_restart = edited.volume != original.volume
            || edited.keyframes.volume != original.keyframes.volume
            || edited.fade_in_us != original.fade_in_us
            || edited.fade_out_us != original.fade_out_us
            || edited.duration_us != original.duration_us
            || (edited.speed - original.speed).abs() > 0.001
            || edited.audio_denoise != original.audio_denoise
            || edited.audio_normalize != original.audio_normalize;
        app.commit_inspector_edit(
            clip_id,
            edited,
            discrete_change,
            changed_continuous_key,
            audio_needs_restart,
        );
    } else {
        app.sync_inspector_edit_session(clip_id, active_continuous_key);
    }
}
