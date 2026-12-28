use super::geometry::{MAX_ZOOM, MIN_ZOOM};
use crate::state::YuiCutApp;
use crate::theme::*;
use crate::ui::icons::{icon_button, icon_text_button, paint_icon, Icon};
use egui::{Button, Color32, CornerRadius, RichText, Sense, Slider, Stroke, Vec2};
use yuicut_core::*;

pub(super) fn show_timeline_toolbar(app: &mut YuiCutApp, ui: &mut egui::Ui) {
            let t = app.t();
            ui.horizontal(|ui| {
                let avail_w = ui.available_width();
                let zoom_group_w = 212.0_f32.min((avail_w * 0.4).max(160.0));
                let left_w = (avail_w - zoom_group_w - 8.0).max(120.0);
                let tool_btn_sz = Vec2::new(28.0, 26.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 28.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt("tl_toolbar_scroll")
                            .auto_shrink([false, true])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if icon_text_button(
                                        ui,
                                        Icon::Scissors,
                                        t.tl_split_btn,
                                        true,
                                        false,
                                        false,
                                    )
                                    .on_hover_text(t.tl_split_tip)
                                    .clicked()
                                    {
                                        app.split_at_playhead();
                                    }

                                    if icon_text_button(
                                        ui,
                                        Icon::Trash,
                                        t.tl_delete_btn,
                                        app.selected_clip_id.is_some(),
                                        false,
                                        false,
                                    )
                                    .on_hover_text(t.tl_delete_tip)
                                    .clicked()
                                    {
                                        app.delete_selected_clip();
                                    }

                                    if icon_text_button(
                                        ui,
                                        Icon::TypePlus,
                                        t.tl_text_btn,
                                        true,
                                        false,
                                        false,
                                    )
                                    .on_hover_text(t.tl_text_tip)
                                    .clicked()
                                    {
                                        app.add_text_preset(
                                            t.titles_center_name,
                                            TextStyle::title_center(t.titles_center_default),
                                        );
                                    }

                                    ui.separator();

                                    if icon_text_button(
                                        ui,
                                        Icon::Magnet,
                                        if app.snap_enabled {
                                            t.tl_snap_on
                                        } else {
                                            t.tl_snap_off
                                        },
                                        true,
                                        app.snap_enabled,
                                        false,
                                    )
                                    .on_hover_text(t.tl_snap_tip)
                                    .clicked()
                                    {
                                        app.snap_enabled = !app.snap_enabled;
                                    }

                                    if icon_text_button(
                                        ui,
                                        Icon::Ripple,
                                        if app.auto_close_gaps {
                                            t.tl_ripple_on
                                        } else {
                                            t.tl_ripple_off
                                        },
                                        true,
                                        app.auto_close_gaps,
                                        false,
                                    )
                                    .on_hover_text(t.tl_ripple_tip)
                                    .clicked()
                                    {
                                        app.auto_close_gaps = !app.auto_close_gaps;
                                    }

                                    if icon_text_button(
                                        ui,
                                        Icon::Blend,
                                        if app.auto_crossfade {
                                            t.tl_auto_crossfade_on
                                        } else {
                                            t.tl_auto_crossfade_off
                                        },
                                        true,
                                        app.auto_crossfade,
                                        false,
                                    )
                                    .on_hover_text(t.tl_auto_crossfade_tip)
                                    .clicked()
                                    {
                                        app.auto_crossfade = !app.auto_crossfade;
                                    }

                                    if icon_button(
                                        ui,
                                        Icon::Undo,
                                        tool_btn_sz,
                                        14.5,
                                        app.history.can_undo(),
                                        false,
                                        t.tl_undo_tip,
                                    )
                                    .clicked()
                                    {
                                        app.undo();
                                    }
                                    if icon_button(
                                        ui,
                                        Icon::Redo,
                                        tool_btn_sz,
                                        14.5,
                                        app.history.can_redo(),
                                        false,
                                        t.tl_redo_tip,
                                    )
                                    .clicked()
                                    {
                                        app.redo();
                                    }

                                    if icon_button(
                                        ui,
                                        Icon::Flag,
                                        tool_btn_sz,
                                        14.0,
                                        true,
                                        false,
                                        t.tl_add_marker_tip,
                                    )
                                    .clicked()
                                    {
                                        app.add_marker_at_playhead();
                                    }

                                    if app.project.range_in_us.is_some()
                                        || app.project.range_out_us.is_some()
                                    {
                                        ui.separator();
                                        let range_tip = match app.project.resolved_export_range() {
                                            Some((rin, rout)) => t.fmt_range_tooltip(
                                                &format_timecode(rin, app.project.fps),
                                                &format_timecode(rout, app.project.fps),
                                            ),
                                            None => t.tl_clear_range_tip.to_string(),
                                        };
                                        if ui
                                            .add(
                                                Button::new(
                                                    RichText::new(t.tl_clear_range_btn)
                                                        .size(11.0)
                                                        .color(ACCENT_PURPLE_LIGHT),
                                                )
                                                .fill(Color32::from_rgba_unmultiplied(
                                                    142, 68, 236, 40,
                                                ))
                                                .stroke(Stroke::new(1.0_f32, ACCENT_PURPLE))
                                                .corner_radius(CornerRadius::same(5)),
                                            )
                                            .on_hover_text(range_tip)
                                            .clicked()
                                        {
                                            app.clear_export_range();
                                        }
                                    }
                                });
                            });
                    },
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().slider_width = 100.0;
                    if icon_button(
                        ui,
                        Icon::Maximize,
                        Vec2::new(24.0, 22.0),
                        13.0,
                        true,
                        false,
                        t.tl_zoom_fit_tip,
                    )
                    .clicked()
                    {
                        app.fit_timeline_to_project();
                    }
                    ui.add(
                        Slider::new(&mut app.zoom_px_per_sec, MIN_ZOOM..=MAX_ZOOM)
                            .logarithmic(true)
                            .show_value(false),
                    );
                    ui.label(RichText::new(t.tl_zoom).size(11.5).color(TEXT_MUTED));
                    let (zr, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                    paint_icon(ui.painter(), zr, Icon::ZoomIn, TEXT_MUTED);
                });
            });

}
