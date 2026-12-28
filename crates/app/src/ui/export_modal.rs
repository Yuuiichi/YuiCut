use crate::state::{ExportScope, ExportState, YuiCutApp};
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_LIGHT, BG_CARD, BG_DARKEST, BG_PANEL, BORDER_SUBTLE, ERROR,
    SUCCESS, TEXT_MUTED, TEXT_ON_ACCENT, TEXT_PRIMARY,
};
use crate::ui::icons::{icon_text_button, paint_icon, Icon};
use egui::{
    Button, Color32, Context, CornerRadius, Frame, Margin, ProgressBar, RichText, ScrollArea,
    Sense, Stroke, Ui, Vec2, Window,
};
use std::path::Path;
use yuicut_core::{format_timecode, us_to_secs};
use yuicut_media::{compute_target_size_plan, ExportCodec, ExportFormat};

const MODAL_WIDTH: f32 = 500.0;

fn format_fps_label(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.05 {
        format!("{:.0} fps", fps.round())
    } else {
        format!("{fps:.2} fps")
    }
}

fn format_codec_label_for_format(raw: &str, format: ExportFormat) -> String {
    if format == ExportFormat::Mp4Hevc {
        raw.replace("H.264", "H.265 / HEVC")
            .replace("libx264", "libx265")
    } else {
        raw.to_string()
    }
}

fn export_card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(9))
        .show(ui, |ui| {
            ui.set_width((ui.available_width()).min(MODAL_WIDTH));
            add_contents(ui);
        });
}

fn option_pill_enabled(ui: &mut Ui, label: &str, selected: bool, enabled: bool) -> egui::Response {
    let fill = if selected { ACCENT_PURPLE } else { BG_DARKEST };
    let border = if selected {
        ACCENT_PURPLE_LIGHT
    } else {
        BORDER_SUBTLE
    };
    let text_col = if selected {
        TEXT_ON_ACCENT
    } else if enabled {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(label).size(11.5).color(text_col).strong())
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(0.0, 26.0)),
    )
}

fn option_pill(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    option_pill_enabled(ui, label, selected, true)
}

fn open_export_folder(output_path: &Path) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if output_path.exists() {
            let clean = output_path.to_string_lossy().replace('"', "");
            let _ = std::process::Command::new("explorer")
                .raw_arg(format!("/select,\"{clean}\""))
                .spawn();
            return;
        }
        if let Some(parent) = output_path.parent() {
            if parent.exists() {
                let _ = std::process::Command::new("explorer").arg(parent).spawn();
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if output_path.exists() {
            let _ = std::process::Command::new("open")
                .arg("-R")
                .arg(output_path)
                .spawn();
            return;
        }
        if let Some(parent) = output_path.parent() {
            if parent.exists() {
                let _ = std::process::Command::new("open").arg(parent).spawn();
            }
        }
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(parent) = output_path.parent() {
            if parent.exists() {
                let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
            }
        }
    }
}

