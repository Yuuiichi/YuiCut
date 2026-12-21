use crate::state::{PreviewClipDrag, PreviewTextDrag, PreviewTextEdit, YuiCutApp};
use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_HOVER, ACCENT_PURPLE_LIGHT, BG_CARD, BG_DARKEST, BORDER_SUBTLE,
    TEXT_MUTED, TEXT_PRIMARY,
};
use crate::ui::icons::{icon_button, icon_text_button, paint_icon, Icon};
use egui::{
    Align2, Color32, Context, CornerRadius, FontFamily, FontId, Frame, Margin, Pos2, Rect,
    RichText, Sense, Stroke, Vec2,
};
use yuicut_core::{
    active_visual_clips_at, format_timecode, ClipContent, ClipTransform, TextStyle, TrackKind,
};

struct TextBoxLayout {
    clip_id: uuid::Uuid,
    track_index: usize,
    text_pos: Pos2,
    text_size: Vec2,
    hit_rect: Rect,
}

fn transformed_quad_corners(
    vp_rect: Rect,
    tex_size: Vec2,
    tr: &ClipTransform,
) -> [Pos2; 4] {
    let vp_w = vp_rect.width().max(1.0);
    let vp_h = vp_rect.height().max(1.0);
    let tex_aspect = tex_size.x.max(1.0) / tex_size.y.max(1.0);
    let (fit_w, fit_h) = if vp_w / vp_h > tex_aspect {
        (vp_h * tex_aspect, vp_h)
    } else {
        (vp_w, vp_w / tex_aspect)
    };
    let (cl, cr, ct, cb) = tr.clamped_crop();
    let base_w = fit_w * (1.0 - cl - cr);
    let base_h = fit_h * (1.0 - ct - cb);
    let s = tr.scale.clamp(0.1, 4.0);
    let hw = (base_w * s) * 0.5;
    let hh = (base_h * s) * 0.5;
    let center = Pos2::new(
        vp_rect.center().x + tr.pos_x.clamp(-1.0, 1.0) * vp_w,
        vp_rect.center().y + tr.pos_y.clamp(-1.0, 1.0) * vp_h,
    );
    let rad = tr.rotation_deg.to_radians();
    let (sin_r, cos_r) = rad.sin_cos();
    let rot = |dx: f32, dy: f32| -> Pos2 {
        Pos2::new(
            center.x + dx * cos_r - dy * sin_r,
            center.y + dx * sin_r + dy * cos_r,
        )
    };
    [
        rot(-hw, -hh), // top-left
        rot(hw, -hh),  // top-right
        rot(hw, hh),   // bottom-right
        rot(-hw, hh),  // bottom-left
    ]
}

fn measure_text_box(
    painter: &egui::Painter,
    vp_rect: Rect,
    scale_factor: f32,
    clip_id: uuid::Uuid,
    track_index: usize,
    style: &TextStyle,
    font_family: FontFamily,
) -> TextBoxLayout {
    let font_px = (style.font_size * scale_factor).max(10.0);
    let font_id = FontId::new(font_px, font_family);
    let galley = painter.layout_no_wrap(style.text.clone(), font_id, Color32::WHITE);
    let text_size = galley.size();
    let x = vp_rect.left() + (vp_rect.width() - text_size.x) * style.pos_x.clamp(0.0, 1.0);
    let y = vp_rect.top() + (vp_rect.height() - text_size.y) * style.pos_y.clamp(0.0, 1.0);
    let text_pos = Pos2::new(x, y);
    let pad_box = (14.0 * scale_factor).max(4.0);
    let hit_pad = if style.bg_enabled { pad_box.max(6.0) } else { 6.0 };
    let hit_rect = Rect::from_min_size(text_pos, text_size).expand(hit_pad);
    TextBoxLayout {
        clip_id,
        track_index,
        text_pos,
        text_size,
        hit_rect,
    }
}

