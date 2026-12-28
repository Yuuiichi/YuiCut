use crate::state::YuiCutApp;
use crate::theme::{BG_CARD, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY};
use crate::ui::icons::{icon_text_button, Icon};
use egui::{Button, CornerRadius, Frame, RichText, Stroke, Ui};
use yuicut_core::TextStyle;
pub(super) fn show_titles_tab(app: &mut YuiCutApp, ui: &mut Ui) {
    let t = app.t();
    egui::ScrollArea::vertical()
        .id_salt("titles_tab_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new(t.titles_header)
                    .strong()
                    .size(13.5),
            );
            ui.label(
                RichText::new(t.titles_desc)
                    .size(11.5)
                    .color(TEXT_MUTED),
            );
            ui.add_space(8.0);

            let presets = [
                (
                    t.titles_center_name,
                    t.titles_center_btn,
                    TextStyle::title_center(t.titles_center_default),
                ),
                (
                    t.titles_lower_name,
                    t.titles_lower_btn,
                    TextStyle::lower_third(t.titles_lower_default),
                ),
                (
                    t.titles_badge_name,
                    t.titles_badge_btn,
                    TextStyle::top_badge(t.titles_badge_default),
                ),
            ];

            for (name, btn_label, style) in presets {
                Frame::NONE
                    .fill(BG_CARD)
                    .corner_radius(CornerRadius::same(6))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_text_button(ui, Icon::Plus, btn_label, true, false, true)
                                .clicked()
                            {
                                app.add_text_preset(name, style.clone());
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(name).strong().size(13.0),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    });
                ui.add_space(6.0);
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            Frame::NONE
                .fill(BG_CARD)
                .corner_radius(CornerRadius::same(6))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(t.titles_whisper_section)
                            .strong()
                            .size(13.0)
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(6.0);

                    if app.is_whisper_running() {
                        let status_text = app
                            .whisper_status
                            .clone()
                            .unwrap_or_else(|| t.whisper_status_running.to_string());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(Button::new(t.cancel)).clicked() {
                                app.cancel_whisper_subtitles();
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spinner();
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(status_text)
                                                .size(12.0)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    } else {
                        let target_clip = app.find_default_whisper_clip_id();
                        let enabled = target_clip.is_some();
                        let resp = icon_text_button(
                            ui,
                            Icon::Sparkles,
                            t.titles_whisper_btn,
                            true,
                            false,
                            enabled,
                        )
                        .on_hover_text(t.titles_whisper_btn_tip);
                        if resp.clicked() {
                            if let Some(cid) = target_clip {
                                app.generate_subtitles_for_clip(cid);
                            }
                        }

                        if let Some(msg) = app.whisper_status.clone() {
                            ui.add_space(6.0);
                            let mut dismiss = false;
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("×").clicked() {
                                            dismiss = true;
                                        }
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(msg)
                                                            .size(11.0)
                                                            .color(TEXT_MUTED),
                                                    )
                                                    .wrap(),
                                                );
                                            },
                                        );
                                    },
                                );
                            });
                            if dismiss {
                                app.whisper_status = None;
                            }
                        }
                    }
                });
        });
}
