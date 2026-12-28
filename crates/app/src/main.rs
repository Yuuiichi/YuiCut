#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
mod state;
mod theme;
mod ui;

use crate::state::YuiCutApp;
use crate::theme::{apply_filmora_theme, BG_PANEL};
use egui::{CentralPanel, Context, Key, Modifiers};

impl eframe::App for YuiCutApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.startup_maximize_frames > 0 {
            self.startup_maximize_frames -= 1;
            if self.startup_maximize_frames == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            } else {
                ctx.request_repaint();
            }
        }
        let title = self.window_title();
        if title != self.last_window_title {
            self.last_window_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.allow_close_now
                && (self.project_dirty || self.is_export_running() || self.is_whisper_running())
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending_confirm = Some(crate::state::PendingConfirmAction::ExitApp);
            } else if !self.pending_autosave_recovery {
                self.remove_autosave_file();
            }
        }

        self.poll_background_tasks(ctx);
        self.handle_shortcuts_and_drops(ctx);

        ui::top_bar::show_top_bar(self, ctx);
        ui::top_bar::show_ffmpeg_banner(self, ctx);
        ui::timeline::show_timeline_panel(self, ctx);
        ui::left_panel::show_left_panel(self, ctx);

        CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG_PANEL)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                ui::preview::show_preview_panel(self, ui, ctx);
            });

        ui::export_modal::show_export_modal(self, ctx);
        ui::preferences_modal::show_preferences_modal(self, ctx);
        ui::help_modal::show_help_modal(self, ctx);
        ui::top_bar::show_unsaved_confirm_modal(self, ctx);
        ui::top_bar::show_autosave_recovery_modal(self, ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cancel_whisper_subtitles();
        self.cancel_export();
    }
}

