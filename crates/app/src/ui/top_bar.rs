use crate::state::{ExportScope, ExportState, HelpModalTab, PendingConfirmAction, YuiCutApp};
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_LIGHT, BG_DARKEST, BG_PANEL, BORDER_SUBTLE, ERROR, TEXT_MUTED,
    TEXT_PRIMARY,
};
use crate::ui::icons::{icon_text_button, Icon};
use egui::{Align2, Button, Color32, Context, CornerRadius, Frame, Margin, RichText, Stroke, TopBottomPanel, Window};
use std::path::PathBuf;
use yuicut_core::{load_project, save_project};

pub fn show_top_bar(app: &mut YuiCutApp, ctx: &Context) {
    TopBottomPanel::top("yuicut_top_bar")
        .exact_height(42.0)
        .frame(
            Frame::NONE
                .fill(BG_DARKEST)
                .inner_margin(Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("YuiCut")
                        .strong()
                        .size(16.0)
                        .color(ACCENT_PURPLE_LIGHT),
                );
                ui.separator();

                // File menu
                let t = app.t();
                ui.menu_button(t.menu_file, |ui| {
                    if ui.button(t.menu_new_project).clicked() {
                        ui.close_menu();
                        if app.project_dirty || app.is_export_running() {
                            app.pending_confirm = Some(PendingConfirmAction::NewProject);
                        } else {
                            app.reset_to_new_project();
                        }
                    }
                    if ui.button(t.menu_import_media).clicked() {
                        ui.close_menu();
                        if let Some(files) = rfd::FileDialog::new()
                            .add_filter(
                                t.filter_multimedia,
                                &[
                                    "mp4", "mkv", "mov", "avi", "webm", "mp3", "wav", "flac",
                                    "ogg", "png", "jpg", "jpeg",
                                ],
                            )
                            .pick_files()
                        {
                            app.import_paths(ctx, files);
                        }
                    }
                    ui.separator();
                    if ui.button(t.menu_open_project).clicked() {
                        ui.close_menu();
                        if app.project_dirty || app.is_export_running() {
                            app.pending_confirm = Some(PendingConfirmAction::OpenProject);
                        } else {
                            open_project_dialog(app);
                        }
                    }
                    ui.menu_button(t.menu_open_recent, |ui| {
                        let recents = app.prefs.recent_projects.clone();
                        if recents.is_empty() {
                            ui.add_enabled(false, egui::Label::new(t.menu_no_recent_projects));
                        } else {
                            for path in recents {
                                let label = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| path.display().to_string());
                                if ui
                                    .button(label)
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    ui.close_menu();
                                    if app.project_dirty || app.is_export_running() {
                                        app.pending_confirm =
                                            Some(PendingConfirmAction::OpenRecent(path));
                                    } else {
                                        open_project_from_path(app, path);
                                    }
                                }
                            }
                        }
                        ui.separator();
                        if ui.button(t.menu_clear_recent).clicked() {
                            app.prefs.clear_recent_projects();
                            app.save_preferences();
                            ui.close_menu();
                        }
                    });
                    if ui.button(t.menu_save_project).clicked() {
                        ui.close_menu();
                        save_current_project(app, false);
                    }
                    if ui.button(t.menu_save_as).clicked() {
                        ui.close_menu();
                        save_current_project(app, true);
                    }
                    ui.separator();
                    if ui.button(t.menu_import_srt).clicked() {
                        ui.close_menu();
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter(t.filter_subtitles, &["srt"])
                            .pick_file()
                        {
                            if let Err(e) = app.import_srt(&path) {
                                tracing::warn!("Error importing SRT: {e}");
                            }
                        }
                    }
                    if ui.button(t.menu_export_srt).clicked() {
                        ui.close_menu();
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("{}.srt", app.project.name))
                            .add_filter(t.filter_subtitles, &["srt"])
                            .save_file()
                        {
                            if let Err(e) = app.export_srt(&path) {
                                tracing::warn!("Error exporting SRT: {e}");
                            }
                        }
                    }
                });

                // Edit menu
                ui.menu_button(t.menu_edit, |ui| {
                    if ui
                        .add_enabled(app.history.can_undo(), Button::new(t.menu_undo))
                        .clicked()
                    {
                        app.undo();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(app.history.can_redo(), Button::new(t.menu_redo))
                        .clicked()
                    {
                        app.redo();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            app.selected_clip_id.is_some() || !app.selected_clip_ids.is_empty(),
                            Button::new(t.menu_copy),
                        )
                        .clicked()
                    {
                        app.copy_selected_clips();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            !app.clipboard_clips.is_empty(),
                            Button::new(t.menu_paste_playhead),
                        )
                        .clicked()
                    {
                        app.paste_clipboard_clips();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            app.selected_clip_id.is_some() || !app.selected_clip_ids.is_empty(),
                            Button::new(t.menu_duplicate),
                        )
                        .clicked()
                    {
                        app.duplicate_selected_clips();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(t.menu_split_playhead).clicked() {
                        app.split_at_playhead();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            app.selected_clip_id.is_some(),
                            Button::new(t.menu_delete_clip),
                        )
                        .clicked()
                    {
                        app.delete_selected_clip();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(t.menu_preferences).clicked() {
                        app.preferences_modal_open = true;
                        ui.close_menu();
                    }
                });

                // Help menu
                ui.menu_button(t.menu_help, |ui| {
                    if ui.button(t.menu_shortcuts).clicked() {
                        app.help_modal_open = true;
                        app.help_modal_tab = HelpModalTab::Shortcuts;
                        ui.close_menu();
                    }
                    if ui.button(t.menu_about).clicked() {
                        app.help_modal_open = true;
                        app.help_modal_tab = HelpModalTab::About;
                        ui.close_menu();
                    }
                });

                ui.separator();
                let fps_str = if (app.project.fps - app.project.fps.round()).abs() < 0.05 {
                    format!("{:.0}", app.project.fps.round())
                } else {
                    format!("{:.2}", app.project.fps)
                };
                let dirty_mark = if app.project_dirty { "*" } else { "" };
                let project_info = format!(
                    "{}{}  ·  {}x{} @ {} fps",
                    app.project.name, dirty_mark, app.project.width, app.project.height, fps_str
                );
                ui.scope(|ui| {
                    ui.set_max_width(220.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&project_info).color(TEXT_MUTED).size(12.0),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&project_info);
                });
                ui.add_space(6.0);
                let canvas_selected_label = if !app.project.custom_canvas {
                    t.canvas_preset_auto.to_string()
                } else {
                    match (app.project.width, app.project.height) {
                        (1920, 1080) => "16:9".to_string(),
                        (1080, 1920) => "9:16".to_string(),
                        (1080, 1080) => "1:1".to_string(),
                        (w, h) => format!("{w}x{h}"),
                    }
                };
                let mut canvas_choice: Option<Option<(u32, u32)>> = None;
                let canvas_combo_resp = ui.scope(|ui| {
                    ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
                    ui.spacing_mut().interact_size.y = 22.0;
                    egui::ComboBox::from_id_salt("canvas_preset_combo")
                        .width(82.0)
                        .selected_text(RichText::new(canvas_selected_label).size(12.0))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(!app.project.custom_canvas, t.canvas_preset_auto)
                                .clicked()
                            {
                                canvas_choice = Some(None);
                            }
                            if ui
                                .selectable_label(
                                    app.project.custom_canvas
                                        && app.project.width == 1920
                                        && app.project.height == 1080,
                                    t.canvas_preset_16_9,
                                )
                                .clicked()
                            {
                                canvas_choice = Some(Some((1920, 1080)));
                            }
                            if ui
                                .selectable_label(
                                    app.project.custom_canvas
                                        && app.project.width == 1080
                                        && app.project.height == 1920,
                                    t.canvas_preset_9_16,
                                )
                                .clicked()
                            {
                                canvas_choice = Some(Some((1080, 1920)));
                            }
                            if ui
                                .selectable_label(
                                    app.project.custom_canvas
                                        && app.project.width == 1080
                                        && app.project.height == 1080,
                                    t.canvas_preset_1_1,
                                )
                                .clicked()
                            {
                                canvas_choice = Some(Some((1080, 1080)));
                            }
                        })
                });
                canvas_combo_resp
                    .inner
                    .response
                    .on_hover_text(t.canvas_preset_tip);
                if let Some(preset) = canvas_choice {
                    app.set_canvas_preset(preset);
                }

                // Right-aligned Export primary action
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_text_button(ui, Icon::Export, t.export_btn, true, false, true)
                        .on_hover_text(t.export_btn_tip)
                        .clicked()
                    {
                        if app.is_export_running() {
                            app.export_modal.open = true;
                        } else {
                            app.stop_playback();
                            app.sync_project_specs_from_timeline();
                            let base_w = app.project.width;
                            let base_h = app.project.height;
                            let base_fps = app.project.fps;
                            app.export_modal.open = true;
                            if app.export_modal.video_title.trim().is_empty() {
                                app.export_modal.video_title = app.project.name.clone();
                            }
                            if app.export_modal.output_dir.trim().is_empty() {
                                if let Some(dir) = app
                                    .project
                                    .assets
                                    .first()
                                    .and_then(|a| a.path.parent())
                                    .filter(|p| !p.as_os_str().is_empty())
                                {
                                    app.export_modal.output_dir =
                                        dir.to_string_lossy().into_owned();
                                }
                            }
                            app.export_modal.width = base_w;
                            app.export_modal.height = base_h;
                            app.export_modal.fps = base_fps;
                            app.export_modal.scope = if app.project.resolved_export_range().is_some()
                            {
                                ExportScope::InOutRange
                            } else {
                                ExportScope::FullTimeline
                            };
                            app.export_modal.state = ExportState::Idle;
                            if !app.export_modal.user_selected_cpu {
                                if let Some(best_gpu) = app.available_gpu_codecs.first() {
                                    app.export_modal.codec = best_gpu.codec;
                                }
                            }
                        }
                    }

                    if app.is_whisper_running() {
                        ui.add_space(6.0);
                        Frame::NONE
                            .fill(BG_PANEL)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.spinner();
                                    ui.label(
                                        RichText::new(t.whisper_top_pill)
                                            .size(11.5)
                                            .color(TEXT_PRIMARY),
                                    );
                                    if ui
                                        .add(
                                            Button::new(
                                                RichText::new(t.cancel)
                                                    .size(11.0)
                                                    .color(TEXT_PRIMARY),
                                            )
                                            .corner_radius(CornerRadius::same(4))
                                            .min_size(egui::vec2(0.0, 18.0)),
                                        )
                                        .clicked()
                                    {
                                        app.cancel_whisper_subtitles();
                                    }
                                });
                            });
                    }
                });
            });
        });
}

