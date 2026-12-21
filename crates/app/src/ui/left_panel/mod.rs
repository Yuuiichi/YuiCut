mod inspector_tab;
mod media_tab;
mod titles_tab;

use crate::state::{LeftTab, YuiCutApp};
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_LIGHT, BG_DARKEST, BG_PANEL, TEXT_MUTED,
};
use crate::ui::icons::{filmora_tab_button, paint_icon, Icon};
use egui::{
    Color32, Context, CornerRadius, Frame, Margin, Rect, SidePanel, Stroke, Vec2,
};
pub fn show_left_panel(app: &mut YuiCutApp, ctx: &Context) {
    SidePanel::left("yuicut_left_panel")
        .resizable(true)
        .default_width(340.0)
        .min_width(270.0)
        .max_width(520.0)
        .frame(
            Frame::NONE
                .fill(BG_PANEL)
                .inner_margin(Margin::same(10)),
        )
        .show(ctx, |ui| {
            let t = app.t();
            let panel_rect = ui.max_rect();
            let hovered_files_count = ctx.input(|i| i.raw.hovered_files.len());
            let os_dragging_files = hovered_files_count > 0;
            let pointer_over_panel = ctx
                .input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()))
                .is_none_or(|p| panel_rect.contains(p));

            // Top Tabs with vector icons + filled active style
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if filmora_tab_button(
                    ui,
                    Icon::Folder,
                    t.tab_media,
                    app.left_tab == LeftTab::Media || os_dragging_files,
                    false,
                )
                .clicked()
                {
                    app.left_tab = LeftTab::Media;
                }
                if filmora_tab_button(
                    ui,
                    Icon::Type,
                    t.tab_titles,
                    app.left_tab == LeftTab::Titles && !os_dragging_files,
                    false,
                )
                .clicked()
                {
                    app.left_tab = LeftTab::Titles;
                }
                if filmora_tab_button(
                    ui,
                    Icon::SlidersHorizontal,
                    t.tab_inspector,
                    app.left_tab == LeftTab::Inspector && !os_dragging_files,
                    app.selected_clip_id.is_some(),
                )
                .clicked()
                {
                    app.left_tab = LeftTab::Inspector;
                }
            });
            ui.separator();

            match app.left_tab {
                LeftTab::Media => {
                    media_tab::show_media_tab(app, ui, ctx, hovered_files_count, pointer_over_panel)
                }
                LeftTab::Titles => titles_tab::show_titles_tab(app, ui),
                LeftTab::Inspector => inspector_tab::show_inspector_tab(app, ui),
            }

            if os_dragging_files && app.left_tab != LeftTab::Media {
                paint_os_drop_overlay(
                    ctx,
                    panel_rect.shrink(4.0),
                    hovered_files_count,
                    pointer_over_panel,
                    t,
                );
            }
        });
}

pub(super) fn paint_os_drop_overlay(
    ctx: &Context,
    zone_rect: Rect,
    hovered_files_count: usize,
    pointer_over_panel: bool,
    t: &'static crate::i18n::Strings,
) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("media_os_drop_overlay"),
    ));
    let fill_alpha = if pointer_over_panel { 52 } else { 24 };
    let border_col = if pointer_over_panel {
        ACCENT_PURPLE_LIGHT
    } else {
        ACCENT_PURPLE
    };
    let border_w = if pointer_over_panel { 2.5_f32 } else { 1.8_f32 };

    painter.rect_filled(
        zone_rect,
        CornerRadius::same(8),
        Color32::from_rgba_unmultiplied(142, 68, 236, fill_alpha),
    );
    painter.rect_stroke(
        zone_rect,
        CornerRadius::same(8),
        Stroke::new(border_w, border_col),
        egui::StrokeKind::Inside,
    );

    if zone_rect.height() >= 90.0 && zone_rect.width() >= 140.0 {
        let card_w = (zone_rect.width() - 28.0).clamp(130.0, 260.0);
        let card_h = 98.0_f32.min(zone_rect.height() - 16.0);
        let card_rect = Rect::from_center_size(zone_rect.center(), Vec2::new(card_w, card_h));
        painter.rect_filled(
            card_rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(BG_DARKEST.r(), BG_DARKEST.g(), BG_DARKEST.b(), 238),
        );
        painter.rect_stroke(
            card_rect,
            CornerRadius::same(10),
            Stroke::new(1.5_f32, border_col),
            egui::StrokeKind::Inside,
        );
        let icon_rect = Rect::from_center_size(
            egui::pos2(card_rect.center().x, card_rect.top() + 26.0),
            Vec2::splat(26.0),
        );
        paint_icon(&painter, icon_rect, Icon::Film, ACCENT_PURPLE_LIGHT);
        let title = t.fmt_drop_files(hovered_files_count);
        painter.text(
            egui::pos2(card_rect.center().x, card_rect.top() + 56.0),
            egui::Align2::CENTER_CENTER,
            title,
            egui::FontId::proportional(13.5),
            Color32::WHITE,
        );
        painter.text(
            egui::pos2(card_rect.center().x, card_rect.top() + 76.0),
            egui::Align2::CENTER_CENTER,
            t.drop_hint,
            egui::FontId::proportional(10.5),
            TEXT_MUTED,
        );
    }
}