impl YuiCutApp {
    fn handle_shortcuts_and_drops(&mut self, ctx: &Context) {
        let modal_open = self.export_modal.open
            || self.preferences_modal_open
            || self.help_modal_open
            || self.pending_confirm.is_some()
            || self.pending_autosave_recovery;

        // Handle drag-and-drop from Windows Explorer / Linux file manager
        if !modal_open {
            let dropped: Vec<_> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            });
            if !dropped.is_empty() {
                let supported: Vec<_> = dropped
                    .into_iter()
                    .filter(|p| YuiCutApp::is_supported_media_path(p))
                    .collect();
                if !supported.is_empty() {
                    let pointer_pos =
                        ctx.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));
                    if let (Some(pos), Some(rect)) = (pointer_pos, self.timeline_tracks_rect) {
                        if rect.contains(pos) {
                            let px_per_us = (self.zoom_px_per_sec / 1_000_000.0).max(1e-6);
                            let time_us =
                                (((pos.x - rect.left() + self.scroll_x_px) / px_per_us).round()
                                    as yuicut_core::TimeUs)
                                    .max(0);
                            let track_idx = ui::timeline::y_to_track_index(
                                &self.project.tracks,
                                pos.y,
                                self.timeline_base_y,
                            )
                            .unwrap_or(0);
                            self.import_paths_to_timeline(ctx, supported, track_idx, time_us);
                        } else {
                            self.left_tab = crate::state::LeftTab::Media;
                            self.import_paths(ctx, supported);
                        }
                    } else {
                        self.left_tab = crate::state::LeftTab::Media;
                        self.import_paths(ctx, supported);
                    }
                }
            }
        }

        // Handle Help modal toggle (F1) and Escape close before the help_modal_open guard
        if !ctx.wants_keyboard_input()
            && !self.export_modal.open
            && !self.preferences_modal_open
            && self.pending_confirm.is_none()
            && !self.pending_autosave_recovery
        {
            let (f1, esc) = ctx.input(|i| (i.key_pressed(Key::F1), i.key_pressed(Key::Escape)));
            if f1 {
                self.help_modal_open = !self.help_modal_open;
                if self.help_modal_open {
                    self.help_modal_tab = crate::state::HelpModalTab::Shortcuts;
                }
                return;
            }
            if esc && self.help_modal_open {
                self.help_modal_open = false;
                return;
            }
        }

        // Skip global shortcuts while typing in a text field or a modal is open
        if ctx.wants_keyboard_input()
            || self.export_modal.open
            || self.preferences_modal_open
            || self.help_modal_open
            || self.pending_confirm.is_some()
            || self.pending_autosave_recovery
        {
            return;
        }

        let (
            space,
            j_key,
            k_key,
            l_key,
            q_key,
            w_key,
            split,
            ripple_del,
            del,
            undo,
            redo,
            save,
            copy_attrs,
            paste_attrs,
            copy,
            paste,
            dup,
            range_in,
            range_out,
            clear_range,
            prefs_key,
            add_marker_key,
            home_key,
            end_key,
            zoom_fit_key,
            up_key,
            down_key,
            left,
            right,
            shift_held,
        ) = ctx.input(|i| {
            let no_ctrl_alt = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
            let no_mods = no_ctrl_alt && !i.modifiers.shift;
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            let shift = i.modifiers.shift;
            let copy_ev = !shift && i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let paste_ev = !shift && i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
            let copy_attrs = ctrl && shift && !i.modifiers.alt && i.key_pressed(Key::C);
            let paste_attrs = ctrl && shift && !i.modifiers.alt && i.key_pressed(Key::V);
            let ripple_del = no_ctrl_alt && shift && i.key_pressed(Key::Delete);
            let plain_del = !shift && i.key_pressed(Key::Delete);
            (
                i.key_pressed(Key::Space),
                no_ctrl_alt && i.key_pressed(Key::J),
                no_ctrl_alt && i.key_pressed(Key::K),
                no_ctrl_alt && i.key_pressed(Key::L),
                no_mods && i.key_pressed(Key::Q),
                no_mods && i.key_pressed(Key::W),
                (i.modifiers.matches_logically(Modifiers::CTRL) && i.key_pressed(Key::B))
                    || (i.modifiers.is_none() && i.key_pressed(Key::S)),
                ripple_del,
                plain_del,
                i.modifiers.matches_logically(Modifiers::CTRL) && i.key_pressed(Key::Z),
                i.modifiers.matches_logically(Modifiers::CTRL) && i.key_pressed(Key::Y),
                i.modifiers.matches_logically(Modifiers::CTRL) && i.key_pressed(Key::S),
                copy_attrs,
                paste_attrs,
                !copy_attrs
                    && (copy_ev
                        || (i.modifiers.matches_logically(Modifiers::CTRL)
                            && i.key_pressed(Key::C))),
                !paste_attrs
                    && (paste_ev
                        || (i.modifiers.matches_logically(Modifiers::CTRL)
                            && i.key_pressed(Key::V))),
                i.modifiers.matches_logically(Modifiers::CTRL) && i.key_pressed(Key::D),
                i.modifiers.is_none() && i.key_pressed(Key::I),
                i.modifiers.is_none() && i.key_pressed(Key::O),
                i.modifiers.matches_logically(Modifiers::ALT) && i.key_pressed(Key::X),
                i.modifiers.matches_logically(Modifiers::CTRL) && i.key_pressed(Key::Comma),
                i.modifiers.is_none() && i.key_pressed(Key::M),
                i.modifiers.is_none() && i.key_pressed(Key::Home),
                i.modifiers.is_none() && i.key_pressed(Key::End),
                i.modifiers.matches_logically(Modifiers::CTRL) && i.key_pressed(Key::Num0),
                no_mods && i.key_pressed(Key::ArrowUp),
                no_mods && i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                shift,
            )
        });

        if prefs_key {
            self.preferences_modal_open = true;
        }
        if add_marker_key {
            self.add_marker_at_playhead();
        }
        if home_key {
            self.jump_to_time(0);
            self.scroll_x_px = 0.0;
        }
        if end_key {
            let end = self.project.total_duration_us();
            self.jump_to_time(end);
        }
        if zoom_fit_key {
            self.fit_timeline_to_project();
        }
        if up_key {
            self.jump_to_adjacent_edit_point(false);
        }
        if down_key {
            self.jump_to_adjacent_edit_point(true);
        }

        if space {
            self.toggle_playback();
        }
        if j_key {
            self.stop_playback();
            self.jump_to_time(self.playhead_us.saturating_sub(1_000_000));
        }
        if k_key {
            self.stop_playback();
        }
        if l_key && !self.is_playing {
            self.start_playback();
        }
        if q_key {
            self.trim_start_at_playhead_q();
        }
        if w_key {
            self.trim_end_at_playhead_w();
        }
        if split {
            self.split_at_playhead();
        }
        if ripple_del {
            self.ripple_delete_selected_clips();
        } else if del {
            // INVARIANT: Timeline clip selection ALWAYS takes priority over Media bin selection,
            // so Delete after Split removes only the selected clip part. When no timeline clip is
            // selected and the user selects asset(s) in the Media tab, Delete removes those assets
            // and their timeline clips.
            if self.selected_clip_id.is_some() || !self.selected_clip_ids.is_empty() {
                self.delete_selected_clip();
            } else if self.left_tab == crate::state::LeftTab::Media
                && !self.selected_media_ids.is_empty()
            {
                let ids = self.selected_media_ids.clone();
                self.delete_media_assets(ids);
            }
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if copy_attrs {
            self.copy_clip_attributes();
        } else if copy {
            self.copy_selected_clips();
        }
        if paste_attrs {
            self.paste_clip_attributes();
        } else if paste {
            self.paste_clipboard_clips();
        }
        if dup {
            self.duplicate_selected_clips();
        }
        if range_in {
            self.set_range_in_at_playhead();
        }
        if range_out {
            self.set_range_out_at_playhead();
        }
        if clear_range {
            self.clear_export_range();
        }
        if save {
            ui::top_bar::save_current_project(self, false);
        }
        let frame_us = (1_000_000.0 / self.active_media_fps().max(1.0)).round() as i64;
        let step_us = if shift_held { frame_us * 10 } else { frame_us };
        if left {
            self.stop_playback();
            self.playhead_us = (self.playhead_us - step_us).max(0);
        }
        if right {
            self.stop_playback();
            self.playhead_us += step_us;
        }
    }
}