pub fn show_ffmpeg_banner(app: &mut YuiCutApp, ctx: &Context) {
    if app.startup_probing || app.ffmpeg_ready {
        return;
    }

    let t = app.t();
    let msg = t.ffmpeg_missing_banner;
    let recheck_label = t.ffmpeg_recheck_btn;
    let mut recheck = false;

    let resp = TopBottomPanel::top("yuicut_ffmpeg_banner")
        .frame(
            Frame::NONE
                .fill(Color32::from_rgb(48, 32, 16))
                .inner_margin(Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(
                                RichText::new(recheck_label)
                                    .size(12.0)
                                    .color(Color32::from_rgb(253, 224, 130)),
                            )
                            .fill(Color32::from_rgb(84, 52, 20))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(217, 119, 6)))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(egui::vec2(0.0, 22.0)),
                        )
                        .clicked()
                    {
                        recheck = true;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(msg)
                                    .size(12.0)
                                    .color(Color32::from_rgb(253, 224, 130)),
                            )
                            .wrap(),
                        );
                    });
                });
            });
        });

    let rect = resp.response.rect;
    let painter = ctx.layer_painter(resp.response.layer_id);
    let y = rect.bottom() - 0.5;
    painter.line_segment(
        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
        Stroke::new(1.0_f32, Color32::from_rgb(217, 119, 6)),
    );

    if recheck {
        app.recheck_ffmpeg();
    }
}

