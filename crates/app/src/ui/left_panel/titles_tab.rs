use crate::state::YuiCutApp;
use crate::theme::{BG_CARD, BORDER_SUBTLE, TEXT_MUTED};
use crate::ui::icons::{icon_text_button, Icon};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use yuicut_core::TextStyle;
pub(super) fn show_titles_tab(app: &mut YuiCutApp, ui: &mut Ui) {
    let t = app.t();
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
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(name).strong().size(13.0));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_text_button(ui, Icon::Plus, btn_label, true, false, true).clicked()
                        {
                            app.add_text_preset(name, style.clone());
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }
}