pub fn show_preview_panel(app: &mut YuiCutApp, ui: &mut egui::Ui, ctx: &Context) {
    app.update_vu_levels(ctx);
    let t = app.t();
    let active_clips = app.sync_preview_frames(ctx);
    let total_us = app.project.total_duration_us();
    let fps = app.project.fps;

    // Pre-resolve custom font families for active text clips before borrowing painter/project
    let mut text_font_families: std::collections::HashMap<uuid::Uuid, FontFamily> =
        std::collections::HashMap::new();
    if active_clips.iter().any(|c| c.track_kind == TrackKind::Text) {
        for item in &active_clips {
            if let ClipContent::Text(ref style) = item.clip.content {
                let fam = app.font_family_for_path(ctx, style.font_path.as_deref());
                text_font_families.insert(item.clip.id, fam);
            }
        }
    }

    ui.vertical(|ui| {
        // Reserve bottom 46px for transport controls
        let avail = ui.available_size();
        let canvas_h = (avail.y - 46.0).max(160.0);
        let canvas_w = avail.x.max(240.0);

        let (outer_rect, _) =
            ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), egui::Sense::hover());
        let painter = ui.painter_at(outer_rect);
        painter.rect_filled(outer_rect, CornerRadius::same(6), BG_DARKEST);

        // Compute 16:9 (or project aspect) video viewport centered inside outer_rect
        let proj_aspect = app.project.width as f32 / app.project.height.max(1) as f32;
        let pad = 12.0;
        let inner_w = (outer_rect.width() - pad * 2.0).max(64.0);
        let inner_h = (outer_rect.height() - pad * 2.0).max(64.0);

        let (vp_w, vp_h) = if inner_w / inner_h > proj_aspect {
            (inner_h * proj_aspect, inner_h)
        } else {
            (inner_w, inner_w / proj_aspect)
        };

        let vp_rect = Rect::from_center_size(outer_rect.center(), Vec2::new(vp_w, vp_h));
        let vp_resp = ui.interact(
            vp_rect,
            ui.make_persistent_id("preview_video_viewport"),
            Sense::click_and_drag(),
        );
        painter.rect_filled(vp_rect, CornerRadius::ZERO, Color32::BLACK);
        let vp_painter = painter.with_clip_rect(vp_rect);

        // 0. Empty state placeholder
        if active_clips.is_empty() {
            let center = vp_rect.center();
            let icon_rect =
                Rect::from_center_size(Pos2::new(center.x, center.y - 24.0), Vec2::splat(28.0));
            paint_icon(&vp_painter, icon_rect, Icon::Film, TEXT_MUTED);
            vp_painter.text(
                Pos2::new(center.x, center.y + 4.0),
                Align2::CENTER_CENTER,
                t.preview_empty_title,
                FontId::proportional(13.0),
                TEXT_MUTED,
            );
            vp_painter.text(
                Pos2::new(center.x, center.y + 22.0),
                Align2::CENTER_CENTER,
                t.preview_empty_sub,
                FontId::proportional(11.5),
                TEXT_MUTED,
            );
        }

        // 1. Handle pointer interaction for text inline-edit, text drag, and video/image clip drag
        let scale_factor = vp_rect.height() / 1080.0;
        let (primary_pressed, primary_down, primary_double_clicked, latest_pos, hover_pos, shift) =
            ctx.input(|i| {
                (
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.pointer.button_double_clicked(egui::PointerButton::Primary),
                    i.pointer.latest_pos(),
                    i.pointer.hover_pos(),
                    i.modifiers.shift,
                )
            });

        // Clear inline editor if clip is missing, locked, hidden at playhead, or playback starts
        if app.is_playing {
            if let Some(edit) = app.editing_preview_text.take() {
                ctx.memory_mut(|m| {
                    m.surrender_focus(egui::Id::new(("preview_text_editor_field", edit.clip_id)));
                });
            }
        } else if let Some(edit_id) = app.editing_preview_text.as_ref().map(|e| e.clip_id) {
            let valid = app.project.find_clip(edit_id).is_some_and(|(ti, clip)| {
                !app.project.tracks[ti].locked
                    && !app.project.tracks[ti].hidden
                    && clip.is_text()
                    && clip.contains_time(app.playhead_us)
            });
            if !valid {
                app.editing_preview_text = None;
                ctx.memory_mut(|m| {
                    m.surrender_focus(egui::Id::new(("preview_text_editor_field", edit_id)));
                });
            }
        }

        let modal_open = app.export_modal.open
            || app.preferences_modal_open
            || app.help_modal_open
            || app.pending_confirm.is_some()
            || app.pending_autosave_recovery;
        let mut just_started_editing = false;
        if primary_double_clicked
            && !ctx.memory(|m| m.any_popup_open())
            && !modal_open
        {
            if let Some(pos) = latest_pos {
                if vp_rect.contains(pos) {
                    let mut hit: Option<TextBoxLayout> = None;
                    for item in active_clips.iter().rev() {
                        if item.track_kind != TrackKind::Text {
                            continue;
                        }
                        let ClipContent::Text(style) = &item.clip.content else {
                            continue;
                        };
                        if style.text.is_empty() {
                            continue;
                        }
                        let fam = text_font_families
                            .get(&item.clip.id)
                            .cloned()
                            .unwrap_or(FontFamily::Proportional);
                        let layout = measure_text_box(
                            &vp_painter,
                            vp_rect,
                            scale_factor,
                            item.clip.id,
                            item.track_index,
                            style,
                            fam,
                        );
                        if layout.hit_rect.contains(pos) {
                            hit = Some(layout);
                            break;
                        }
                    }
                    if let Some(layout) = hit {
                        if !app.project.tracks[layout.track_index].locked {
                            app.stop_playback();
                            app.preview_text_drag = None;
                            app.preview_clip_drag = None;
                            app.select_single_clip(layout.clip_id);
                            app.editing_preview_text = Some(PreviewTextEdit {
                                clip_id: layout.clip_id,
                                snapshot_pushed: false,
                                request_focus: true,
                            });
                            just_started_editing = true;
                        }
                    }
                }
            }
        }

        if primary_pressed
            && !primary_double_clicked
            && !just_started_editing
            && app.editing_preview_text.is_none()
            && !ctx.memory(|m| m.any_popup_open())
            && !modal_open
            && vp_resp.is_pointer_button_down_on()
        {
            if let Some(pos) = latest_pos {
                let mut hit: Option<TextBoxLayout> = None;
                for item in active_clips.iter().rev() {
                    if item.track_kind != TrackKind::Text {
                        continue;
                    }
                    let ClipContent::Text(style) = &item.clip.content else {
                        continue;
                    };
                    if style.text.is_empty() {
                        continue;
                    }
                    let fam = text_font_families
                        .get(&item.clip.id)
                        .cloned()
                        .unwrap_or(FontFamily::Proportional);
                    let layout = measure_text_box(
                        &vp_painter,
                        vp_rect,
                        scale_factor,
                        item.clip.id,
                        item.track_index,
                        style,
                        fam,
                    );
                    if layout.hit_rect.contains(pos) {
                        hit = Some(layout);
                        break;
                    }
                }
                if let Some(layout) = hit {
                    app.select_single_clip(layout.clip_id);
                    app.preview_clip_drag = None;
                    if !app.project.tracks[layout.track_index].locked {
                        app.preview_text_drag = Some(PreviewTextDrag {
                            clip_id: layout.clip_id,
                            grab_offset: pos - layout.text_pos,
                            snapshot_pushed: false,
                        });
                    }
                } else if let Some(sel_id) = app.selected_clip_id {
                    // Drag selected video/image clip when clicking outside text overlays
                    if let Some(item) = active_clips
                        .iter()
                        .rev()
                        .find(|c| c.clip.id == sel_id && c.track_kind == TrackKind::Video)
                    {
                        if !app.project.tracks[item.track_index].locked {
                            app.preview_clip_drag = Some(PreviewClipDrag {
                                clip_id: sel_id,
                                start_mouse: pos,
                                start_pos_x: item.clip.transform.pos_x,
                                start_pos_y: item.clip.transform.pos_y,
                                snapshot_pushed: false,
                            });
                        }
                    }
                }
            }
        }

        let mut drag_snap_v = false;
        let mut drag_snap_h = false;
        let mut drag_tooltip: Option<(Pos2, String)> = None;

        if primary_down {
            if let Some(mut drag) = app.preview_text_drag.take() {
                if let Some(pos) = latest_pos {
                    let drag_info = app.project.find_clip(drag.clip_id).and_then(|(ti, clip)| {
                        if app.project.tracks[ti].locked {
                            return None;
                        }
                        if let ClipContent::Text(style) = &clip.content {
                            let fam = text_font_families
                                .get(&clip.id)
                                .cloned()
                                .unwrap_or(FontFamily::Proportional);
                            let layout = measure_text_box(
                                &vp_painter,
                                vp_rect,
                                scale_factor,
                                clip.id,
                                ti,
                                style,
                                fam,
                            );
                            Some(layout.text_size)
                        } else {
                            None
                        }
                    });
                    if let Some(text_size) = drag_info {
                        if !drag.snapshot_pushed {
                            app.push_undo_snapshot();
                            drag.snapshot_pushed = true;
                        }
                        let desired = pos - drag.grab_offset;
                        let mut new_x = if vp_rect.width() > text_size.x + 1.0 {
                            ((desired.x - vp_rect.left()) / (vp_rect.width() - text_size.x))
                                .clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        let mut new_y = if vp_rect.height() > text_size.y + 1.0 {
                            ((desired.y - vp_rect.top()) / (vp_rect.height() - text_size.y))
                                .clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        if app.snap_enabled && !shift {
                            if (new_x - 0.5).abs() < 0.015 {
                                new_x = 0.5;
                                drag_snap_v = true;
                            }
                            if (new_y - 0.5).abs() < 0.015 {
                                new_y = 0.5;
                                drag_snap_h = true;
                            }
                        }
                        if let Some((_, clip_mut)) = app.project.find_clip_mut(drag.clip_id) {
                            if let ClipContent::Text(ref mut style) = clip_mut.content {
                                style.pos_x = new_x;
                                style.pos_y = new_y;
                            }
                        }
                        app.preview_text_drag = Some(drag);
                        drag_tooltip = Some((
                            pos,
                            format!("X: {:.0}% · Y: {:.0}%", new_x * 100.0, new_y * 100.0),
                        ));
                    }
                }
            } else if let Some(mut cdrag) = app.preview_clip_drag.take() {
                if let Some(pos) = latest_pos {
                    let can_drag = app
                        .project
                        .find_clip(cdrag.clip_id)
                        .is_some_and(|(ti, _)| !app.project.tracks[ti].locked);
                    if can_drag {
                        let delta = pos - cdrag.start_mouse;
                        if !cdrag.snapshot_pushed && delta.length() > 1.5 {
                            app.push_undo_snapshot();
                            cdrag.snapshot_pushed = true;
                        }
                        let mut new_x = (cdrag.start_pos_x + delta.x / vp_w.max(1.0)).clamp(-1.0, 1.0);
                        let mut new_y = (cdrag.start_pos_y + delta.y / vp_h.max(1.0)).clamp(-1.0, 1.0);
                        if app.snap_enabled && !shift {
                            if new_x.abs() < 0.015 {
                                new_x = 0.0;
                                drag_snap_v = true;
                            }
                            if new_y.abs() < 0.015 {
                                new_y = 0.0;
                                drag_snap_h = true;
                            }
                        }
                        if let Some((_, clip_mut)) = app.project.find_clip_mut(cdrag.clip_id) {
                            clip_mut.transform.pos_x = new_x;
                            clip_mut.transform.pos_y = new_y;
                        }
                        if cdrag.snapshot_pushed {
                            drag_tooltip = Some((
                                pos,
                                format!("X: {:+.0}% · Y: {:+.0}%", new_x * 100.0, new_y * 100.0),
                            ));
                        }
                        app.preview_clip_drag = Some(cdrag);
                    }
                }
            }
        } else {
            app.preview_text_drag = None;
            app.preview_clip_drag = None;
        }

        let active_clips = if app.preview_text_drag.is_some() || app.preview_clip_drag.is_some() {
            active_visual_clips_at(&app.project, app.playhead_us)
        } else {
            active_clips
        };

        // 2. Render all active Video/Image layers bottom-to-top using Mesh (supports opacity, scale, pos, flip UV, rotation)
        for item in &active_clips {
            if item.track_kind != TrackKind::Video {
                continue;
            }
            let Some(pt) = app.preview_textures.get(&item.clip.id) else {
                continue;
            };
            let Some(tex) = pt.texture() else {
                continue;
            };
            let eff_a = item.effective_opacity.clamp(0.0, 1.0);
            if eff_a <= 0.002 {
                continue;
            }
            let alpha = (eff_a * 255.0).round() as u8;
            let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
            let tr = &item.clip.transform;
            let corners = transformed_quad_corners(vp_rect, tex.size_vec2(), tr);

            let (cl, cr, ct, cb) = tr.clamped_crop();
            let (u0, u1) = if tr.flip_h { (1.0 - cr, cl) } else { (cl, 1.0 - cr) };
            let (v0, v1) = if tr.flip_v { (1.0 - cb, ct) } else { (ct, 1.0 - cb) };
            let uvs = [
                Pos2::new(u0, v0),
                Pos2::new(u1, v0),
                Pos2::new(u1, v1),
                Pos2::new(u0, v1),
            ];

            let mut mesh = egui::Mesh::with_texture(tex.id());
            for i in 0..4 {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: corners[i],
                    uv: uvs[i],
                    color: tint,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            vp_painter.add(mesh);

            let is_dragging_clip = app
                .preview_clip_drag
                .as_ref()
                .is_some_and(|d| d.clip_id == item.clip.id);
            let is_selected_clip = app.selected_clip_id == Some(item.clip.id);
            if !app.is_playing
                && (is_dragging_clip || (is_selected_clip && !tr.is_identity()))
            {
                let stroke = Stroke::new(1.5_f32, ACCENT_PURPLE_LIGHT);
                vp_painter.add(egui::Shape::closed_line(corners.to_vec(), stroke));
            }
        }

        if drag_snap_v {
            vp_painter.line_segment(
                [
                    Pos2::new(vp_rect.center().x, vp_rect.top()),
                    Pos2::new(vp_rect.center().x, vp_rect.bottom()),
                ],
                Stroke::new(1.0_f32, ACCENT_PURPLE_LIGHT),
            );
        }
        if drag_snap_h {
            vp_painter.line_segment(
                [
                    Pos2::new(vp_rect.left(), vp_rect.center().y),
                    Pos2::new(vp_rect.right(), vp_rect.center().y),
                ],
                Stroke::new(1.0_f32, ACCENT_PURPLE_LIGHT),
            );
        }

        // 3. Render advanced Text / Title overlays (font, shadow, 8-offset outline, background, live fades)
        struct MeasuredTextOverlay {
            clip_id: uuid::Uuid,
            track_index: usize,
            text_pos: Pos2,
            text_size: Vec2,
            hit_rect: Rect,
            pad_box: f32,
            effective_opacity: f32,
            bg_enabled: bool,
            bg_color: [u8; 4],
            text_color: Color32,
            galley: std::sync::Arc<egui::Galley>,
            outline_galley: Option<std::sync::Arc<egui::Galley>>,
            outline_radius: f32,
            outline_color: Color32,
            shadow_galley: Option<std::sync::Arc<egui::Galley>>,
            shadow_offset: Vec2,
            shadow_color: Color32,
        }

        let editing_clip_id = app.editing_preview_text.as_ref().map(|e| e.clip_id);
        let pad_box = (14.0 * scale_factor).max(4.0);
        let mut measured_texts: Vec<MeasuredTextOverlay> = Vec::new();

        for item in &active_clips {
            if item.track_kind != TrackKind::Text || editing_clip_id == Some(item.clip.id) {
                continue;
            }
            let ClipContent::Text(style) = &item.clip.content else {
                continue;
            };
            if style.text.is_empty() {
                continue;
            }
            let eff_a = item.effective_opacity.clamp(0.0, 1.0);
            let font_px = (style.font_size * scale_factor).max(10.0);
            let fam = text_font_families
                .get(&item.clip.id)
                .cloned()
                .unwrap_or(FontFamily::Proportional);
            let font_id = FontId::new(font_px, fam);
            let text_alpha = ((style.color[3] as f32) * eff_a).round() as u8;
            let text_color = Color32::from_rgba_unmultiplied(
                style.color[0],
                style.color[1],
                style.color[2],
                text_alpha,
            );
            let galley = vp_painter.layout_no_wrap(style.text.clone(), font_id.clone(), text_color);
            let text_size = galley.size();

            let (outline_galley, outline_radius, outline_color) = if style.outline_width > 0.05 {
                let oa = ((style.outline_color[3] as f32) * eff_a).round() as u8;
                let oc = Color32::from_rgba_unmultiplied(
                    style.outline_color[0],
                    style.outline_color[1],
                    style.outline_color[2],
                    oa,
                );
                let og = vp_painter.layout_no_wrap(style.text.clone(), font_id.clone(), oc);
                (Some(og), (style.outline_width * scale_factor).max(1.0), oc)
            } else {
                (None, 0.0, Color32::TRANSPARENT)
            };

            let (shadow_galley, shadow_offset, shadow_color) = if style.shadow_enabled {
                let sa = ((style.shadow_color[3] as f32) * eff_a).round() as u8;
                let sc = Color32::from_rgba_unmultiplied(
                    style.shadow_color[0],
                    style.shadow_color[1],
                    style.shadow_color[2],
                    sa,
                );
                let sg = vp_painter.layout_no_wrap(style.text.clone(), font_id, sc);
                let off = Vec2::new(
                    style.shadow_offset[0] * scale_factor,
                    style.shadow_offset[1] * scale_factor,
                );
                (Some(sg), off, sc)
            } else {
                (None, Vec2::ZERO, Color32::TRANSPARENT)
            };

            let x = vp_rect.left() + (vp_rect.width() - text_size.x) * style.pos_x.clamp(0.0, 1.0);
            let y = vp_rect.top() + (vp_rect.height() - text_size.y) * style.pos_y.clamp(0.0, 1.0);
            let text_pos = Pos2::new(x, y);
            let hit_pad = if style.bg_enabled { pad_box.max(6.0) } else { 6.0 };
            let hit_rect = Rect::from_min_size(text_pos, text_size).expand(hit_pad);
            measured_texts.push(MeasuredTextOverlay {
                clip_id: item.clip.id,
                track_index: item.track_index,
                text_pos,
                text_size,
                hit_rect,
                pad_box,
                effective_opacity: item.effective_opacity,
                bg_enabled: style.bg_enabled,
                bg_color: style.bg_color,
                text_color,
                galley,
                outline_galley,
                outline_radius,
                outline_color,
                shadow_galley,
                shadow_offset,
                shadow_color,
            });
        }

        let hovered_text: Option<(uuid::Uuid, bool)> =
            if app.preview_text_drag.is_none()
                && app.preview_clip_drag.is_none()
                && editing_clip_id.is_none()
            {
                hover_pos.and_then(|hp| {
                    measured_texts
                        .iter()
                        .rev()
                        .find(|m| m.hit_rect.contains(hp))
                        .map(|m| (m.clip_id, app.project.tracks[m.track_index].locked))
                })
            } else {
                None
            };

        for m in &measured_texts {
            if m.effective_opacity > 0.005 {
                let eff_a = m.effective_opacity.clamp(0.0, 1.0);
                if m.bg_enabled {
                    let bg_alpha = ((m.bg_color[3] as f32) * eff_a).round() as u8;
                    let bg_col = Color32::from_rgba_unmultiplied(
                        m.bg_color[0],
                        m.bg_color[1],
                        m.bg_color[2],
                        bg_alpha,
                    );
                    let bg_rect = Rect::from_min_size(m.text_pos, m.text_size).expand(m.pad_box);
                    vp_painter.rect_filled(bg_rect, CornerRadius::same(4), bg_col);
                }

                if let Some(ref sg) = m.shadow_galley {
                    vp_painter.galley(m.text_pos + m.shadow_offset, sg.clone(), m.shadow_color);
                }

                if let Some(ref og) = m.outline_galley {
                    for k in 0..8 {
                        let angle = (k as f32) * std::f32::consts::FRAC_PI_4;
                        let off = Vec2::new(angle.cos(), angle.sin()) * m.outline_radius;
                        vp_painter.galley(m.text_pos + off, og.clone(), m.outline_color);
                    }
                }

                vp_painter.galley(m.text_pos, m.galley.clone(), m.text_color);
            }

            let is_dragging_this = app
                .preview_text_drag
                .as_ref()
                .is_some_and(|d| d.clip_id == m.clip_id);
            let is_selected = app.selected_clip_id == Some(m.clip_id);
            let is_hovered_top = hovered_text.is_some_and(|(id, _)| id == m.clip_id);

            if is_dragging_this || ((is_selected || is_hovered_top) && !app.is_playing) {
                if is_dragging_this || is_selected {
                    vp_painter.rect_stroke(
                        m.hit_rect,
                        CornerRadius::same(3),
                        Stroke::new(1.5_f32, ACCENT_PURPLE_LIGHT),
                        egui::StrokeKind::Inside,
                    );
                    for corner in [
                        m.hit_rect.left_top(),
                        m.hit_rect.right_top(),
                        m.hit_rect.left_bottom(),
                        m.hit_rect.right_bottom(),
                    ] {
                        let c_rect = Rect::from_center_size(corner, Vec2::splat(5.0));
                        vp_painter.rect_filled(c_rect, CornerRadius::same(1), Color32::WHITE);
                        vp_painter.rect_stroke(
                            c_rect,
                            CornerRadius::same(1),
                            Stroke::new(1.0_f32, ACCENT_PURPLE),
                            egui::StrokeKind::Outside,
                        );
                    }
                } else {
                    vp_painter.rect_stroke(
                        m.hit_rect,
                        CornerRadius::same(3),
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(184, 132, 255, 160)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }

        if let Some((pos, label)) = drag_tooltip {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            let tip_painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("preview_drag_tooltip"),
            ));
            let galley =
                tip_painter.layout_no_wrap(label, FontId::proportional(11.5), TEXT_PRIMARY);
            let tip_rect = Rect::from_min_size(
                pos + Vec2::new(12.0, -24.0),
                galley.size() + Vec2::new(14.0, 8.0),
            );
            tip_painter.rect_filled(tip_rect, CornerRadius::same(4), BG_DARKEST);
            tip_painter.rect_stroke(
                tip_rect,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, ACCENT_PURPLE_LIGHT),
                egui::StrokeKind::Inside,
            );
            tip_painter.galley(
                tip_rect.min + Vec2::new(7.0, 4.0),
                galley,
                TEXT_PRIMARY,
            );
        } else if let Some((_, locked)) = hovered_text {
            if !locked && !app.is_playing {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
        }

        // Inline TextEdit overlay when user double-clicks a text block in the preview
        if let Some(mut edit) = app.editing_preview_text.take() {
            let clip_style = app.project.find_clip(edit.clip_id).and_then(|(ti, clip)| {
                if let ClipContent::Text(style) = &clip.content {
                    Some((ti, style.clone()))
                } else {
                    None
                }
            });
            if let Some((ti, style)) = clip_style {
                let fam = text_font_families
                    .get(&edit.clip_id)
                    .cloned()
                    .unwrap_or(FontFamily::Proportional);
                let mut measure_style = style.clone();
                if measure_style.text.is_empty() {
                    measure_style.text = " ".into();
                }
                let layout = measure_text_box(
                    &vp_painter,
                    vp_rect,
                    scale_factor,
                    edit.clip_id,
                    ti,
                    &measure_style,
                    fam.clone(),
                );
                let font_px = (style.font_size * scale_factor).max(12.0);
                let bounds = vp_rect.shrink(4.0);
                let edit_w = (layout.text_size.x + 32.0)
                    .clamp(150.0, bounds.width().max(150.0))
                    .min(bounds.width().max(40.0));
                let edit_h = (layout.text_size.y + 16.0)
                    .clamp(font_px + 16.0, bounds.height().max(font_px + 16.0))
                    .min(bounds.height().max(24.0));
                let mut edit_rect =
                    Rect::from_center_size(layout.hit_rect.center(), Vec2::new(edit_w, edit_h));
                if edit_rect.left() < bounds.left() {
                    edit_rect =
                        edit_rect.translate(Vec2::new(bounds.left() - edit_rect.left(), 0.0));
                } else if edit_rect.right() > bounds.right() {
                    edit_rect =
                        edit_rect.translate(Vec2::new(bounds.right() - edit_rect.right(), 0.0));
                }
                if edit_rect.top() < bounds.top() {
                    edit_rect =
                        edit_rect.translate(Vec2::new(0.0, bounds.top() - edit_rect.top()));
                } else if edit_rect.bottom() > bounds.bottom() {
                    edit_rect =
                        edit_rect.translate(Vec2::new(0.0, bounds.bottom() - edit_rect.bottom()));
                }

                let editor_bg = if style.bg_enabled {
                    Color32::from_rgba_unmultiplied(
                        style.bg_color[0],
                        style.bg_color[1],
                        style.bg_color[2],
                        style.bg_color[3].max(200),
                    )
                } else {
                    Color32::from_rgba_unmultiplied(16, 18, 26, 220)
                };
                vp_painter.rect_filled(edit_rect, CornerRadius::same(4), editor_bg);
                vp_painter.rect_stroke(
                    edit_rect,
                    CornerRadius::same(4),
                    Stroke::new(2.0_f32, ACCENT_PURPLE_LIGHT),
                    egui::StrokeKind::Inside,
                );

                let confirm_key = ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                        || (!i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                });

                let mut text_buf = style.text.clone();
                let (text_changed, lost_focus) = {
                    let mut editor_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("preview_inline_text_edit", edit.clip_id))
                            .max_rect(edit_rect.shrink(6.0)),
                    );
                    let ui = &mut editor_ui;
                    let text_color = Color32::from_rgba_unmultiplied(
                        style.color[0],
                        style.color[1],
                        style.color[2],
                        255,
                    );
                    let te_resp = ui.add(
                        egui::TextEdit::multiline(&mut text_buf)
                            .id(egui::Id::new(("preview_text_editor_field", edit.clip_id)))
                            .font(FontId::new(font_px, fam))
                            .text_color(text_color)
                            .frame(false)
                            .desired_width((edit_rect.width() - 12.0).max(40.0))
                            .desired_rows(1),
                    );
                    if edit.request_focus {
                        te_resp.request_focus();
                        edit.request_focus = false;
                    }
                    (te_resp.changed(), te_resp.lost_focus())
                };

                if text_changed {
                    if !edit.snapshot_pushed {
                        app.push_undo_snapshot();
                        edit.snapshot_pushed = true;
                    }
                    if let Some((_, clip_mut)) = app.project.find_clip_mut(edit.clip_id) {
                        if let ClipContent::Text(ref mut st) = clip_mut.content {
                            st.text = text_buf.clone();
                        }
                        let new_label: String = text_buf
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or(t.insp_kind_text)
                            .chars()
                            .take(24)
                            .collect();
                        clip_mut.label = if new_label.is_empty() {
                            t.insp_kind_text.into()
                        } else {
                            new_label
                        };
                    }
                }

                let clicked_outside = !just_started_editing
                    && primary_pressed
                    && latest_pos.is_some_and(|p| !edit_rect.contains(p));
                let should_close =
                    confirm_key || clicked_outside || (!just_started_editing && lost_focus);
                if should_close {
                    ctx.memory_mut(|m| {
                        m.surrender_focus(egui::Id::new(("preview_text_editor_field", edit.clip_id)));
                    });
                    ctx.request_repaint();
                } else {
                    app.editing_preview_text = Some(edit);
                }
            }
        }

        // 3. Transport Bar (Timecode left, Playback controls centered under preview, Volume & Quality right)
        ui.add_space(4.0);
        Frame::NONE
            .fill(BG_CARD)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(12, 5))
            .show(ui, |ui| {
                let bar_w = ui.available_width().max(240.0);
                let bar_h = 28.0;
                let (row_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::hover());

                // Left zone: Timecode
                let mut time_right_x = row_rect.left() + 140.0;
                {
                    let mut left_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("transport_left_time")
                            .max_rect(row_rect),
                    );
                    left_ui.horizontal_centered(|ui| {
                        let time_resp = ui.label(
                            RichText::new(format!(
                                "{} / {}",
                                format_timecode(app.playhead_us, fps),
                                format_timecode(total_us, fps)
                            ))
                            .monospace()
                            .size(13.0)
                            .color(ACCENT_PURPLE_LIGHT),
                        );
                        time_right_x = time_resp.rect.right();
                    });
                }

                // Right zone: Preview Resolution + Volume
                let mut right_left_x = row_rect.right() - 250.0;
                {
                    let mut right_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("transport_right_tools")
                            .max_rect(row_rect),
                    );
                    right_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("preview_res")
                                .width(126.0)
                                .selected_text(match app.preview_max_width {
                                    0 => t.preview_res_orig,
                                    480 => t.preview_res_480,
                                    640 => t.preview_res_640,
                                    _ => t.preview_res_960,
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut app.preview_max_width,
                                        480,
                                        t.preview_res_opt_480,
                                    );
                                    ui.selectable_value(
                                        &mut app.preview_max_width,
                                        640,
                                        t.preview_res_opt_640,
                                    );
                                    ui.selectable_value(
                                        &mut app.preview_max_width,
                                        960,
                                        t.preview_res_opt_960,
                                    );
                                    ui.selectable_value(
                                        &mut app.preview_max_width,
                                        0,
                                        t.preview_res_opt_orig,
                                    );
                                });

                            ui.add_space(8.0);
                            let display_frac = if app.preview_muted {
                                0.0
                            } else {
                                app.preview_volume.clamp(0.0, 1.0)
                            };
                            let (bar_rect, bar_resp) =
                                ui.allocate_exact_size(Vec2::new(78.0, 20.0), Sense::click_and_drag());
                            let rail_rect = Rect::from_center_size(
                                bar_rect.center(),
                                Vec2::new(bar_rect.width() - 8.0, 5.0),
                            );
                            let thumb_x = rail_rect.left() + rail_rect.width() * display_frac;
                            let active_bar = bar_resp.hovered() || bar_resp.dragged();
                            if ui.is_rect_visible(bar_rect) {
                                let p = ui.painter();
                                p.rect_filled(rail_rect, CornerRadius::same(3), BG_DARKEST);
                                p.rect_stroke(
                                    rail_rect,
                                    CornerRadius::same(3),
                                    Stroke::new(1.0_f32, BORDER_SUBTLE),
                                    egui::StrokeKind::Outside,
                                );
                                if thumb_x > rail_rect.left() + 0.5 {
                                    let fill_rect = Rect::from_min_max(
                                        rail_rect.left_top(),
                                        Pos2::new(thumb_x, rail_rect.bottom()),
                                    );
                                    p.rect_filled(
                                        fill_rect,
                                        CornerRadius::same(3),
                                        if active_bar {
                                            ACCENT_PURPLE_HOVER
                                        } else {
                                            ACCENT_PURPLE
                                        },
                                    );
                                }
                                let thumb_r = if active_bar { 6.5 } else { 5.5 };
                                p.circle(
                                    Pos2::new(thumb_x, rail_rect.center().y),
                                    thumb_r,
                                    Color32::WHITE,
                                    Stroke::new(1.5_f32, ACCENT_PURPLE),
                                );
                            }
                            if bar_resp.clicked() || bar_resp.dragged() {
                                if let Some(pos) = bar_resp.interact_pointer_pos() {
                                    let frac = ((pos.x - rail_rect.left()) / rail_rect.width().max(1.0))
                                        .clamp(0.0, 1.0);
                                    app.preview_volume = frac;
                                    if frac > 0.001 {
                                        app.preview_muted = false;
                                    }
                                    app.sync_preview_audio_volume();
                                }
                            }
                            bar_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(t.fmt_preview_vol_tip(display_frac * 100.0));

                            let is_muted = app.preview_muted || app.preview_volume <= 0.001;
                            let vol_icon = if is_muted {
                                Icon::VolumeMuted
                            } else {
                                Icon::VolumeOn
                            };
                            let vol_btn_resp = icon_button(
                                ui,
                                vol_icon,
                                Vec2::new(26.0, 26.0),
                                14.0,
                                true,
                                is_muted,
                                if is_muted {
                                    t.preview_unmute_tip
                                } else {
                                    t.preview_mute_tip
                                },
                            );
                            if vol_btn_resp.clicked() {
                                app.preview_muted = !app.preview_muted;
                                if !app.preview_muted && app.preview_volume <= 0.001 {
                                    app.preview_volume = 0.5;
                                }
                                app.sync_preview_audio_volume();
                            }

                            ui.add_space(6.0);
                            let (vu_rect, vu_resp) =
                                ui.allocate_exact_size(Vec2::new(72.0, 22.0), Sense::hover());
                            if ui.is_rect_visible(vu_rect) {
                                let p = ui.painter();
                                p.rect_filled(vu_rect, CornerRadius::same(4), BG_DARKEST);
                                p.rect_stroke(
                                    vu_rect,
                                    CornerRadius::same(4),
                                    Stroke::new(1.0_f32, BORDER_SUBTLE),
                                    egui::StrokeKind::Inside,
                                );
                                let inner = vu_rect.shrink2(Vec2::new(4.0, 3.0));
                                let label_w = 11.0;
                                let row_gap = 2.0;
                                let bar_h = ((inner.height() - row_gap) * 0.5).max(4.0);
                                let bars_left = inner.left() + label_w;
                                let bars_w = (inner.right() - bars_left).max(12.0);
                                let l_rect = Rect::from_min_size(
                                    Pos2::new(bars_left, inner.top()),
                                    Vec2::new(bars_w, bar_h),
                                );
                                let r_rect = Rect::from_min_size(
                                    Pos2::new(bars_left, inner.top() + bar_h + row_gap),
                                    Vec2::new(bars_w, bar_h),
                                );
                                let label_font = FontId::monospace(8.5);
                                p.text(
                                    Pos2::new(inner.left() + 1.0, l_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    "L",
                                    label_font.clone(),
                                    TEXT_MUTED,
                                );
                                p.text(
                                    Pos2::new(inner.left() + 1.0, r_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    "R",
                                    label_font,
                                    TEXT_MUTED,
                                );
                                const SEGMENTS: usize = 12;
                                const SEG_THRESHOLDS: [f32; 12] = [
                                    0.06, 0.17, 0.27, 0.38, 0.48, 0.56, 0.65, 0.73, // 8 green: -45 dB .. ~-12 dB
                                    0.76, 0.875,                                     // 2 yellow: -12 dB .. -3 dB
                                    0.9375, 0.99,                                    // 2 red: > -3 dB .. 0 dB
                                ];
                                let draw_vu_bar = |rect: Rect, level: f32| {
                                    let lvl = level.clamp(0.0, 1.0);
                                    let gap = 1.5_f32;
                                    let seg_w = ((rect.width() - gap * (SEGMENTS - 1) as f32)
                                        / SEGMENTS as f32)
                                        .max(1.0);
                                    for (i, &threshold) in SEG_THRESHOLDS.iter().enumerate() {
                                        let (r, g, b) = if i < 8 {
                                            (46, 196, 118)
                                        } else if i < 10 {
                                            (245, 196, 48)
                                        } else {
                                            (239, 68, 68)
                                        };
                                        let lit = lvl >= threshold;
                                        let col = if lit {
                                            Color32::from_rgb(r, g, b)
                                        } else {
                                            Color32::from_rgba_unmultiplied(r, g, b, 42)
                                        };
                                        let x0 = rect.left() + i as f32 * (seg_w + gap);
                                        let seg_rect = Rect::from_min_size(
                                            Pos2::new(x0, rect.top()),
                                            Vec2::new(seg_w, rect.height()),
                                        );
                                        p.rect_filled(seg_rect, CornerRadius::same(1), col);
                                    }
                                };
                                draw_vu_bar(l_rect, app.vu_level_l);
                                draw_vu_bar(r_rect, app.vu_level_r);
                            }
                            vu_resp.on_hover_text(t.preview_vu_tip);

                            ui.add_space(6.0);
                            let snap_resp = icon_button(
                                ui,
                                Icon::Camera,
                                Vec2::new(26.0, 26.0),
                                14.0,
                                true,
                                false,
                                t.preview_snapshot_tip,
                            );
                            right_left_x = snap_resp.rect.left();
                            if snap_resp.clicked() {
                                app.stop_playback();
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter(t.filter_images, &["png", "jpg", "jpeg"])
                                    .set_file_name("snapshot.png")
                                    .save_file()
                                {
                                    if let Err(e) = app.export_snapshot_to(path) {
                                        tracing::warn!("snapshot export failed: {}", e);
                                    }
                                }
                            }
                        });
                }

                // Center zone: Playback buttons centered under the preview viewport
                let center_id = egui::Id::new("preview_transport_center_w");
                let prev_w = ctx.data(|d| d.get_temp::<f32>(center_id)).unwrap_or(280.0);
                let left_bound = time_right_x + 12.0;
                let right_bound = (right_left_x - 12.0).max(left_bound);
                let max_center_w = (right_bound - left_bound).max(1.0);
                let effective_w = prev_w.min(max_center_w);
                let max_left = (right_bound - effective_w).max(left_bound);
                let center_left =
                    (vp_rect.center().x - effective_w * 0.5).clamp(left_bound, max_left);
                let center_rect = Rect::from_min_size(
                    Pos2::new(center_left, row_rect.top()),
                    Vec2::new((right_bound - center_left).max(effective_w), bar_h),
                );
                let measured_w = {
                    let mut center_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("transport_center_buttons")
                            .max_rect(center_rect),
                    );
                    let inner_resp = center_ui.horizontal_centered(|ui| {
                            let btn_sz = Vec2::new(28.0, 26.0);
                            if icon_button(
                                ui,
                                Icon::SkipBack,
                                btn_sz,
                                14.0,
                                true,
                                false,
                                t.preview_skip_back,
                            )
                            .clicked()
                            {
                                app.stop_playback();
                                app.playhead_us = 0;
                            }

                            let frame_us =
                                (1_000_000.0 / app.active_media_fps().max(1.0)).round() as i64;
                            if icon_button(
                                ui,
                                Icon::StepBack,
                                btn_sz,
                                14.0,
                                true,
                                false,
                                t.preview_step_back_tip,
                            )
                            .clicked()
                            {
                                app.stop_playback();
                                app.playhead_us = (app.playhead_us - frame_us).max(0);
                            }

                            let (play_icon, play_label) = if app.is_playing {
                                (Icon::Pause, t.preview_pause)
                            } else {
                                (Icon::Play, t.preview_play)
                            };
                            if icon_text_button(ui, play_icon, play_label, true, false, true)
                                .on_hover_text(t.preview_play_tip)
                                .clicked()
                            {
                                app.toggle_playback();
                            }

                            if icon_text_button(ui, Icon::Stop, t.preview_stop, true, false, false)
                                .on_hover_text(t.preview_stop_tip)
                                .clicked()
                            {
                                app.stop_playback();
                                app.playhead_us = 0;
                            }

                            if icon_button(
                                ui,
                                Icon::StepForward,
                                btn_sz,
                                14.0,
                                true,
                                false,
                                t.preview_step_forward_tip,
                            )
                            .clicked()
                            {
                                app.stop_playback();
                                app.playhead_us += frame_us;
                            }

                            if icon_button(
                                ui,
                                Icon::SkipForward,
                                btn_sz,
                                14.0,
                                true,
                                false,
                                t.preview_skip_forward,
                            )
                            .clicked()
                            {
                                app.stop_playback();
                                app.playhead_us = total_us;
                            }
                        });
                    inner_resp.response.rect.width()
                };
                if measured_w > 1.0 && (measured_w - prev_w).abs() > 1.0 {
                    ctx.data_mut(|d| d.insert_temp(center_id, measured_w));
                    ctx.request_repaint();
                }
            });
    });
}
