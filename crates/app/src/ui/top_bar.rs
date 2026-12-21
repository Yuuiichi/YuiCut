use crate::state::{ExportState, PendingConfirmAction, YuiCutApp};
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_LIGHT, BG_DARKEST, BG_PANEL, BORDER_SUBTLE, ERROR, TEXT_MUTED,
    TEXT_PRIMARY,
};
use crate::ui::icons::{icon_text_button, Icon};
use egui::{Align2, Button, Color32, Context, CornerRadius, Frame, Margin, RichText, Stroke, TopBottomPanel, Window};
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
                    if ui.button(t.menu_save_project).clicked() {
                        ui.close_menu();
                        save_current_project(app, false);
                    }
                    if ui.button(t.menu_save_as).clicked() {
                        ui.close_menu();
                        save_current_project(app, true);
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

                ui.separator();
                let fps_str = if (app.project.fps - app.project.fps.round()).abs() < 0.05 {
                    format!("{:.0}", app.project.fps.round())
                } else {
                    format!("{:.2}", app.project.fps)
                };
                let dirty_mark = if app.project_dirty { "*" } else { "" };
                ui.label(
                    RichText::new(format!(
                        "{}{}  ·  {}x{} @ {} fps",
                        app.project.name, dirty_mark, app.project.width, app.project.height, fps_str
                    ))
                    .color(TEXT_MUTED)
                    .size(12.0),
                );

                // Right-aligned Export primary action
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_text_button(ui, Icon::Export, t.export_btn, true, false, true)
                        .on_hover_text(t.export_btn_tip)
                        .clicked()
                    {
                        app.stop_playback();
                        app.sync_project_specs_from_timeline();
                        let (base_w, base_h, base_fps) = app
                            .project
                            .primary_video_specs()
                            .unwrap_or((app.project.width, app.project.height, app.project.fps));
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
                                app.export_modal.output_dir = dir.to_string_lossy().into_owned();
                            }
                        }
                        app.export_modal.width = base_w;
                        app.export_modal.height = base_h;
                        app.export_modal.fps = base_fps;
                        app.export_modal.export_range_only =
                            app.project.resolved_export_range().is_some();
                        if !matches!(app.export_modal.state, ExportState::Running { .. }) {
                            app.export_modal.state = ExportState::Idle;
                            if !app.export_modal.user_selected_cpu {
                                if let Some(best_gpu) = app.available_gpu_codecs.first() {
                                    app.export_modal.codec = best_gpu.codec;
                                }
                            }
                        }
                    }
                });
            });
        });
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
                app.project_path = Some(path);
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

pub fn open_project_dialog(app: &mut YuiCutApp) -> bool {
    if let Some(path) = rfd::FileDialog::new()
        .add_filter("YuiCut Project", &["json"])
        .pick_file()
    {
        match load_project(&path) {
            Ok(proj) => {
                app.load_project_into_state(proj, Some(path));
                return true;
            }
            Err(e) => {
                tracing::warn!("Error al abrir proyecto: {e}");
            }
        }
    }
    false
}

pub fn show_unsaved_confirm_modal(app: &mut YuiCutApp, ctx: &Context) {
    let Some(action) = app.pending_confirm else {
        return;
    };

    let t = app.t();
    let exporting = app.is_export_running();
    let title = match action {
        PendingConfirmAction::NewProject => t.confirm_new_title,
        PendingConfirmAction::OpenProject => t.confirm_open_title,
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
    app.pending_confirm = None;
    match action {
        PendingConfirmAction::NewProject => {
            app.reset_to_new_project();
        }
        PendingConfirmAction::OpenProject => {
            open_project_dialog(app);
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