pub fn show_export_modal(app: &mut YuiCutApp, ctx: &Context) {
    if !app.export_modal.open {
        return;
    }

    let t = app.t();
    let mut is_open = app.export_modal.open;
    let is_running = matches!(app.export_modal.state, ExportState::Running { .. });
    let mut is_asking_cpu = matches!(
        app.export_modal.state,
        ExportState::GpuUnavailableAskCpu { .. }
    );
    let mut confirm_cpu = false;
    let mut cancel_cpu_prompt = false;

    let modal_title = match app.export_modal.format {
        ExportFormat::AudioMp3 => t.export_title_mp3,
        ExportFormat::AudioWav => t.export_title_wav,
        ExportFormat::Mp4Hevc => t.export_title_hevc,
        ExportFormat::Mp4H264 => t.export_title,
    };

    Window::new(modal_title)
        .id(egui::Id::new("yuicut_export_modal"))
        .open(&mut is_open)
        .collapsible(false)
        .auto_sized()
        .movable(true)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.screen_rect().center())
        .frame(
            Frame::window(&ctx.style())
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(12)),
        )
        .min_width(MODAL_WIDTH)
        .max_width(MODAL_WIDTH)
        .show(ctx, |ui| {
            ui.set_width(MODAL_WIDTH);
            ui.spacing_mut().item_spacing.y = 6.0;

            let active_range = app.project.resolved_export_range();
            if matches!(app.export_modal.scope, ExportScope::InOutRange) && active_range.is_none() {
                app.export_modal.scope = ExportScope::FullTimeline;
            }
            if let ExportScope::SelectedClip { clip_id, .. } = app.export_modal.scope {
                if app.project.find_clip(clip_id).is_none() {
                    app.export_modal.scope = ExportScope::FullTimeline;
                }
            }
            let full_dur_us = app.project.total_duration_us();
            let total_dur_us = match app.export_modal.scope {
                ExportScope::FullTimeline => full_dur_us,
                ExportScope::InOutRange => active_range
                    .map(|(rin, rout)| (rout - rin).max(0))
                    .unwrap_or(full_dur_us),
                ExportScope::SelectedClip { clip_id, .. } => app
                    .project
                    .find_clip(clip_id)
                    .map(|(_, c)| c.duration_us)
                    .unwrap_or(full_dur_us),
            };

            let is_audio_only = app.export_modal.format.is_audio_only();
            let reset_on_edit_snapshot = if matches!(
                app.export_modal.state,
                ExportState::Done { .. } | ExportState::GpuUnavailableAskCpu { .. }
            ) {
                Some((
                    app.export_modal.video_title.clone(),
                    app.export_modal.output_dir.clone(),
                    app.export_modal.width,
                    app.export_modal.height,
                    app.export_modal.fps.to_bits(),
                    app.export_modal.codec,
                    app.export_modal.format,
                    app.export_modal.crf,
                    app.export_modal.discord_compress_20mb,
                    app.export_modal.scope,
                ))
            } else {
                None
            };
            let resolved_file_name = app
                .export_modal
                .resolved_output_path()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| match app.export_modal.format {
                    ExportFormat::AudioMp3 => t.export_untitled_file_mp3.to_string(),
                    ExportFormat::AudioWav => t.export_untitled_file_wav.to_string(),
                    ExportFormat::Mp4H264 | ExportFormat::Mp4Hevc => {
                        t.export_untitled_file.to_string()
                    }
                });

            // Top summary strip
            Frame::NONE
                .fill(BG_DARKEST)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        paint_icon(
                            ui.painter(),
                            ir,
                            if is_audio_only {
                                Icon::Music
                            } else {
                                Icon::Film
                            },
                            ACCENT_PURPLE_LIGHT,
                        );
                        let summary_meta = match app.export_modal.format {
                            ExportFormat::AudioMp3 => format!(
                                "MP3 · 192 kbps · {}",
                                format_timecode(total_dur_us, app.project.fps)
                            ),
                            ExportFormat::AudioWav => format!(
                                "WAV · 16-bit PCM · {}",
                                format_timecode(total_dur_us, app.project.fps)
                            ),
                            ExportFormat::Mp4H264 | ExportFormat::Mp4Hevc => format!(
                                "{}x{} · {} · {}",
                                app.export_modal.width,
                                app.export_modal.height,
                                format_fps_label(app.export_modal.fps),
                                format_timecode(total_dur_us, app.project.fps)
                            ),
                        };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(summary_meta)
                                    .monospace()
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&resolved_file_name)
                                                .strong()
                                                .size(12.0)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    });
                });

            let max_body_h = (ctx.screen_rect().height() - 190.0).max(220.0);
            egui::ScrollArea::vertical()
                .id_salt("export_modal_body_scroll")
                .auto_shrink([false, true])
                .max_height(max_body_h)
                .show(ui, |ui| {
                    ui.set_width(MODAL_WIDTH);
                    ui.add_enabled_ui(!is_running, |ui| {
                // Card 1: Output file
                export_card(ui, |ui| {
                    ui.label(
                        RichText::new(t.export_output_card)
                            .strong()
                            .size(12.0)
                            .color(ACCENT_PURPLE_LIGHT),
                    );
                    ui.add_space(4.0);

                    ui.label(RichText::new(t.export_video_title_label).size(11.5).color(TEXT_MUTED));
                    ui.add(
                        egui::TextEdit::singleline(&mut app.export_modal.video_title)
                            .desired_width(ui.available_width())
                            .hint_text(t.export_video_title_hint),
                    );

                    ui.add_space(6.0);
                    ui.label(RichText::new(t.export_folder_label).size(11.5).color(TEXT_MUTED));
                    ui.horizontal(|ui| {
                        let btn_reserve = 104.0;
                        let input_w = (ui.available_width() - btn_reserve).max(160.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut app.export_modal.output_dir)
                                .desired_width(input_w)
                                .hint_text(t.export_folder_hint),
                        );
                        if icon_text_button(ui, Icon::Folder, t.browse, true, false, false)
                            .clicked()
                        {
                            let mut dialog = rfd::FileDialog::new();
                            if !app.export_modal.output_dir.trim().is_empty() {
                                dialog = dialog.set_directory(app.export_modal.output_dir.trim());
                            }
                            if let Some(folder) = dialog.pick_folder() {
                                app.export_modal.output_dir = folder.to_string_lossy().into_owned();
                            }
                        }
                    });
                });

                let base_specs = app.project.primary_video_specs();

                // Card 2: Quality & encoding
                export_card(ui, |ui| {
                    ui.label(
                        RichText::new(t.export_quality_card)
                            .strong()
                            .size(12.0)
                            .color(ACCENT_PURPLE_LIGHT),
                    );
                    ui.add_space(6.0);

                    egui::Grid::new("export_video_grid")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .min_col_width(86.0)
                        .show(ui, |ui| {
                            // Format
                            ui.label(RichText::new(t.export_format).size(12.0).color(TEXT_MUTED));
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                for (fmt, lbl) in [
                                    (ExportFormat::Mp4H264, t.export_fmt_mp4_h264),
                                    (ExportFormat::Mp4Hevc, t.export_fmt_mp4_hevc),
                                    (ExportFormat::AudioMp3, t.export_fmt_mp3),
                                    (ExportFormat::AudioWav, t.export_fmt_wav),
                                ] {
                                    if option_pill(ui, lbl, app.export_modal.format == fmt).clicked()
                                    {
                                        app.export_modal.format = fmt;
                                    }
                                }
                            });
                            ui.end_row();

                            if !is_audio_only {
                                // Resolution
                                ui.label(RichText::new(t.export_resolution).size(12.0).color(TEXT_MUTED));
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                    let canvas_wh = (app.project.width, app.project.height);
                                    if app.project.custom_canvas
                                        && canvas_wh != (1920, 1080)
                                        && canvas_wh != (1280, 720)
                                    {
                                        let sel = app.export_modal.width == canvas_wh.0
                                            && app.export_modal.height == canvas_wh.1;
                                        if option_pill(
                                            ui,
                                            &format!(
                                                "{}x{} {}",
                                                canvas_wh.0, canvas_wh.1, t.export_canvas_suffix
                                            ),
                                            sel,
                                        )
                                        .clicked()
                                        {
                                            app.export_modal.width = canvas_wh.0;
                                            app.export_modal.height = canvas_wh.1;
                                        }
                                    }
                                    if let Some((bw, bh, _)) = base_specs {
                                        if (bw, bh) != (1920, 1080)
                                            && (bw, bh) != (1280, 720)
                                            && (!app.project.custom_canvas || (bw, bh) != canvas_wh)
                                        {
                                            let orig_selected = app.export_modal.width == bw
                                                && app.export_modal.height == bh;
                                            if option_pill(
                                                ui,
                                                &format!("{bw}x{bh} {}", t.export_original_suffix),
                                                orig_selected,
                                            )
                                            .clicked()
                                            {
                                                app.export_modal.width = bw;
                                                app.export_modal.height = bh;
                                            }
                                        }
                                    }
                                    let label_1080 = if base_specs
                                        .is_some_and(|(bw, bh, _)| bw == 1920 && bh == 1080)
                                    {
                                        format!("1920x1080 {}", t.export_original_suffix)
                                    } else {
                                        "1920x1080 (Full HD)".to_string()
                                    };
                                    if option_pill(
                                        ui,
                                        &label_1080,
                                        app.export_modal.width == 1920
                                            && app.export_modal.height == 1080,
                                    )
                                    .clicked()
                                    {
                                        app.export_modal.width = 1920;
                                        app.export_modal.height = 1080;
                                    }
                                    let label_720 = if base_specs
                                        .is_some_and(|(bw, bh, _)| bw == 1280 && bh == 720)
                                    {
                                        format!("1280x720 {}", t.export_original_suffix)
                                    } else {
                                        "1280x720 (HD)".to_string()
                                    };
                                    if option_pill(
                                        ui,
                                        &label_720,
                                        app.export_modal.width == 1280
                                            && app.export_modal.height == 720,
                                    )
                                    .clicked()
                                    {
                                        app.export_modal.width = 1280;
                                        app.export_modal.height = 720;
                                    }
                                });
                                ui.end_row();

                                // Frame rate
                                ui.label(RichText::new(t.export_framerate).size(12.0).color(TEXT_MUTED));
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                    let custom_base_fps = base_specs
                                        .map(|(_, _, f)| f)
                                        .filter(|&f| (f - 30.0).abs() >= 0.5 && (f - 60.0).abs() >= 0.5);
                                    if let Some(bfps) = custom_base_fps {
                                        if option_pill(
                                            ui,
                                            &format!("{} {}", format_fps_label(bfps), t.export_original_suffix),
                                            (app.export_modal.fps - bfps).abs() < 0.1,
                                        )
                                        .clicked()
                                        {
                                            app.export_modal.fps = bfps;
                                        }
                                    }
                                    let base_fps_30 = base_specs
                                        .map(|(_, _, f)| f)
                                        .filter(|&f| (f - 30.0).abs() < 0.5);
                                    let label_30 = if let Some(bfps) = base_fps_30 {
                                        format!("{} {}", format_fps_label(bfps), t.export_original_suffix)
                                    } else {
                                        "30 fps".to_string()
                                    };
                                    if option_pill(
                                        ui,
                                        &label_30,
                                        (app.export_modal.fps - 30.0).abs() < 0.5,
                                    )
                                    .clicked()
                                    {
                                        app.export_modal.fps = base_fps_30.unwrap_or(30.0);
                                    }
                                    let base_fps_60 = base_specs
                                        .map(|(_, _, f)| f)
                                        .filter(|&f| (f - 60.0).abs() < 0.5);
                                    let label_60 = if let Some(bfps) = base_fps_60 {
                                        format!("{} {}", format_fps_label(bfps), t.export_original_suffix)
                                    } else {
                                        "60 fps".to_string()
                                    };
                                    if option_pill(
                                        ui,
                                        &label_60,
                                        (app.export_modal.fps - 60.0).abs() < 0.5,
                                    )
                                    .clicked()
                                    {
                                        app.export_modal.fps = base_fps_60.unwrap_or(60.0);
                                    }
                                });
                                ui.end_row();

                                // Encoder
                                ui.label(RichText::new(t.export_encoder).size(12.0).color(TEXT_MUTED));
                                egui::ComboBox::from_id_salt("export_codec")
                                    .width(348.0)
                                    .selected_text(format_codec_label_for_format(
                                        &app.codec_display_label(app.export_modal.codec),
                                        app.export_modal.format,
                                    ))
                                    .show_ui(ui, |ui| {
                                        for (idx, gpu) in app.available_gpu_codecs.iter().enumerate() {
                                            let base_label = format_codec_label_for_format(
                                                &gpu.display_label,
                                                app.export_modal.format,
                                            );
                                            let label = if idx == 0 && app.available_gpu_codecs.len() > 1
                                            {
                                                format!("{} {}", base_label, t.export_recommended_suffix)
                                            } else {
                                                base_label
                                            };
                                            if ui
                                                .selectable_label(
                                                    app.export_modal.codec == gpu.codec,
                                                    label,
                                                )
                                                .clicked()
                                            {
                                                app.export_modal.codec = gpu.codec;
                                                app.export_modal.user_selected_cpu = false;
                                            }
                                        }
                                        if ui
                                            .selectable_label(
                                                app.export_modal.codec == ExportCodec::H264Cpu,
                                                format_codec_label_for_format(
                                                    ExportCodec::H264Cpu.display_name(),
                                                    app.export_modal.format,
                                                ),
                                            )
                                            .clicked()
                                        {
                                            app.export_modal.codec = ExportCodec::H264Cpu;
                                            app.export_modal.user_selected_cpu = true;
                                        }
                                    });
                                ui.end_row();

                                // Quality presets (hidden when Discord 20 MB cap overrides bitrate)
                                if !app.export_modal.discord_compress_20mb {
                                    ui.label(RichText::new(t.export_quality).size(12.0).color(TEXT_MUTED));
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                        for (crf_val, lbl) in [
                                            (18u8, t.export_quality_high),
                                            (22u8, t.export_quality_balanced),
                                            (28u8, t.export_quality_small),
                                        ] {
                                            if option_pill(
                                                ui,
                                                lbl,
                                                app.export_modal.crf == crf_val,
                                            )
                                            .clicked()
                                            {
                                                app.export_modal.crf = crf_val;
                                            }
                                        }
                                    });
                                    ui.end_row();
                                }
                            }
                        });

                    if !is_audio_only {
                        ui.add_space(6.0);
                        let hw_info = if let Some(best_gpu) = app.available_gpu_codecs.first() {
                            t.fmt_hw_detected(&best_gpu.display_label, app.cpu_threads)
                        } else {
                            t.fmt_hw_no_gpu(app.cpu_threads)
                        };
                        ui.label(RichText::new(hw_info).size(11.0).color(TEXT_MUTED));
                    }
                });

                // Card 3: Optimización para Discord (video formats only)
                if !is_audio_only {
                export_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.checkbox(&mut app.export_modal.discord_compress_20mb, "");
                        let (pkg_rect, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                        paint_icon(
                            ui.painter(),
                            pkg_rect,
                            Icon::Package,
                            if app.export_modal.discord_compress_20mb {
                                ACCENT_PURPLE_LIGHT
                            } else {
                                TEXT_MUTED
                            },
                        );
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(t.export_discord_label)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                )
                                .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            app.export_modal.discord_compress_20mb =
                                !app.export_modal.discord_compress_20mb;
                        }
                    });

                    if app.export_modal.discord_compress_20mb {
                        ui.add_space(4.0);
                        let total_secs = us_to_secs(total_dur_us);
                        if total_secs > 0.0 {
                            let plan = compute_target_size_plan(
                                20.0,
                                total_secs,
                                app.export_modal.width,
                                app.export_modal.height,
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(t.fmt_discord_plan(
                                        plan.video_kbps,
                                        plan.audio_kbps,
                                        plan.width,
                                        plan.height,
                                    ))
                                    .size(11.5)
                                    .color(ACCENT_PURPLE_LIGHT),
                                )
                                .wrap(),
                            );
                        } else {
                            ui.label(
                                RichText::new(t.export_discord_empty_hint)
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                        }
                    }
                });
                }

                // Card 4: Export scope
                export_card(ui, |ui| {
                    ui.label(
                        RichText::new(t.export_scope_label)
                            .strong()
                            .size(12.0)
                            .color(ACCENT_PURPLE_LIGHT),
                    );
                    ui.add_space(6.0);

                    let pill_clip_id = match app.export_modal.scope {
                        ExportScope::SelectedClip { clip_id, .. } => Some(clip_id),
                        _ => app
                            .selected_clip_id
                            .filter(|&id| app.project.find_clip(id).is_some()),
                    };

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        if option_pill(
                            ui,
                            t.export_scope_full,
                            matches!(app.export_modal.scope, ExportScope::FullTimeline),
                        )
                        .clicked()
                        {
                            app.export_modal.scope = ExportScope::FullTimeline;
                        }
                        if option_pill_enabled(
                            ui,
                            t.export_scope_range,
                            matches!(app.export_modal.scope, ExportScope::InOutRange),
                            active_range.is_some(),
                        )
                        .on_disabled_hover_text(t.export_scope_range_empty_tip)
                        .clicked()
                        {
                            app.export_modal.scope = ExportScope::InOutRange;
                        }
                        if option_pill_enabled(
                            ui,
                            t.export_scope_clip,
                            matches!(app.export_modal.scope, ExportScope::SelectedClip { .. }),
                            pill_clip_id.is_some(),
                        )
                        .clicked()
                        {
                            if let Some(cid) = pill_clip_id {
                                let keep_isolated = match app.export_modal.scope {
                                    ExportScope::SelectedClip { clip_id, isolated }
                                        if clip_id == cid =>
                                    {
                                        isolated
                                    }
                                    _ => false,
                                };
                                app.export_modal.scope = ExportScope::SelectedClip {
                                    clip_id: cid,
                                    isolated: keep_isolated,
                                };
                            }
                        }
                    });

                    match app.export_modal.scope {
                        ExportScope::FullTimeline => {}
                        ExportScope::InOutRange => {
                            if let Some((rin, rout)) = active_range {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{} – {}",
                                        format_timecode(rin, app.project.fps),
                                        format_timecode(rout, app.project.fps)
                                    ))
                                    .monospace()
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                                );
                            }
                        }
                        ExportScope::SelectedClip { clip_id, isolated } => {
                            let clip_info = app
                                .project
                                .find_clip(clip_id)
                                .map(|(_, c)| (c.label.clone(), c.duration_us));
                            if let Some((clip_label, clip_dur_us)) = clip_info {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(clip_label)
                                                .size(11.5)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .truncate(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "· {}",
                                            format_timecode(clip_dur_us, app.project.fps)
                                        ))
                                        .monospace()
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                    );
                                });
                                let mut iso_flag = isolated;
                                if ui
                                    .checkbox(
                                        &mut iso_flag,
                                        RichText::new(t.export_scope_isolated)
                                            .size(11.5)
                                            .color(TEXT_PRIMARY),
                                    )
                                    .changed()
                                {
                                    app.export_modal.scope = ExportScope::SelectedClip {
                                        clip_id,
                                        isolated: iso_flag,
                                    };
                                }
                            }
                        }
                    }
                });
                    });
                });

            if let Some(prev) = reset_on_edit_snapshot {
                let current = (
                    app.export_modal.video_title.clone(),
                    app.export_modal.output_dir.clone(),
                    app.export_modal.width,
                    app.export_modal.height,
                    app.export_modal.fps.to_bits(),
                    app.export_modal.codec,
                    app.export_modal.format,
                    app.export_modal.crf,
                    app.export_modal.discord_compress_20mb,
                    app.export_modal.scope,
                );
                if current != prev {
                    app.export_modal.state = ExportState::Idle;
                    is_asking_cpu = false;
                }
            }

            let done_output_path = match &app.export_modal.state {
                ExportState::Done { output_path, .. } => Some(output_path.clone()),
                _ => None,
            };

            // Status section
            match &app.export_modal.state {
                ExportState::Idle => {
                    let hint = app
                        .export_modal
                        .resolved_output_path()
                        .map(|p| t.fmt_export_dest(&p.display().to_string()))
                        .unwrap_or_else(|| t.export_idle_default_hint.to_string());
                    ui.add(
                        egui::Label::new(RichText::new(hint).size(11.0).color(TEXT_MUTED)).wrap(),
                    );
                }
                ExportState::Running { progress } => {
                    Frame::NONE
                        .fill(BG_DARKEST)
                        .stroke(Stroke::new(1.0_f32, ACCENT_PURPLE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(&progress.status)
                                    .strong()
                                    .size(12.0)
                                    .color(ACCENT_PURPLE_LIGHT),
                            );
                            ui.add_space(4.0);
                            ui.add(
                                ProgressBar::new(progress.fraction)
                                    .fill(ACCENT_PURPLE)
                                    .show_percentage()
                                    .animate(true),
                            );
                        });
                }
                ExportState::Done {
                    output_path,
                    file_size_bytes,
                } => {
                    let size_suffix = file_size_bytes
                        .map(|b| format!(" · {:.2} MB", b as f64 / 1_000_000.0))
                        .unwrap_or_default();
                    Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(46, 196, 146, 22))
                        .stroke(Stroke::new(1.0_f32, SUCCESS))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                paint_icon(ui.painter(), ir, Icon::CheckCircle, SUCCESS);
                                ui.label(
                                    RichText::new(t.fmt_export_done(&size_suffix))
                                        .strong()
                                        .size(12.5)
                                        .color(SUCCESS),
                                );
                            });
                            ui.add_space(2.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(output_path.display().to_string())
                                        .size(11.0)
                                        .color(TEXT_PRIMARY),
                                )
                                .wrap(),
                            );
                        });
                }
                ExportState::Cancelled => {
                    Frame::NONE
                        .fill(BG_DARKEST)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(t.export_cancelled_msg)
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                }
                ExportState::GpuUnavailableAskCpu { reason } => {
                    let warn_col = Color32::from_rgb(240, 180, 41);
                    Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(240, 180, 41, 22))
                        .stroke(Stroke::new(1.0_f32, warn_col))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                paint_icon(ui.painter(), ir, Icon::XCircle, warn_col);
                                ui.label(
                                    RichText::new(t.export_gpu_failed_title)
                                        .strong()
                                        .color(warn_col),
                                );
                            });
                            ui.add(
                                egui::Label::new(RichText::new(reason).size(11.0).color(TEXT_MUTED))
                                    .wrap(),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(if app.export_modal.format == ExportFormat::Mp4Hevc {
                                    t.export_gpu_ask_cpu_hevc
                                } else {
                                    t.export_gpu_ask_cpu
                                })
                                .color(TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if icon_text_button(
                                    ui,
                                    Icon::Export,
                                    t.export_confirm_cpu,
                                    true,
                                    false,
                                    true,
                                )
                                .clicked()
                                {
                                    confirm_cpu = true;
                                }
                                if ui.add(Button::new(t.cancel)).clicked() {
                                    cancel_cpu_prompt = true;
                                }
                            });
                        });
                }
                ExportState::Error(err) => {
                    Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(239, 83, 80, 22))
                        .stroke(Stroke::new(1.0_f32, ERROR))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                paint_icon(ui.painter(), ir, Icon::XCircle, ERROR);
                                ui.label(
                                    RichText::new(t.export_error_title)
                                        .strong()
                                        .color(ERROR),
                                );
                            });
                            ui.add_space(3.0);
                            ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err).size(11.0).color(TEXT_PRIMARY),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                }
            }

            ui.separator();
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 28.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if is_running {
                        if ui
                            .add(
                                Button::new(
                                    RichText::new(t.cancel)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(185, 58, 58))
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                        {
                            app.cancel_export();
                        }
                    } else if let Some(ref path) = done_output_path {
                        if icon_text_button(
                            ui,
                            Icon::Folder,
                            t.export_open_folder,
                            true,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            open_export_folder(path);
                        }
                    } else if icon_text_button(
                        ui,
                        Icon::Export,
                        t.export_start_btn,
                        !is_asking_cpu,
                        false,
                        true,
                    )
                    .clicked()
                    {
                        app.start_export();
                    }
                    if ui.add_enabled(!is_running, Button::new(t.close)).clicked() {
                        app.export_modal.open = false;
                    }
                },
            );
        });

    if confirm_cpu {
        app.confirm_export_with_cpu();
    } else if cancel_cpu_prompt {
        app.export_modal.state = ExportState::Idle;
    }

    if !is_open && !is_running {
        app.export_modal.open = false;
    }
}