fn main() -> eframe::Result<()> {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let log_path = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|dir| dir.join("yuicut_panic.log")));
        if let Some(path) = log_path {
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                use std::io::Write;
                let _ = writeln!(file, "[PANIC] {info}");
            }
        }
        prev_hook(info);
    }));

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "yuicut=info".into()),
        )
        .init();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("YuiCut")
        .with_inner_size([1360.0, 820.0])
        .with_min_inner_size([960.0, 620.0])
        .with_drag_and_drop(true);
    match eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/app_icon.png")) {
        Ok(icon) => {
            viewport = viewport.with_icon(std::sync::Arc::new(icon));
        }
        Err(err) => {
            tracing::warn!("No se pudo cargar el ícono de la ventana: {err}");
        }
    }

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        persist_window: false,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            present_mode: eframe::egui_wgpu::wgpu::PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: Some(1),
            ..Default::default()
        },
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "YuiCut",
        native_options,
        Box::new(|cc| {
            apply_filmora_theme(&cc.egui_ctx);
            Ok(Box::new(YuiCutApp::new(cc)))
        }),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_embedded_app_icon_decodes() {
        let icon = eframe::icon_data::from_png_bytes(include_bytes!(
            "../../../assets/app_icon.png"
        ))
        .expect("assets/app_icon.png must decode as valid IconData");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }

    #[test]
    fn test_delete_media_in_timeline_removes_both_and_renders_cleanly() {
        let ctx = egui::Context::default();
        crate::theme::apply_filmora_theme(&ctx);
        let mut app = crate::state::YuiCutApp::new_for_test(ctx.clone());

        let asset_id = uuid::Uuid::new_v4();
        let asset = yuicut_core::MediaAsset {
            id: asset_id,
            name: "clip_2560.mp4".into(),
            path: std::path::PathBuf::from("clip_2560.mp4"),
            kind: yuicut_core::MediaKind::Video,
            duration_us: yuicut_core::secs_to_us(5.0),
            width: 2560,
            height: 1440,
            fps: 60.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        app.project.assets.push(asset);

        let img = egui::ColorImage::new([8, 8], egui::Color32::from_rgb(100, 60, 200));
        let thumb_tex = ctx.load_texture("test_thumb", img.clone(), egui::TextureOptions::LINEAR);
        let strip_tex = ctx.load_texture("test_strip", img.clone(), egui::TextureOptions::LINEAR);
        app.thumb_textures.insert(asset_id, thumb_tex);
        app.filmstrip_textures
            .insert(asset_id, vec![(0, strip_tex)]);
        app.audio_waveforms.insert(asset_id, vec![0.4, 0.8]);
        let fkey = yuicut_render::FrameKey::from_time_us(asset_id, 0, 0);
        let shared_img = std::sync::Arc::new(img);
        app.frame_cache.insert(fkey, std::sync::Arc::clone(&shared_img));

        app.append_asset_to_timeline(asset_id);
        let clip_id = app.selected_clip_id.expect("appended clip should be selected");
        app.preview_textures
            .entry(clip_id)
            .or_default()
            .update(&ctx, fkey, shared_img);
        assert_eq!(app.project.width, 2560);
        assert_eq!(app.project.height, 1440);
        assert!((app.project.fps - 60.0).abs() < 0.01);
        let v1 = app
            .project
            .first_track_index(yuicut_core::TrackKind::Video)
            .unwrap();
        assert_eq!(app.project.tracks[v1].clips.len(), 1);

        let render_frame = |app: &mut crate::state::YuiCutApp| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.poll_background_tasks(ctx);
                crate::ui::top_bar::show_top_bar(app, ctx);
                crate::ui::timeline::show_timeline_panel(app, ctx);
                crate::ui::left_panel::show_left_panel(app, ctx);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(crate::theme::BG_PANEL))
                    .show(ctx, |ui| {
                        crate::ui::preview::show_preview_panel(app, ui, ctx);
                    });
                crate::ui::export_modal::show_export_modal(app, ctx);
            });
        };

        render_frame(&mut app);

        app.selected_media_ids = vec![asset_id];
        app.is_playing = true;
        app.delete_media_assets(vec![asset_id]);

        assert!(app.project.assets.is_empty());
        assert!(app.project.tracks.iter().all(|t| t.clips.is_empty()));
        assert!(!app.is_playing);
        assert!(!app.retired_textures.is_empty());

        for _ in 0..4 {
            render_frame(&mut app);
        }
        assert!(app.retired_textures.is_empty());
    }

    #[test]
    fn test_add_text_preset_to_track_respects_lock_and_selects() {
        let ctx = egui::Context::default();
        crate::theme::apply_filmora_theme(&ctx);
        let mut app = crate::state::YuiCutApp::new_for_test(ctx.clone());
        let t_idx = app
            .project
            .first_track_index(yuicut_core::TrackKind::Text)
            .unwrap();

        app.playhead_us = yuicut_core::secs_to_us(2.5);
        app.add_text_preset_to_track(
            t_idx,
            "Título",
            yuicut_core::TextStyle::title_center("Nuevo Texto"),
        );

        assert_eq!(app.project.tracks[t_idx].clips.len(), 1);
        let clip_id = app.project.tracks[t_idx].clips[0].id;
        assert_eq!(
            app.project.tracks[t_idx].clips[0].timeline_start_us,
            yuicut_core::secs_to_us(2.5)
        );
        assert_eq!(app.project.tracks[t_idx].clips[0].fade_in_us, 0);
        assert_eq!(app.project.tracks[t_idx].clips[0].fade_out_us, 0);
        assert_eq!(app.selected_clip_id, Some(clip_id));
        assert_eq!(app.left_tab, crate::state::LeftTab::Inspector);

        // Render frame with inline preview text editor open & centered transport bar
        app.editing_preview_text = Some(crate::state::PreviewTextEdit {
            clip_id,
            snapshot_pushed: false,
            request_focus: true,
        });
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            crate::ui::top_bar::show_top_bar(&mut app, ctx);
            crate::ui::timeline::show_timeline_panel(&mut app, ctx);
            crate::ui::left_panel::show_left_panel(&mut app, ctx);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(crate::theme::BG_PANEL))
                .show(ctx, |ui| {
                    crate::ui::preview::show_preview_panel(&mut app, ui, ctx);
                });
        });

        // Starting playback after inline editing clears the editor and advances playhead smoothly
        let before_us = app.playhead_us;
        app.start_playback();
        assert!(app.editing_preview_text.is_none());
        assert!(app.is_playing);
        app.poll_background_tasks(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.poll_background_tasks(&ctx);
        assert!(
            app.playhead_us > before_us,
            "playhead should advance after editing text on a text-only timeline"
        );
        app.stop_playback();

        // Locked text track refuses insertion
        app.project.tracks[t_idx].locked = true;
        app.add_text_preset_to_track(
            t_idx,
            "Bloqueado",
            yuicut_core::TextStyle::title_center("No insertar"),
        );
        assert_eq!(app.project.tracks[t_idx].clips.len(), 1);
    }

    #[test]
    fn test_delete_key_after_split_deletes_only_selected_clip_and_beats_media_selection() {
        let ctx = egui::Context::default();
        crate::theme::apply_filmora_theme(&ctx);
        let mut app = crate::state::YuiCutApp::new_for_test(ctx.clone());

        let asset = yuicut_core::MediaAsset {
            id: uuid::Uuid::new_v4(),
            path: std::path::PathBuf::from("split_test.mp4"),
            name: "split_test.mp4".to_string(),
            kind: yuicut_core::MediaKind::Video,
            duration_us: yuicut_core::secs_to_us(10.0),
            width: 1280,
            height: 720,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let asset_id = asset.id;
        app.project.assets.push(asset);

        let v_idx = app
            .project
            .first_track_index(yuicut_core::TrackKind::Video)
            .unwrap();
        app.append_asset_to_timeline(asset_id);
        assert_eq!(app.project.tracks[v_idx].clips.len(), 1);

        // Split at 4.0s -> right half is automatically selected
        app.playhead_us = yuicut_core::secs_to_us(4.0);
        app.split_at_playhead();
        assert_eq!(app.project.tracks[v_idx].clips.len(), 2);
        let left_id = app.project.tracks[v_idx].clips[0].id;
        let right_id = app.project.tracks[v_idx].clips[1].id;
        assert_eq!(app.selected_clip_id, Some(right_id));
        assert_eq!(app.selected_clip_ids, vec![right_id]);

        // Even with Media tab active and asset selected, Delete must remove ONLY the selected clip
        app.left_tab = crate::state::LeftTab::Media;
        app.selected_media_ids = vec![asset_id];
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            app.handle_shortcuts_and_drops(ctx);
        });

        assert_eq!(
            app.project.assets.len(),
            1,
            "MediaAsset must NOT be deleted when a timeline clip is selected"
        );
        assert_eq!(
            app.project.tracks[v_idx].clips.len(),
            1,
            "Only the selected split half should be deleted"
        );
        assert_eq!(app.project.tracks[v_idx].clips[0].id, left_id);

        // When no timeline clip is selected and the user explicitly selects the asset in the
        // Media tab, pressing Delete removes the asset and its remaining timeline clips.
        app.clear_clip_selection();
        app.left_tab = crate::state::LeftTab::Media;
        app.selected_media_ids = vec![asset_id];
        let input2 = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input2, |ctx| {
            app.handle_shortcuts_and_drops(ctx);
        });
        assert_eq!(
            app.project.assets.len(),
            0,
            "Explicitly selected MediaAsset in Media tab should be deleted by Delete"
        );
        assert_eq!(
            app.project.tracks[v_idx].clips.len(),
            0,
            "Timeline clips referencing the deleted MediaAsset should also be removed"
        );
    }
}