pub fn save_current_project(app: &mut YuiCutApp, force_dialog: bool) -> bool {
    let target = if force_dialog || app.project_path.is_none() {
        rfd::FileDialog::new()
            .set_file_name(format!("{}.yuicut.json", app.project.name))
            .add_filter("YuiCut Project", &["json"])
            .save_file()
    } else {
        app.project_path.clone()
    };

    if let Some(path) = target {
        match save_project(&app.project, &path) {
            Ok(()) => {
                app.project_path = Some(path.clone());
                app.record_recent_project(&path);
                app.mark_clean();
                app.remove_autosave_file();
                return true;
            }
            Err(e) => {
                tracing::warn!("Error al guardar proyecto: {e}");
            }
        }
    }
    false
}

pub fn open_project_from_path(app: &mut YuiCutApp, path: PathBuf) -> bool {
    match load_project(&path) {
        Ok(proj) => {
            app.load_project_into_state(proj, Some(path.clone()));
            app.record_recent_project(&path);
            true
        }
        Err(e) => {
            tracing::warn!("Error al abrir proyecto: {e}");
            false
        }
    }
}

pub fn open_project_dialog(app: &mut YuiCutApp) -> bool {
    if let Some(path) = rfd::FileDialog::new()
        .add_filter("YuiCut Project", &["json"])
        .pick_file()
    {
        return open_project_from_path(app, path);
    }
    false
}

