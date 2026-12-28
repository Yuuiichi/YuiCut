use crate::i18n::Language;
use crate::state::YuiCutApp;
use crate::theme::{BG_PANEL, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY};
use egui::{Align2, Button, ComboBox, Context, CornerRadius, Frame, Margin, RichText, Stroke, Window};
use std::path::PathBuf;
use std::sync::OnceLock;

static DETECTED_WHISPER_CLI: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn show_preferences_modal(app: &mut YuiCutApp, ctx: &Context) {
    if !app.preferences_modal_open {
        return;
    }

    let t = app.t();
    let mut is_open = app.preferences_modal_open;
    let mut close_clicked = false;
    let mut changed = false;

    Window::new(t.prefs_title)
        .id(egui::Id::new("yuicut_preferences_modal"))
        .open(&mut is_open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .fixed_size([460.0, 0.0])
        .frame(
            Frame::window(&ctx.style())
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            egui::ScrollArea::vertical()
                .id_salt("prefs_modal_scroll")
                .auto_shrink([false, true])
                .max_height((ctx.screen_rect().height() - 140.0).clamp(240.0, 560.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Grid::new("prefs_grid")
                .num_columns(2)
                .spacing([14.0, 10.0])
                .min_col_width(140.0)
                .show(ui, |ui| {
                    // Language
                    ui.label(RichText::new(t.prefs_language).size(12.5).color(TEXT_PRIMARY));
                    ComboBox::from_id_salt("prefs_language_combo")
                        .width(190.0)
                        .selected_text(app.prefs.language.label())
                        .show_ui(ui, |ui| {
                            for lang in Language::ALL {
                                if ui
                                    .selectable_label(app.prefs.language == lang, lang.label())
                                    .clicked()
                                    && app.prefs.language != lang
                                {
                                    app.prefs.language = lang;
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();

                    // Default preview quality
                    ui.label(
                        RichText::new(t.prefs_preview_quality)
                            .size(12.5)
                            .color(TEXT_PRIMARY),
                    );
                    let cur_prev_label = match app.prefs.default_preview_max_width {
                        480 => t.preview_res_opt_480,
                        640 => t.preview_res_opt_640,
                        960 => t.preview_res_opt_960,
                        _ => t.preview_res_opt_orig,
                    };
                    let mut preview_res_changed = false;
                    ComboBox::from_id_salt("prefs_preview_quality_combo")
                        .width(190.0)
                        .selected_text(cur_prev_label)
                        .show_ui(ui, |ui| {
                            for (val, label) in [
                                (0u32, t.preview_res_opt_orig),
                                (960, t.preview_res_opt_960),
                                (640, t.preview_res_opt_640),
                                (480, t.preview_res_opt_480),
                            ] {
                                if ui
                                    .selectable_label(app.prefs.default_preview_max_width == val, label)
                                    .clicked()
                                    && app.prefs.default_preview_max_width != val
                                {
                                    app.prefs.default_preview_max_width = val;
                                    if app.preview_max_width != val {
                                        app.preview_max_width = val;
                                        preview_res_changed = true;
                                    }
                                    changed = true;
                                }
                            }
                        });
                    if preview_res_changed {
                        app.on_preview_resolution_changed(ctx);
                    }
                    ui.end_row();

                    // Autosave interval
                    ui.label(
                        RichText::new(t.prefs_autosave_interval)
                            .size(12.5)
                            .color(TEXT_PRIMARY),
                    );
                    let cur_as_label = if app.prefs.autosave_interval_secs == 0 {
                        t.prefs_autosave_disabled.to_string()
                    } else {
                        format!("{} s", app.prefs.autosave_interval_secs)
                    };
                    ComboBox::from_id_salt("prefs_autosave_combo")
                        .width(190.0)
                        .selected_text(cur_as_label)
                        .show_ui(ui, |ui| {
                            for val in [0u64, 30, 60, 120, 300] {
                                let label = if val == 0 {
                                    t.prefs_autosave_disabled.to_string()
                                } else {
                                    format!("{val} s")
                                };
                                if ui
                                    .selectable_label(app.prefs.autosave_interval_secs == val, label)
                                    .clicked()
                                    && app.prefs.autosave_interval_secs != val
                                {
                                    app.prefs.autosave_interval_secs = val;
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();
                });

            ui.separator();
            if ui
                .checkbox(&mut app.prefs.use_proxies, t.prefs_use_proxies)
                .changed()
            {
                changed = true;
                app.invalidate_all_video_preview_caches();
            }
            if ui
                .checkbox(
                    &mut app.prefs.auto_proxy_over_1080p,
                    t.prefs_auto_proxy_over_1080p,
                )
                .changed()
            {
                changed = true;
            }
            if ui.button(t.prefs_clear_proxy_cache).clicked() {
                app.clear_proxy_cache();
            }

            ui.separator();
            ui.label(
                RichText::new(t.prefs_whisper_section)
                    .strong()
                    .size(12.5)
                    .color(TEXT_PRIMARY),
            );
            egui::Grid::new("prefs_whisper_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .min_col_width(110.0)
                .show(ui, |ui| {
                    // Whisper CLI executable
                    ui.label(
                        RichText::new(t.prefs_whisper_cli)
                            .size(12.0)
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(t.browse).clicked() {
                            if let Some(path) = rfd::FileDialog::new().pick_file() {
                                app.prefs.whisper_cli_path = Some(path);
                                changed = true;
                            }
                        }
                        let detected_cli = if app.prefs.whisper_cli_path.is_none() {
                            DETECTED_WHISPER_CLI
                                .get_or_init(yuicut_media::discover_whisper_cli)
                                .as_ref()
                        } else {
                            None
                        };
                        let (cli_display, cli_hover, cli_color) =
                            if let Some(ref p) = app.prefs.whisper_cli_path {
                                let name = p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| p.display().to_string());
                                (name, p.display().to_string(), TEXT_PRIMARY)
                            } else if let Some(p) = detected_cli {
                                let name = p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("whisper-cli");
                                (
                                    format!("{} ({})", t.prefs_whisper_autodetected, name),
                                    p.display().to_string(),
                                    TEXT_MUTED,
                                )
                            } else {
                                (
                                    t.prefs_whisper_cli_placeholder.to_string(),
                                    String::new(),
                                    TEXT_MUTED,
                                )
                            };
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let lbl = ui.add(
                                egui::Label::new(
                                    RichText::new(cli_display).size(11.5).color(cli_color),
                                )
                                .truncate(),
                            );
                            if !cli_hover.is_empty() {
                                lbl.on_hover_text(cli_hover);
                            }
                        });
                    });
                    ui.end_row();

                    // Whisper .bin model
                    ui.label(
                        RichText::new(t.prefs_whisper_model)
                            .size(12.0)
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(t.browse).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Whisper Model", &["bin"])
                                .pick_file()
                            {
                                app.prefs.whisper_model_path = Some(path);
                                changed = true;
                            }
                        }
                        let (model_display, model_hover, model_color) =
                            if let Some(ref p) = app.prefs.whisper_model_path {
                                let name = p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| p.display().to_string());
                                (name, p.display().to_string(), TEXT_PRIMARY)
                            } else {
                                (
                                    t.prefs_whisper_model_placeholder.to_string(),
                                    String::new(),
                                    TEXT_MUTED,
                                )
                            };
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let lbl = ui.add(
                                egui::Label::new(
                                    RichText::new(model_display).size(11.5).color(model_color),
                                )
                                .truncate(),
                            );
                            if !model_hover.is_empty() {
                                lbl.on_hover_text(model_hover);
                            }
                        });
                    });
                    ui.end_row();

                    // Whisper language
                    ui.label(
                        RichText::new(t.prefs_whisper_language)
                            .size(12.0)
                            .color(TEXT_PRIMARY),
                    );
                    let lang_opts: [(&str, &str); 7] = [
                        ("auto", t.prefs_whisper_lang_auto),
                        ("en", "English"),
                        ("es", "Spanish"),
                        ("fr", "French"),
                        ("de", "German"),
                        ("pt", "Portuguese"),
                        ("ja", "Japanese"),
                    ];
                    let cur_lang_label = lang_opts
                        .iter()
                        .find(|(code, _)| *code == app.prefs.whisper_language)
                        .map(|(_, label)| *label)
                        .unwrap_or(t.prefs_whisper_lang_auto);
                    ComboBox::from_id_salt("prefs_whisper_lang_combo")
                        .width(190.0)
                        .selected_text(cur_lang_label)
                        .show_ui(ui, |ui| {
                            for (code, label) in lang_opts {
                                if ui
                                    .selectable_label(app.prefs.whisper_language == code, label)
                                    .clicked()
                                    && app.prefs.whisper_language != code
                                {
                                    app.prefs.whisper_language = code.to_string();
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();
                });

            ui.label(RichText::new(t.prefs_portable_hint).size(11.0).color(TEXT_MUTED));
                });

            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new(t.close)).clicked() {
                    close_clicked = true;
                }
            });
        });

    if changed {
        app.save_preferences();
    }
    app.preferences_modal_open = is_open && !close_clicked;
}
