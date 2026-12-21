use super::paint_os_drop_overlay;
use crate::state::{MediaDateSort, MediaMarqueeState, MediaTypeFilter, YuiCutApp};
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_HOVER, ACCENT_PURPLE_LIGHT, BG_CARD, BG_DARKEST, BG_PANEL,
    BORDER_SUBTLE, SUCCESS, TEXT_MUTED, TEXT_ON_ACCENT, TEXT_PRIMARY,
};
use crate::ui::icons::{
    filter_chip_button, icon_text_button, icon_text_trailing_button, paint_icon, Icon,
};
use egui::{
    Button, Color32, Context, CornerRadius, Frame, Margin, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};
use yuicut_core::{format_timecode, format_unix_date_short, MediaKind};
fn format_duration_short(duration_us: yuicut_core::TimeUs) -> String {
    let total_secs = (duration_us.max(0) / 1_000_000) as u64;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

fn marquee_selected_ids(
    base_selection: &[uuid::Uuid],
    marquee_content_rect: Rect,
    cards: &[(uuid::Uuid, Rect, Rect)],
) -> Vec<uuid::Uuid> {
    let mut result = base_selection.to_vec();
    for (id, _, content_rect) in cards {
        if marquee_content_rect.intersects(*content_rect) && !result.contains(id) {
            result.push(*id);
        }
    }
    result
}

fn open_import_media_dialog(app: &mut YuiCutApp, ctx: &Context) {
    if let Some(files) = rfd::FileDialog::new()
        .add_filter(
            "Multimedia",
            &[
                "mp4", "mkv", "mov", "avi", "webm", "mp3", "wav", "flac", "ogg", "png", "jpg",
                "jpeg",
            ],
        )
        .pick_files()
    {
        app.import_paths(ctx, files);
    }
}

pub(super) fn show_media_tab(
    app: &mut YuiCutApp,
    ui: &mut Ui,
    ctx: &Context,
    hovered_files_count: usize,
    pointer_over_panel: bool,
) {
    let os_dragging_files = hovered_files_count > 0;
    let filter_active = app.media_date_sort != MediaDateSort::None
        || app.media_type_filter != MediaTypeFilter::All
        || !app.media_search_query.trim().is_empty();

    let t = app.t();
    ui.horizontal(|ui| {
        if icon_text_button(ui, Icon::Plus, t.import_files_btn, true, false, true)
            .on_hover_text(t.import_files_tip)
            .clicked()
        {
            open_import_media_dialog(app, ctx);
        }

        let trailing = match app.media_date_sort {
            MediaDateSort::DateAsc => Some(Icon::ArrowUp),
            MediaDateSort::DateDesc => Some(Icon::ArrowDown),
            MediaDateSort::None => None,
        };
        let has_dot = app.media_date_sort == MediaDateSort::None && filter_active;
        let highlighted = app.media_filter_open || filter_active;
        if icon_text_trailing_button(ui, Icon::Filter, t.filter_btn, trailing, has_dot, highlighted)
            .on_hover_text(t.filter_btn_tip)
            .clicked()
        {
            app.media_filter_open = !app.media_filter_open;
        }
    });

    if app.media_filter_open {
        ui.add_space(4.0);
        Frame::NONE
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(6))
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 5.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new(t.filter_sort_label).size(11.5).color(TEXT_MUTED));
                    let sort_opts = [
                        (MediaDateSort::None, t.filter_sort_none, None, t.filter_sort_none),
                        (
                            MediaDateSort::DateAsc,
                            t.filter_sort_oldest,
                            Some(Icon::ArrowUp),
                            t.filter_sort_oldest,
                        ),
                        (
                            MediaDateSort::DateDesc,
                            t.filter_sort_newest,
                            Some(Icon::ArrowDown),
                            t.filter_sort_newest,
                        ),
                    ];
                    for (mode, label, icon, tip) in sort_opts {
                        if filter_chip_button(ui, label, icon, app.media_date_sort == mode)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            app.media_date_sort = mode;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label(RichText::new(t.filter_type_label).size(11.5).color(TEXT_MUTED));
                    let type_opts = [
                        (MediaTypeFilter::All, t.filter_type_all),
                        (MediaTypeFilter::Video, t.filter_type_video),
                        (MediaTypeFilter::Audio, t.filter_type_audio),
                        (MediaTypeFilter::Image, t.filter_type_image),
                    ];
                    for (kind, label) in type_opts {
                        let active = app.media_type_filter == kind;
                        let btn = Button::new(
                            RichText::new(label)
                                .size(11.5)
                                .color(if active { TEXT_ON_ACCENT } else { TEXT_PRIMARY }),
                        )
                        .fill(if active { ACCENT_PURPLE } else { BG_PANEL })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if active { ACCENT_PURPLE } else { BORDER_SUBTLE },
                        ));
                        if ui.add(btn).clicked() {
                            app.media_type_filter = kind;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.media_search_query)
                            .desired_width(if filter_active { 175.0 } else { ui.available_width() })
                            .hint_text(t.filter_search_hint),
                    );
                    if filter_active && ui.small_button(t.clear_filters).clicked() {
                        app.media_date_sort = MediaDateSort::None;
                        app.media_type_filter = MediaTypeFilter::All;
                        app.media_search_query.clear();
                    }
                });
            });
    }

    let query = app.media_search_query.trim().to_lowercase();
    let mut visible_indices: Vec<usize> = app
        .project
        .assets
        .iter()
        .enumerate()
        .filter(|(_, asset)| match app.media_type_filter {
            MediaTypeFilter::All => true,
            MediaTypeFilter::Video => asset.kind == MediaKind::Video,
            MediaTypeFilter::Audio => asset.kind == MediaKind::Audio,
            MediaTypeFilter::Image => asset.kind == MediaKind::Image,
        })
        .filter(|(_, asset)| {
            if query.is_empty() {
                true
            } else if asset.name.is_ascii() && query.is_ascii() {
                let qb = query.as_bytes();
                asset
                    .name
                    .as_bytes()
                    .windows(qb.len())
                    .any(|w| w.eq_ignore_ascii_case(qb))
            } else {
                asset.name.to_lowercase().contains(&query)
            }
        })
        .map(|(i, _)| i)
        .collect();

    let cmp_name_ci = |a: &str, b: &str| -> std::cmp::Ordering {
        for (ca, cb) in a.chars().zip(b.chars()) {
            for (la, lb) in ca.to_lowercase().zip(cb.to_lowercase()) {
                let ord = la.cmp(&lb);
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
        a.len().cmp(&b.len())
    };

    match app.media_date_sort {
        MediaDateSort::None => {}
        MediaDateSort::DateAsc => {
            visible_indices.sort_by(|&ia, &ib| {
                let a = &app.project.assets[ia];
                let b = &app.project.assets[ib];
                a.modified_at_secs
                    .unwrap_or(0)
                    .cmp(&b.modified_at_secs.unwrap_or(0))
                    .then_with(|| cmp_name_ci(&a.name, &b.name))
            });
        }
        MediaDateSort::DateDesc => {
            visible_indices.sort_by(|&ia, &ib| {
                let a = &app.project.assets[ia];
                let b = &app.project.assets[ib];
                b.modified_at_secs
                    .unwrap_or(0)
                    .cmp(&a.modified_at_secs.unwrap_or(0))
                    .then_with(|| cmp_name_ci(&a.name, &b.name))
            });
        }
    }

    if !app.selected_media_ids.is_empty() {
        app.selected_media_ids
            .retain(|id| app.project.assets.iter().any(|a| a.id == *id));
    }

    let in_timeline_ids: std::collections::HashSet<_> = app
        .project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter_map(|c| c.asset_id())
        .collect();

    let total_count = app.project.assets.len();
    let missing_count = app
        .project
        .assets
        .iter()
        .filter(|a| app.is_asset_missing(a.id))
        .count();
    let count_text = t.fmt_clips_count(visible_indices.len(), total_count, app.selected_media_ids.len());
    ui.horizontal(|ui| {
        ui.label(RichText::new(count_text).size(11.5).color(TEXT_MUTED));
        if app.pending_imports > 0 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(142, 68, 236, 42))
                    .stroke(Stroke::new(1.0_f32, ACCENT_PURPLE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(6, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(t.fmt_loading(app.pending_imports))
                                .size(10.5)
                                .color(ACCENT_PURPLE_LIGHT)
                                .strong(),
                        );
                    });
            });
        }
    });
    if missing_count > 0 {
        ui.add_space(4.0);
        Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(239, 83, 80, 26))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(239, 83, 80)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(t.fmt_missing_banner(missing_count))
                    .size(10.8)
                    .color(Color32::from_rgb(255, 160, 160))
                    .strong(),
                );
            });
    }
    ui.add_space(4.0);

    let media_zone_rect = ui.available_rect_before_wrap();

    if total_count == 0 {
        if app.pending_imports > 0 {
            Frame::NONE
                .fill(BG_CARD)
                .corner_radius(CornerRadius::same(8))
                .stroke(Stroke::new(1.0_f32, ACCENT_PURPLE))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        ui.spinner();
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "Cargando {} archivo(s)...",
                                app.pending_imports
                            ))
                            .strong()
                            .color(ACCENT_PURPLE_LIGHT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Procesando metadatos y miniaturas en paralelo.")
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(8.0);
                    });
                });
        } else {
            let frame_resp = Frame::NONE
                .fill(BG_CARD)
                .corner_radius(CornerRadius::same(8))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(6.0);
                        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                        paint_icon(ui.painter(), icon_rect, Icon::Film, ACCENT_PURPLE_LIGHT);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(t.media_drop_title)
                                .strong()
                                .color(ACCENT_PURPLE_LIGHT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t.media_drop_sub)
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(6.0);
                    });
                });
            let click_resp = ui
                .interact(
                    frame_resp.response.rect,
                    ui.make_persistent_id("empty_media_drop_zone"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Haz clic para importar videos, audio o imágenes");
            if click_resp.hovered() && !os_dragging_files {
                ui.painter().rect_stroke(
                    frame_resp.response.rect,
                    CornerRadius::same(8),
                    Stroke::new(1.5_f32, ACCENT_PURPLE_HOVER),
                    egui::StrokeKind::Inside,
                );
            }
            if click_resp.clicked() {
                open_import_media_dialog(app, ctx);
            }
        }
        if os_dragging_files {
            paint_os_drop_overlay(ctx, media_zone_rect, hovered_files_count, pointer_over_panel, t);
        }
        return;
    }

    if visible_indices.is_empty() {
        Frame::NONE
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(8))
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(t.media_no_match)
                            .size(12.5)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(6.0);
                    if ui.button(t.clear_filters).clicked() {
                        app.media_date_sort = MediaDateSort::None;
                        app.media_type_filter = MediaTypeFilter::All;
                        app.media_search_query.clear();
                    }
                });
            });
        if os_dragging_files {
            paint_os_drop_overlay(ctx, media_zone_rect, hovered_files_count, pointer_over_panel, t);
        }
        return;
    }

    let fps = app.project.fps;
    let list_viewport = ui.available_rect_before_wrap();
    let (primary_pressed, primary_down, latest_pos, ctrl, shift) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.latest_pos(),
            i.modifiers.ctrl,
            i.modifiers.shift,
        )
    });

    let mut card_rects: Vec<(uuid::Uuid, Rect, Rect)> = Vec::with_capacity(visible_indices.len());
    let mut pending_delete: Option<Vec<uuid::Uuid>> = None;
    let mut pending_append: Option<uuid::Uuid> = None;
    let mut pending_relink: Option<uuid::Uuid> = None;
    let mut pending_proxy: Option<uuid::Uuid> = None;

    let scroll_out = ScrollArea::vertical()
        .id_salt("media_list_scroll")
        .drag_to_scroll(false)
        .show(ui, |ui| {
            let content_origin = ui.cursor().min;
            const GRID_GAP: f32 = 8.0;
            let avail_w = (ui.available_width() - 10.0).max(160.0);
            let cols = ((avail_w + GRID_GAP) / 146.0).floor().clamp(2.0, 4.0) as usize;
            let tile_size =
                ((avail_w - GRID_GAP * (cols.saturating_sub(1) as f32)) / cols as f32)
                    .clamp(112.0, 178.0);
            let inner_pad = 6.0_f32;
            let inner_side = (tile_size - inner_pad * 2.0).max(90.0);
            let thumb_h = (inner_side * 0.56).round();

            for (row_idx, chunk) in visible_indices.chunks(cols).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GRID_GAP;
                    for (col_idx, &asset_idx) in chunk.iter().enumerate() {
                        let idx = row_idx * cols + col_idx;
                        let asset = &app.project.assets[asset_idx];
                        let is_selected = app.selected_media_ids.contains(&asset.id);
                        let is_dragging_this = app.dragging_asset_id == Some(asset.id);
                        let in_timeline = in_timeline_ids.contains(&asset.id);
                        let is_missing = app.is_asset_missing(asset.id);

                        let fill_col = if is_selected {
                            Color32::from_rgb(44, 58, 92)
                        } else if is_missing {
                            Color32::from_rgb(54, 24, 28)
                        } else {
                            BG_CARD
                        };
                        let stroke_col = if is_dragging_this {
                            ACCENT_PURPLE_HOVER
                        } else if is_missing {
                            Color32::from_rgb(239, 83, 80)
                        } else if is_selected {
                            Color32::from_rgb(88, 166, 255)
                        } else {
                            BORDER_SUBTLE
                        };
                        let stroke_w = if is_selected || is_dragging_this || is_missing {
                            1.5_f32
                        } else {
                            1.0_f32
                        };

                        let dur_label = format_duration_short(asset.duration_us);
                        let res_label = match asset.kind {
                            MediaKind::Audio => "Audio".to_string(),
                            _ => format!("{}x{}", asset.width, asset.height),
                        };
                        let date_label = asset
                            .modified_at_secs
                            .map(format_unix_date_short)
                            .unwrap_or_else(|| "—".to_string());

                        let frame_resp = Frame::NONE
                            .fill(fill_col)
                            .corner_radius(CornerRadius::same(7))
                            .stroke(Stroke::new(stroke_w, stroke_col))
                            .inner_margin(Margin::same(inner_pad as i8))
                            .show(ui, |ui| {
                                ui.set_min_size(Vec2::splat(inner_side));
                                ui.set_max_size(Vec2::splat(inner_side));
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;

                                    // Top preview thumbnail area
                                    let (thumb_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(inner_side, thumb_h),
                                        Sense::hover(),
                                    );
                                    let p = ui.painter();
                                    p.rect_filled(thumb_rect, CornerRadius::same(5), BG_DARKEST);

                                    if let Some(tex) = app.thumb_textures.get(&asset.id) {
                                        let tex_sz = tex.size_vec2();
                                        let tw = tex_sz.x.max(1.0);
                                        let th = tex_sz.y.max(1.0);
                                        let scale = (thumb_rect.width() / tw)
                                            .min(thumb_rect.height() / th);
                                        let fit_rect = Rect::from_center_size(
                                            thumb_rect.center(),
                                            Vec2::new(tw * scale, th * scale),
                                        );
                                        p.image(
                                            tex.id(),
                                            fit_rect,
                                            Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        let media_icon = match asset.kind {
                                            MediaKind::Audio => Icon::Music,
                                            MediaKind::Image => Icon::Image,
                                            MediaKind::Video => Icon::Film,
                                        };
                                        let icon_rect =
                                            Rect::from_center_size(thumb_rect.center(), Vec2::splat(24.0));
                                        paint_icon(p, icon_rect, media_icon, TEXT_MUTED);
                                    }

                                    // Bottom-right duration badge
                                    let dur_galley = p.layout_no_wrap(
                                        dur_label.clone(),
                                        egui::FontId::monospace(9.5),
                                        Color32::WHITE,
                                    );
                                    let pill_sz = dur_galley.size() + Vec2::new(8.0, 4.0);
                                    let pill_rect = Rect::from_min_size(
                                        egui::pos2(
                                            thumb_rect.right() - pill_sz.x - 4.0,
                                            thumb_rect.bottom() - pill_sz.y - 4.0,
                                        ),
                                        pill_sz,
                                    );
                                    p.rect_filled(
                                        pill_rect,
                                        CornerRadius::same(3),
                                        Color32::from_rgba_unmultiplied(10, 12, 16, 215),
                                    );
                                    p.galley(
                                        pill_rect.min + Vec2::new(4.0, 2.0),
                                        dur_galley,
                                        Color32::WHITE,
                                    );

                                    // Bottom-left proxy badge for Video assets
                                    if asset.kind == MediaKind::Video {
                                        let is_generating = app.proxy_generating.contains(&asset.id);
                                        let has_proxy = app
                                            .proxy_paths
                                            .get(&asset.id)
                                            .is_some_and(|p| p.is_file());
                                        if is_generating || has_proxy {
                                            let (badge_text, badge_bg) = if is_generating {
                                                (
                                                    t.media_proxy_generating_badge,
                                                    Color32::from_rgba_unmultiplied(180, 120, 24, 215),
                                                )
                                            } else if app.prefs.use_proxies {
                                                (
                                                    t.media_proxy_badge,
                                                    Color32::from_rgba_unmultiplied(20, 148, 136, 220),
                                                )
                                            } else {
                                                (
                                                    t.media_proxy_badge,
                                                    Color32::from_rgba_unmultiplied(70, 76, 90, 200),
                                                )
                                            };
                                            let px_galley = p.layout_no_wrap(
                                                badge_text.to_string(),
                                                egui::FontId::proportional(9.0),
                                                Color32::WHITE,
                                            );
                                            let px_sz = px_galley.size() + Vec2::new(7.0, 3.0);
                                            let px_rect = Rect::from_min_size(
                                                egui::pos2(
                                                    thumb_rect.left() + 4.0,
                                                    thumb_rect.bottom() - px_sz.y - 4.0,
                                                ),
                                                px_sz,
                                            );
                                            p.rect_filled(px_rect, CornerRadius::same(3), badge_bg);
                                            p.galley(
                                                px_rect.min + Vec2::new(3.5, 1.5),
                                                px_galley,
                                                Color32::WHITE,
                                            );
                                        }
                                    }

                                    // Top-left missing badge
                                    if is_missing {
                                        let badge_rect = Rect::from_min_size(
                                            egui::pos2(thumb_rect.left() + 4.0, thumb_rect.top() + 4.0),
                                            Vec2::new(50.0, 15.0),
                                        );
                                        p.rect_filled(
                                            badge_rect,
                                            CornerRadius::same(3),
                                            Color32::from_rgb(198, 40, 40),
                                        );
                                        p.text(
                                            badge_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            t.media_missing_badge,
                                            egui::FontId::proportional(9.5),
                                            Color32::WHITE,
                                        );
                                    }

                                    // Top-right green checkmark badge if clip is in timeline
                                    if in_timeline {
                                        let center = egui::pos2(
                                            thumb_rect.right() - 10.0,
                                            thumb_rect.top() + 10.0,
                                        );
                                        p.circle_filled(center, 7.5, SUCCESS);
                                        p.circle_stroke(center, 7.5, Stroke::new(1.2_f32, BG_DARKEST));
                                        let chk_rect = Rect::from_center_size(center, Vec2::splat(9.5));
                                        paint_icon(p, chk_rect, Icon::Check, Color32::WHITE);
                                    }

                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&asset.name)
                                                .strong()
                                                .size(11.5)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .truncate(),
                                    );
                                    if is_missing {
                                        if ui
                                            .add_sized(
                                                Vec2::new(inner_side, 20.0),
                                                Button::new(
                                                    RichText::new(t.media_relocate_btn)
                                                        .size(10.0)
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(Color32::from_rgb(185, 52, 52))
                                                .corner_radius(CornerRadius::same(4)),
                                            )
                                            .clicked()
                                        {
                                            pending_relink = Some(asset.id);
                                        }
                                    } else {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&res_label).size(10.0).color(TEXT_MUTED),
                                            )
                                            .truncate(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&date_label).size(10.0).color(TEXT_MUTED),
                                            )
                                            .truncate(),
                                        );
                                    }
                                });
                            });

                        let card_rect = frame_resp.response.rect;
                        let content_rect = card_rect.translate(-content_origin.to_vec2());
                        card_rects.push((asset.id, card_rect, content_rect));

                        let tip = format!(
                            "{}\n{} · {} · {}{}",
                            asset.name,
                            res_label,
                            format_timecode(asset.duration_us, fps),
                            date_label,
                            if in_timeline {
                                t.media_in_timeline_tip
                            } else {
                                t.media_default_tip
                            }
                        );
                        let card_resp = ui
                            .interact(
                                card_rect,
                                ui.make_persistent_id(("media_card_item", asset.id)),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_text(tip);

                        if card_resp.double_clicked() {
                            pending_append = Some(asset.id);
                            app.dragging_asset_id = None;
                        }

                        if card_resp.clicked() {
                            app.selected_clip_id = None;
                            app.selected_clip_ids.clear();
                            if ctrl {
                                if let Some(pos) =
                                    app.selected_media_ids.iter().position(|id| *id == asset.id)
                                {
                                    app.selected_media_ids.remove(pos);
                                } else {
                                    app.selected_media_ids.push(asset.id);
                                }
                                app.media_last_selected_id = Some(asset.id);
                            } else if shift {
                                if let Some(anchor_id) = app.media_last_selected_id {
                                    if let Some(anchor_idx) = visible_indices
                                        .iter()
                                        .position(|&ai| app.project.assets[ai].id == anchor_id)
                                    {
                                        let (lo, hi) = if anchor_idx <= idx {
                                            (anchor_idx, idx)
                                        } else {
                                            (idx, anchor_idx)
                                        };
                                        app.selected_media_ids = visible_indices[lo..=hi]
                                            .iter()
                                            .map(|&ai| app.project.assets[ai].id)
                                            .collect();
                                    } else {
                                        app.selected_media_ids = vec![asset.id];
                                        app.media_last_selected_id = Some(asset.id);
                                    }
                                } else {
                                    app.selected_media_ids = vec![asset.id];
                                    app.media_last_selected_id = Some(asset.id);
                                }
                            } else {
                                app.selected_media_ids = vec![asset.id];
                                app.media_last_selected_id = Some(asset.id);
                            }
                        }

                        if card_resp.drag_started() && !shift && app.media_marquee.is_none() {
                            app.dragging_asset_id = Some(asset.id);
                        }

                        card_resp.context_menu(|ui| {
                            if is_missing && ui.button(t.media_relocate_btn).clicked() {
                                pending_relink = Some(asset.id);
                                ui.close_menu();
                            }
                            if !is_missing
                                && asset.kind == MediaKind::Video
                                && !app.proxy_generating.contains(&asset.id)
                                && !app
                                    .proxy_paths
                                    .get(&asset.id)
                                    .is_some_and(|p| p.is_file())
                                && ui.button(t.media_generate_proxy).clicked()
                            {
                                pending_proxy = Some(asset.id);
                                ui.close_menu();
                            }
                            if is_selected && app.selected_media_ids.len() > 1 {
                                let count = app.selected_media_ids.len();
                                if ui
                                    .button(t.fmt_delete_selected_media(count))
                                    .clicked()
                                {
                                    pending_delete = Some(app.selected_media_ids.clone());
                                    ui.close_menu();
                                }
                            } else if ui.button(t.media_delete_one).clicked() {
                                pending_delete = Some(vec![asset.id]);
                                ui.close_menu();
                            }
                        });
                    }
                });

                ui.add_space(GRID_GAP);
            }

            let rem_h = ui.available_height().max(96.0);
            ui.allocate_space(egui::vec2(ui.available_width(), rem_h));
            content_origin
        });

    let content_origin = scroll_out.inner;

    // Windows-style translucent blue marquee multi-selection in content coordinates
    // with automatic top/bottom edge scrolling so off-screen items stay selected.
    if primary_pressed && app.dragging_asset_id.is_none() && !os_dragging_files {
        if let Some(pos) = latest_pos {
            if list_viewport.contains(pos) {
                let hit_card = card_rects.iter().any(|(_, r, _)| r.contains(pos));
                if !hit_card || shift {
                    let start_content =
                        egui::pos2(pos.x - content_origin.x, pos.y - content_origin.y);
                    let base_selection = if ctrl || shift {
                        app.selected_media_ids.clone()
                    } else {
                        app.selected_media_ids.clear();
                        Vec::new()
                    };
                    app.media_marquee = Some(MediaMarqueeState {
                        start_content,
                        base_selection,
                    });
                    app.selected_clip_id = None;
                }
            }
        }
    }

    if primary_down && !os_dragging_files {
        if let Some(marquee) = app.media_marquee.clone() {
            if let Some(cur) = latest_pos {
                const EDGE_ZONE: f32 = 36.0;
                let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
                let scroll_delta_y = if cur.y < list_viewport.top() + EDGE_ZONE {
                    let intensity =
                        ((list_viewport.top() + EDGE_ZONE - cur.y) / EDGE_ZONE).clamp(0.0, 2.5);
                    -intensity * 420.0 * dt
                } else if cur.y > list_viewport.bottom() - EDGE_ZONE {
                    let intensity = ((cur.y - (list_viewport.bottom() - EDGE_ZONE)) / EDGE_ZONE)
                        .clamp(0.0, 2.5);
                    intensity * 420.0 * dt
                } else {
                    0.0
                };
                if scroll_delta_y.abs() > 0.001 {
                    let max_scroll =
                        (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
                    let mut scroll_state = scroll_out.state;
                    let next_y = (scroll_state.offset.y + scroll_delta_y).clamp(0.0, max_scroll);
                    if (next_y - scroll_state.offset.y).abs() > 0.01 {
                        scroll_state.offset.y = next_y;
                        scroll_state.store(ctx, scroll_out.id);
                        ctx.request_repaint();
                    }
                }

                let clamped = egui::pos2(
                    cur.x.clamp(list_viewport.left(), list_viewport.right()),
                    cur.y.clamp(list_viewport.top(), list_viewport.bottom()),
                );
                let cur_content = egui::pos2(
                    clamped.x - content_origin.x,
                    clamped.y - content_origin.y,
                );
                let marquee_content_rect = Rect::from_two_pos(marquee.start_content, cur_content);
                let marquee_screen_rect = marquee_content_rect
                    .translate(content_origin.to_vec2())
                    .intersect(list_viewport);

                let sel_painter = ctx
                    .layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("media_marquee_box"),
                    ))
                    .with_clip_rect(list_viewport);
                sel_painter.rect_filled(
                    marquee_screen_rect,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(51, 153, 255, 60),
                );
                sel_painter.rect_stroke(
                    marquee_screen_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.5_f32, Color32::from_rgb(51, 153, 255)),
                    egui::StrokeKind::Inside,
                );

                app.selected_media_ids = marquee_selected_ids(
                    &marquee.base_selection,
                    marquee_content_rect,
                    &card_rects,
                );
                if !app.selected_media_ids.is_empty() {
                    app.selected_clip_id = None;
                }
            }
        }
    } else {
        app.media_marquee = None;
    }

    if os_dragging_files {
        paint_os_drop_overlay(ctx, media_zone_rect, hovered_files_count, pointer_over_panel, t);
    }

    if let Some(drag_id) = app.dragging_asset_id {
        if primary_down {
            if let (Some(pos), Some(asset)) = (latest_pos, app.project.find_asset(drag_id)) {
                let ghost_painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::new("media_drag_ghost"),
                ));
                let media_icon = match asset.kind {
                    MediaKind::Audio => Icon::Music,
                    MediaKind::Image => Icon::Image,
                    MediaKind::Video => Icon::Film,
                };
                let text = format!(
                    "{} ({})",
                    asset.name,
                    format_timecode(asset.duration_us, fps)
                );
                let galley = ghost_painter.layout_no_wrap(
                    text,
                    egui::FontId::proportional(12.0),
                    TEXT_PRIMARY,
                );
                let icon_w = 14.0;
                let pill_size = galley.size() + egui::vec2(icon_w + 24.0, 10.0);
                let pill_rect =
                    egui::Rect::from_min_size(pos + egui::vec2(14.0, 14.0), pill_size);
                ghost_painter.rect_filled(pill_rect, CornerRadius::same(6), BG_DARKEST);
                ghost_painter.rect_stroke(
                    pill_rect,
                    CornerRadius::same(6),
                    Stroke::new(1.5_f32, ACCENT_PURPLE_LIGHT),
                    egui::StrokeKind::Inside,
                );
                let icon_rect = egui::Rect::from_center_size(
                    egui::pos2(pill_rect.left() + 15.0, pill_rect.center().y),
                    Vec2::splat(icon_w),
                );
                paint_icon(&ghost_painter, icon_rect, media_icon, ACCENT_PURPLE_LIGHT);
                ghost_painter.galley(
                    pill_rect.min + egui::vec2(icon_w + 14.0, 5.0),
                    galley,
                    TEXT_PRIMARY,
                );
            }
        }
    }

    if let Some(asset_id) = pending_relink {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Multimedia",
                &[
                    "mp4", "mkv", "mov", "avi", "webm", "mp3", "wav", "flac", "ogg", "png", "jpg",
                    "jpeg",
                ],
            )
            .pick_file()
        {
            let count = app.relink_missing_asset(asset_id, path);
            if count > 0 {
                tracing::info!("Medios reubicados: {count}");
            }
        }
    }

    if let Some(asset_id) = pending_append {
        app.append_asset_to_timeline(asset_id);
    }

    if let Some(asset_id) = pending_proxy {
        app.queue_proxy_for_asset(asset_id);
    }

    if let Some(ids) = pending_delete {
        app.delete_media_assets(ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yuicut_core::secs_to_us;

    #[test]
    fn test_marquee_selection_preserves_offscreen_items() {
        let id1 = uuid::Uuid::new_v4();
        let id2 = uuid::Uuid::new_v4();
        let id3 = uuid::Uuid::new_v4();
        let base_id = uuid::Uuid::new_v4();

        // Content-space rects stacked vertically (e.g. id1 at top, id2 middle, id3 bottom)
        let dummy_screen = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(100.0, 60.0));
        let cards = vec![
            (
                id1,
                dummy_screen,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(200.0, 60.0)),
            ),
            (
                id2,
                dummy_screen,
                Rect::from_min_max(egui::pos2(0.0, 70.0), egui::pos2(200.0, 130.0)),
            ),
            (
                id3,
                dummy_screen,
                Rect::from_min_max(egui::pos2(0.0, 140.0), egui::pos2(200.0, 200.0)),
            ),
        ];

        // Started dragging at bottom (y=180) and auto-scrolled all the way to top (y=20)
        let marquee_content =
            Rect::from_two_pos(egui::pos2(50.0, 180.0), egui::pos2(60.0, 20.0));
        let selected = marquee_selected_ids(&[], marquee_content, &cards);
        assert_eq!(selected, vec![id1, id2, id3]);

        // Preserves pre-existing base selection when Ctrl/Shift was held
        let selected_with_base = marquee_selected_ids(&[base_id], marquee_content, &cards);
        assert_eq!(selected_with_base, vec![base_id, id1, id2, id3]);
    }

    #[test]
    fn test_format_duration_short() {
        assert_eq!(format_duration_short(0), "00:00");
        assert_eq!(format_duration_short(secs_to_us(65.0)), "01:05");
        assert_eq!(format_duration_short(secs_to_us(3661.0)), "1:01:01");
    }
}