pub fn show_unsaved_confirm_modal(app: &mut YuiCutApp, ctx: &Context) {
    let Some(action) = app.pending_confirm.clone() else {
        return;
    };

    let t = app.t();
    let exporting = app.is_export_running();
    if !exporting && !app.project_dirty {
        app.pending_confirm = None;
        return;
    }
    let title = match &action {
        PendingConfirmAction::NewProject => t.confirm_new_title,
        PendingConfirmAction::OpenProject | PendingConfirmAction::OpenRecent(_) => {
            t.confirm_open_title
        }
        PendingConfirmAction::ExitApp => t.confirm_exit_title,
    };

    let message = if exporting && app.project_dirty {
        t.confirm_msg_export_and_dirty
    } else if exporting {
        t.confirm_msg_export_only
    } else {
        t.confirm_msg_dirty_only
    };

    let mut chosen_save = false;
    let mut chosen_discard = false;
    let mut chosen_cancel = false;

    Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .fixed_size([400.0, 0.0])
        .frame(
            Frame::NONE
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.add(
                egui::Label::new(RichText::new(message).size(12.5).color(TEXT_PRIMARY)).wrap(),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(RichText::new(t.cancel).color(TEXT_PRIMARY))
                                .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        chosen_cancel = true;
                    }
                    if ui
                        .add(
                            Button::new(
                                RichText::new(if exporting {
                                    t.discard_and_cancel_export
                                } else {
                                    t.discard
                                })
                                .color(Color32::WHITE),
                            )
                            .fill(ERROR)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        chosen_discard = true;
                    }
                    if app.project_dirty
                        && ui
                            .add(
                                Button::new(RichText::new(t.save).strong().color(Color32::WHITE))
                                    .fill(ACCENT_PURPLE)
                                    .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                    {
                        chosen_save = true;
                    }
                });
            });
        });

    if chosen_cancel {
        app.pending_confirm = None;
        return;
    }

    let proceed = if chosen_save {
        save_current_project(app, false)
    } else {
        chosen_discard
    };

    if !proceed {
        return;
    }

    if app.is_export_running() {
        app.cancel_export();
    }
    if app.is_whisper_running() {
        app.cancel_whisper_subtitles();
    }
    app.pending_confirm = None;
    match action {
        PendingConfirmAction::NewProject => {
            app.reset_to_new_project();
        }
        PendingConfirmAction::OpenProject => {
            open_project_dialog(app);
        }
        PendingConfirmAction::OpenRecent(path) => {
            open_project_from_path(app, path);
        }
        PendingConfirmAction::ExitApp => {
            app.remove_autosave_file();
            app.allow_close_now = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

pub fn show_autosave_recovery_modal(app: &mut YuiCutApp, ctx: &Context) {
    if !app.pending_autosave_recovery {
        return;
    }

    let t = app.t();
    let mut restore = false;
    let mut discard = false;

    Window::new(t.autosave_title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .fixed_size([400.0, 0.0])
        .frame(
            Frame::NONE
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.0_f32, ACCENT_PURPLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(t.autosave_msg)
                        .size(12.5)
                        .color(TEXT_PRIMARY),
                )
                .wrap(),
            );
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        Button::new(RichText::new(t.restore).strong().color(Color32::WHITE))
                            .fill(ACCENT_PURPLE)
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    restore = true;
                }
                if ui
                    .add(
                        Button::new(RichText::new(t.discard).color(TEXT_PRIMARY))
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    discard = true;
                }
            });
        });

    if restore {
        app.restore_autosave();
    } else if discard {
        app.discard_autosave();
    }
}
