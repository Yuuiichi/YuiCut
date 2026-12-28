use crate::state::{HelpModalTab, YuiCutApp};
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_LIGHT, BG_CARD, BG_DARKEST, BG_PANEL, BORDER_SUBTLE, TEXT_MUTED,
    TEXT_ON_ACCENT, TEXT_PRIMARY,
};
use egui::{
    Align2, Button, Context, CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2, Window,
};

fn tab_pill(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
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
        Button::new(RichText::new(label).size(12.0).color(text_col).strong())
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(0.0, 26.0)),
    )
}

fn keycap(ui: &mut Ui, text: &str) {
    Frame::NONE
        .fill(BG_DARKEST)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .monospace()
                    .size(11.0)
                    .strong()
                    .color(ACCENT_PURPLE_LIGHT),
            );
        });
}

pub fn show_help_modal(app: &mut YuiCutApp, ctx: &Context) {
    if !app.help_modal_open {
        return;
    }

    let t = app.t();
    let mut is_open = app.help_modal_open;
    let mut close_clicked = false;

    Window::new(t.help_title)
        .id(egui::Id::new("yuicut_help_modal"))
        .open(&mut is_open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .fixed_size([520.0, 0.0])
        .frame(
            Frame::window(&ctx.style())
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(520.0);
            ui.spacing_mut().item_spacing.y = 10.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if tab_pill(
                    ui,
                    t.help_tab_shortcuts,
                    app.help_modal_tab == HelpModalTab::Shortcuts,
                )
                .clicked()
                {
                    app.help_modal_tab = HelpModalTab::Shortcuts;
                }
                if tab_pill(
                    ui,
                    t.help_tab_about,
                    app.help_modal_tab == HelpModalTab::About,
                )
                .clicked()
                {
                    app.help_modal_tab = HelpModalTab::About;
                }
            });

            Frame::NONE
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match app.help_modal_tab {
                        HelpModalTab::Shortcuts => {
                            let rows: [(&str, &str); 20] = [
                                (t.help_key_space, t.help_sc_play_pause),
                                ("J / K / L", t.help_sc_jkl),
                                (t.help_key_left_right, t.help_sc_step),
                                (t.help_key_shift_left_right, t.help_sc_step_10),
                                (t.help_key_up_down, t.help_sc_edit_points),
                                (t.help_key_home_end, t.help_sc_home_end),
                                ("S / Ctrl+B", t.help_sc_split),
                                ("Q", t.help_sc_trim_q),
                                ("W", t.help_sc_trim_w),
                                (t.help_key_del, t.help_sc_delete),
                                (t.help_key_shift_del, t.help_sc_ripple_delete),
                                ("Ctrl+Z / Ctrl+Y", t.help_sc_undo_redo),
                                ("Ctrl+C / V / D", t.help_sc_copy_paste),
                                ("Ctrl+Shift+C / V", t.help_sc_copy_paste_attrs),
                                ("I / O / Alt+X", t.help_sc_range),
                                ("M", t.help_sc_marker),
                                ("Ctrl+0", t.help_sc_zoom_fit),
                                ("Ctrl+S", t.help_sc_save),
                                ("Ctrl+,", t.help_sc_prefs),
                                ("F1", t.help_sc_help),
                            ];
                            egui::ScrollArea::vertical()
                                .id_salt("help_shortcuts_scroll")
                                .auto_shrink([false, true])
                                .max_height(
                                    (ctx.screen_rect().height() - 190.0).clamp(200.0, 480.0),
                                )
                                .show(ui, |ui| {
                                    egui::Grid::new("help_shortcuts_grid")
                                        .num_columns(2)
                                        .spacing([16.0, 6.0])
                                        .min_col_width(130.0)
                                        .show(ui, |ui| {
                                            for (keys, desc) in rows {
                                                keycap(ui, keys);
                                                ui.label(
                                                    RichText::new(desc)
                                                        .size(12.0)
                                                        .color(TEXT_PRIMARY),
                                                );
                                                ui.end_row();
                                            }
                                        });
                                });
                        }
                        HelpModalTab::About => {
                            ui.vertical_centered(|ui| {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("YuiCut")
                                        .strong()
                                        .size(22.0)
                                        .color(ACCENT_PURPLE_LIGHT),
                                );
                                ui.label(
                                    RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                        .monospace()
                                        .size(12.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(10.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(t.help_about_desc)
                                            .size(13.0)
                                            .color(TEXT_PRIMARY),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(t.help_about_license)
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.label(
                                    RichText::new(t.help_about_stack)
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(8.0);
                            });
                        }
                    }
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new(t.close)).clicked() {
                    close_clicked = true;
                }
            });
        });

    app.help_modal_open = is_open && !close_clicked;
}
