use crate::theme::{
    ACCENT_PURPLE, ACCENT_PURPLE_HOVER, ACCENT_PURPLE_SUBTLE, BG_CARD, BG_ELEVATED, BG_PANEL,
    BORDER_SUBTLE, TEXT_DISABLED, TEXT_ON_ACCENT, TEXT_PRIMARY,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    Ui, Vec2, WidgetInfo, WidgetType,
};
use std::f32::consts::TAU;

/// Minimalist vector icon set rendered natively via `egui::Painter` on a 24x24 grid.
/// Guarantees zero missing-glyph tofu boxes (`□`) at any DPI or zoom level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Folder,
    Type,
    TypePlus,
    SlidersHorizontal,
    SlidersVertical,
    Film,
    Music,
    Image,
    Check,
    CheckCircle,
    XCircle,
    Trash,
    Sparkles,
    Play,
    Pause,
    Stop,
    SkipBack,
    SkipForward,
    StepBack,
    StepForward,
    Scissors,
    ScissorsVertical,
    Magnet,
    Ripple,
    Undo,
    Redo,
    ChevronDown,
    ChevronRight,
    Lock,
    LockOpen,
    VolumeOn,
    VolumeMuted,
    Eye,
    EyeOff,
    Package,
    Export,
    Plus,
    Filter,
    ZoomIn,
    ArrowUp,
    ArrowDown,
    Flag,
    Maximize,
    Sun,
    Blend,
    Camera,
}

/// Paint an `Icon` cleanly inside `rect` using a normalized 24x24 coordinate grid.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let size = rect.width().min(rect.height());
    let origin = Pos2::new(
        rect.center().x - size * 0.5,
        rect.center().y - size * 0.5,
    );
    let s = size / 24.0;
    let sw = (1.75 * s).clamp(1.15, 2.4);
    let stroke = Stroke::new(sw, color);
    let p = |x: f32, y: f32| Pos2::new(origin.x + x * s, origin.y + y * s);
    let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
        painter.line_segment([p(x1, y1), p(x2, y2)], stroke);
    };
    let poly = |pts: &[(f32, f32)], closed: bool| {
        let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        if closed {
            painter.add(Shape::closed_line(mapped, stroke));
        } else {
            painter.add(Shape::line(mapped, stroke));
        }
    };
    let filled_poly = |pts: &[(f32, f32)], fill: Color32| {
        let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(Shape::convex_polygon(mapped, fill, Stroke::NONE));
    };
    let arc = |cx: f32, cy: f32, r: f32, start_deg: f32, end_deg: f32, steps: usize| {
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let rad = (start_deg + (end_deg - start_deg) * t).to_radians();
            pts.push(p(cx + r * rad.cos(), cy + r * rad.sin()));
        }
        painter.add(Shape::line(pts, stroke));
    };

    match icon {
        Icon::Folder => {
            poly(
                &[
                    (3.0, 6.0),
                    (9.5, 6.0),
                    (11.5, 8.5),
                    (21.0, 8.5),
                    (21.0, 18.5),
                    (3.0, 18.5),
                ],
                true,
            );
        }
        Icon::Type => {
            line(5.0, 6.0, 19.0, 6.0);
            line(5.0, 6.0, 5.0, 8.5);
            line(19.0, 6.0, 19.0, 8.5);
            line(12.0, 6.0, 12.0, 19.0);
            line(9.0, 19.0, 15.0, 19.0);
        }
        Icon::TypePlus => {
            line(3.5, 6.0, 14.5, 6.0);
            line(9.0, 6.0, 9.0, 18.5);
            line(6.5, 18.5, 11.5, 18.5);
            // Plus sign bottom-right
            line(17.5, 12.0, 17.5, 19.0);
            line(14.0, 15.5, 21.0, 15.5);
        }
        Icon::SlidersHorizontal => {
            line(3.5, 6.5, 20.5, 6.5);
            painter.circle_filled(p(9.0, 6.5), 2.3 * s, color);
            line(3.5, 12.0, 20.5, 12.0);
            painter.circle_filled(p(16.0, 12.0), 2.3 * s, color);
            line(3.5, 17.5, 20.5, 17.5);
            painter.circle_filled(p(10.5, 17.5), 2.3 * s, color);
        }
        Icon::SlidersVertical => {
            line(6.5, 3.5, 6.5, 20.5);
            painter.circle_filled(p(6.5, 9.0), 2.2 * s, color);
            line(12.0, 3.5, 12.0, 20.5);
            painter.circle_filled(p(12.0, 15.5), 2.2 * s, color);
            line(17.5, 3.5, 17.5, 20.5);
            painter.circle_filled(p(17.5, 10.5), 2.2 * s, color);
        }
        Icon::Film => {
            let r = Rect::from_min_max(p(3.0, 4.0), p(21.0, 20.0));
            painter.rect_stroke(r, CornerRadius::same((2.0 * s).round() as u8), stroke, egui::StrokeKind::Middle);
            line(7.5, 4.0, 7.5, 20.0);
            line(16.5, 4.0, 16.5, 20.0);
            line(3.0, 9.3, 7.5, 9.3);
            line(3.0, 14.7, 7.5, 14.7);
            line(16.5, 9.3, 21.0, 9.3);
            line(16.5, 14.7, 21.0, 14.7);
        }
        Icon::Music => {
            poly(&[(9.5, 17.0), (9.5, 6.5), (19.0, 4.5), (19.0, 15.0)], false);
            painter.circle_stroke(p(7.2, 17.2), 2.3 * s, stroke);
            painter.circle_stroke(p(16.7, 15.2), 2.3 * s, stroke);
        }
        Icon::Image => {
            let r = Rect::from_min_max(p(3.0, 4.0), p(21.0, 20.0));
            painter.rect_stroke(r, CornerRadius::same((2.5 * s).round() as u8), stroke, egui::StrokeKind::Middle);
            painter.circle_filled(p(8.5, 9.0), 1.6 * s, color);
            poly(&[(3.5, 17.0), (9.5, 12.0), (14.0, 16.0), (16.5, 13.5), (20.5, 17.5)], false);
        }
        Icon::Check => {
            poly(&[(4.5, 12.5), (9.5, 17.5), (19.5, 6.5)], false);
        }
        Icon::CheckCircle => {
            painter.circle_stroke(p(12.0, 12.0), 8.5 * s, stroke);
            poly(&[(8.0, 12.2), (10.8, 15.0), (16.2, 9.2)], false);
        }
        Icon::XCircle => {
            painter.circle_stroke(p(12.0, 12.0), 8.5 * s, stroke);
            line(8.8, 8.8, 15.2, 15.2);
            line(15.2, 8.8, 8.8, 15.2);
        }
        Icon::Trash => {
            line(4.0, 6.5, 20.0, 6.5);
            poly(&[(9.0, 6.5), (9.0, 4.0), (15.0, 4.0), (15.0, 6.5)], false);
            poly(&[(6.0, 6.5), (7.0, 19.5), (17.0, 19.5), (18.0, 6.5)], false);
            line(10.0, 10.5, 10.0, 16.0);
            line(14.0, 10.5, 14.0, 16.0);
        }
        Icon::Sparkles => {
            // 4-point star + small accent star
            poly(
                &[
                    (11.0, 3.0),
                    (13.0, 9.0),
                    (19.0, 11.0),
                    (13.0, 13.0),
                    (11.0, 19.0),
                    (9.0, 13.0),
                    (3.0, 11.0),
                    (9.0, 9.0),
                ],
                true,
            );
            line(18.5, 16.0, 18.5, 21.0);
            line(16.0, 18.5, 21.0, 18.5);
        }
        Icon::Play => {
            // Optically nudged +1px right for visual balance
            filled_poly(&[(7.5, 5.0), (19.5, 12.0), (7.5, 19.0)], color);
        }
        Icon::Pause => {
            let r1 = Rect::from_min_max(p(6.0, 5.0), p(10.0, 19.0));
            let r2 = Rect::from_min_max(p(14.0, 5.0), p(18.0, 19.0));
            let rad = CornerRadius::same((1.5 * s).round() as u8);
            painter.rect_filled(r1, rad, color);
            painter.rect_filled(r2, rad, color);
        }
        Icon::Stop => {
            let r = Rect::from_min_max(p(6.0, 6.0), p(18.0, 18.0));
            painter.rect_filled(r, CornerRadius::same((2.0 * s).round() as u8), color);
        }
        Icon::SkipBack => {
            line(6.0, 5.5, 6.0, 18.5);
            filled_poly(&[(18.5, 5.5), (9.5, 12.0), (18.5, 18.5)], color);
        }
        Icon::SkipForward => {
            filled_poly(&[(5.5, 5.5), (14.5, 12.0), (5.5, 18.5)], color);
            line(18.0, 5.5, 18.0, 18.5);
        }
        Icon::StepBack => {
            line(8.0, 6.5, 8.0, 17.5);
            poly(&[(16.5, 6.5), (11.0, 12.0), (16.5, 17.5)], false);
        }
        Icon::StepForward => {
            poly(&[(7.5, 6.5), (13.0, 12.0), (7.5, 17.5)], false);
            line(16.0, 6.5, 16.0, 17.5);
        }
        Icon::Scissors => {
            painter.circle_stroke(p(6.5, 7.0), 2.7 * s, stroke);
            painter.circle_stroke(p(6.5, 17.0), 2.7 * s, stroke);
            line(8.8, 8.5, 20.0, 17.5);
            line(8.8, 15.5, 20.0, 6.5);
        }
        Icon::ScissorsVertical => {
            painter.circle_stroke(p(8.2, 17.2), 2.5 * s, stroke);
            painter.circle_stroke(p(15.8, 17.2), 2.5 * s, stroke);
            line(9.6, 15.0, 16.5, 5.2);
            line(14.4, 15.0, 7.5, 5.2);
        }
        Icon::Magnet => {
            // Clean horseshoe magnet with subtle filled pole caps
            let mut pts: Vec<Pos2> = Vec::with_capacity(32);
            pts.push(p(4.5, 4.5));
            pts.push(p(4.5, 12.5));
            // Outer bottom semicircle (left 180 deg -> bottom 90 deg -> right 0 deg)
            for i in 1..=14 {
                let rad = (180.0 - 180.0 * (i as f32 / 14.0)).to_radians();
                pts.push(p(12.0 + 7.5 * rad.cos(), 12.5 + 7.5 * rad.sin()));
            }
            pts.push(p(19.5, 4.5));
            pts.push(p(15.0, 4.5));
            pts.push(p(15.0, 12.5));
            // Inner bottom semicircle (right 0 deg -> bottom 90 deg -> left 180 deg)
            for i in 1..=10 {
                let rad = (180.0 * (i as f32 / 10.0)).to_radians();
                pts.push(p(12.0 + 3.0 * rad.cos(), 12.5 + 3.0 * rad.sin()));
            }
            pts.push(p(9.0, 4.5));

            let cap_fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 85);
            painter.rect_filled(Rect::from_min_max(p(4.5, 4.5), p(9.0, 8.5)), CornerRadius::ZERO, cap_fill);
            painter.rect_filled(Rect::from_min_max(p(15.0, 4.5), p(19.5, 8.5)), CornerRadius::ZERO, cap_fill);
            painter.add(Shape::closed_line(pts, stroke));
            line(4.5, 8.5, 9.0, 8.5);
            line(15.0, 8.5, 19.5, 8.5);
        }
        Icon::Ripple => {
            // Auto-close gaps: bar on left + left-pointing arrow closing gap
            line(5.0, 5.0, 5.0, 19.0);
            line(9.5, 12.0, 19.5, 12.0);
            poly(&[(13.5, 7.5), (9.0, 12.0), (13.5, 16.5)], false);
        }
        Icon::Undo => {
            poly(&[(8.5, 6.0), (4.0, 10.5), (8.5, 15.0)], false);
            poly(&[(4.5, 10.5), (14.5, 10.5)], false);
            arc(14.5, 14.5, 4.0, -90.0, 90.0, 10);
            line(14.5, 18.5, 11.0, 18.5);
        }
        Icon::Redo => {
            poly(&[(15.5, 6.0), (20.0, 10.5), (15.5, 15.0)], false);
            poly(&[(19.5, 10.5), (9.5, 10.5)], false);
            arc(9.5, 14.5, 4.0, 90.0, 270.0, 10);
            line(9.5, 18.5, 13.0, 18.5);
        }
        Icon::ChevronDown => {
            poly(&[(6.5, 9.0), (12.0, 15.0), (17.5, 9.0)], false);
        }
        Icon::ChevronRight => {
            poly(&[(9.5, 6.5), (15.5, 12.0), (9.5, 17.5)], false);
        }
        Icon::Lock => {
            let body = Rect::from_min_max(p(5.0, 11.0), p(19.0, 20.0));
            painter.rect_stroke(body, CornerRadius::same((2.0 * s).round() as u8), stroke, egui::StrokeKind::Middle);
            arc(12.0, 11.0, 4.0, 180.0, 360.0, 10);
        }
        Icon::LockOpen => {
            let body = Rect::from_min_max(p(5.0, 11.0), p(19.0, 20.0));
            painter.rect_stroke(body, CornerRadius::same((2.0 * s).round() as u8), stroke, egui::StrokeKind::Middle);
            arc(12.0, 9.5, 4.0, 180.0, 320.0, 10);
            line(8.0, 9.5, 8.0, 11.0);
        }
        Icon::VolumeOn => {
            poly(&[(4.0, 9.5), (8.0, 9.5), (13.0, 5.5), (13.0, 18.5), (8.0, 14.5), (4.0, 14.5)], true);
            arc(13.5, 12.0, 3.8, -48.0, 48.0, 8);
            arc(13.5, 12.0, 6.8, -50.0, 50.0, 10);
        }
        Icon::VolumeMuted => {
            poly(&[(4.0, 9.5), (8.0, 9.5), (13.0, 5.5), (13.0, 18.5), (8.0, 14.5), (4.0, 14.5)], true);
            line(16.0, 9.0, 21.0, 15.0);
            line(21.0, 9.0, 16.0, 15.0);
        }
        Icon::Eye => {
            arc(12.0, 17.5, 10.5, 228.0, 312.0, 10);
            arc(12.0, 6.5, 10.5, 48.0, 132.0, 10);
            painter.circle_stroke(p(12.0, 12.0), 2.8 * s, stroke);
        }
        Icon::EyeOff => {
            arc(12.0, 17.5, 10.5, 232.0, 308.0, 10);
            arc(12.0, 6.5, 10.5, 52.0, 128.0, 10);
            line(4.5, 4.5, 19.5, 19.5);
        }
        Icon::Package => {
            // Isometric box
            poly(&[(12.0, 3.0), (20.0, 7.5), (20.0, 16.5), (12.0, 21.0), (4.0, 16.5), (4.0, 7.5)], true);
            line(4.0, 7.5, 12.0, 12.0);
            line(20.0, 7.5, 12.0, 12.0);
            line(12.0, 12.0, 12.0, 21.0);
        }
        Icon::Export => {
            // Upload / Export tray + arrow up
            poly(&[(4.5, 14.5), (4.5, 19.0), (19.5, 19.0), (19.5, 14.5)], false);
            line(12.0, 15.0, 12.0, 5.0);
            poly(&[(7.5, 9.0), (12.0, 4.5), (16.5, 9.0)], false);
        }
        Icon::Plus => {
            let thickness = (size * 0.14).round().clamp(1.0, 3.0);
            let is_even = (thickness as i32) % 2 == 0;
            let cx = if is_even {
                rect.center().x.round()
            } else {
                rect.center().x.floor() + 0.5
            };
            let cy = if is_even {
                rect.center().y.round()
            } else {
                rect.center().y.floor() + 0.5
            };
            let half_t = thickness * 0.5;
            let arm = ((size * 0.72 - thickness) * 0.5).round().max(2.0);
            let half_len = arm + half_t;
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(cx - half_t, cy - half_len),
                    Pos2::new(cx + half_t, cy + half_len),
                ),
                CornerRadius::ZERO,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(cx - half_len, cy - half_t),
                    Pos2::new(cx + half_len, cy + half_t),
                ),
                CornerRadius::ZERO,
                color,
            );
        }
        Icon::Filter => {
            poly(&[(4.0, 5.5), (20.0, 5.5), (14.0, 12.5), (14.0, 18.5), (10.0, 16.5), (10.0, 12.5)], true);
        }
        Icon::ZoomIn => {
            painter.circle_stroke(p(10.5, 10.5), 6.0 * s, stroke);
            line(15.0, 15.0, 20.0, 20.0);
            line(10.5, 7.8, 10.5, 13.2);
            line(7.8, 10.5, 13.2, 10.5);
        }
        Icon::ArrowUp => {
            line(12.0, 18.5, 12.0, 5.5);
            poly(&[(6.5, 11.0), (12.0, 5.5), (17.5, 11.0)], false);
        }
        Icon::ArrowDown => {
            line(12.0, 5.5, 12.0, 18.5);
            poly(&[(6.5, 13.0), (12.0, 18.5), (17.5, 13.0)], false);
        }
        Icon::Flag => {
            line(6.0, 20.0, 6.0, 4.0);
            poly(&[(6.0, 4.5), (19.0, 4.5), (15.5, 9.0), (19.0, 13.5), (6.0, 13.5)], false);
        }
        Icon::Maximize => {
            poly(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)], false);
            poly(&[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)], false);
            poly(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)], false);
            poly(&[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)], false);
        }
        Icon::Sun => {
            painter.circle_stroke(p(12.0, 12.0), 4.0 * s, stroke);
            for k in 0..8 {
                let rad = (k as f32) * std::f32::consts::FRAC_PI_4;
                line(
                    12.0 + 6.5 * rad.cos(),
                    12.0 + 6.5 * rad.sin(),
                    12.0 + 9.0 * rad.cos(),
                    12.0 + 9.0 * rad.sin(),
                );
            }
        }
        Icon::Blend => {
            painter.circle_stroke(p(9.5, 12.0), 5.5 * s, stroke);
            painter.circle_stroke(p(14.5, 12.0), 5.5 * s, stroke);
        }
        Icon::Camera => {
            let body = Rect::from_min_max(p(3.0, 7.5), p(21.0, 19.0));
            painter.rect_stroke(
                body,
                CornerRadius::same((2.5 * s).round() as u8),
                stroke,
                egui::StrokeKind::Middle,
            );
            poly(&[(7.5, 7.5), (9.2, 4.5), (14.8, 4.5), (16.5, 7.5)], false);
            painter.circle_stroke(p(12.0, 13.2), 3.3 * s, stroke);
        }
    }

    let _ = TAU; // keep import clean if arcs expand later
}

/// Compact icon-only button with Filmora dark styling, hover/active states, and accessible label.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    icon_px: f32,
    enabled: bool,
    active: bool,
    tooltip: &str,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tooltip));

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let fill = if !enabled {
            BG_PANEL
        } else if active {
            ACCENT_PURPLE_SUBTLE
        } else if hovered {
            BG_ELEVATED
        } else {
            BG_CARD
        };
        let border = if !enabled {
            BORDER_SUBTLE
        } else if active {
            ACCENT_PURPLE
        } else if hovered {
            ACCENT_PURPLE_HOVER
        } else {
            BORDER_SUBTLE
        };
        let fg = if !enabled {
            TEXT_DISABLED
        } else if active || hovered {
            Color32::WHITE
        } else {
            TEXT_PRIMARY
        };

        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(5), fill);
        p.rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);

        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(icon_px));
        paint_icon(p, icon_rect, icon, fg);
    }

    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    resp.on_hover_text(tooltip)
}

/// Button combining a crisp vector icon + text label (secondary or active toggle style).
pub fn icon_text_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    active: bool,
    accent_solid: bool,
) -> Response {
    let font_id = FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_id.clone(), TEXT_PRIMARY);
    let icon_px = 14.5;
    let pad_x = 10.0;
    let gap = 6.0;
    let total_w = pad_x * 2.0 + icon_px + gap + galley.size().x;
    let total_h = 26.0;

    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, total_h), sense);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let (fill, border, fg) = if !enabled {
            (BG_PANEL, BORDER_SUBTLE, TEXT_DISABLED)
        } else if accent_solid {
            (
                if hovered { ACCENT_PURPLE_HOVER } else { ACCENT_PURPLE },
                if hovered { ACCENT_PURPLE_HOVER } else { ACCENT_PURPLE },
                TEXT_ON_ACCENT,
            )
        } else if active {
            (
                ACCENT_PURPLE_SUBTLE,
                ACCENT_PURPLE,
                Color32::WHITE,
            )
        } else if hovered {
            (BG_ELEVATED, ACCENT_PURPLE_HOVER, Color32::WHITE)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_PRIMARY)
        };

        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(5), fill);
        p.rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);

        let icon_center = Pos2::new(rect.left() + pad_x + icon_px * 0.5, rect.center().y);
        let icon_rect = Rect::from_center_size(icon_center, Vec2::splat(icon_px));
        paint_icon(p, icon_rect, icon, fg);

        let text_pos = Pos2::new(rect.left() + pad_x + icon_px + gap, rect.center().y);
        p.text(text_pos, Align2::LEFT_CENTER, label, font_id, fg);
    }

    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Button with a leading vector icon, text label, and optional trailing icon or active dot.
pub fn icon_text_trailing_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    trailing_icon: Option<Icon>,
    has_dot: bool,
    active: bool,
) -> Response {
    let font_id = FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_id.clone(), TEXT_PRIMARY);
    let icon_px = 14.5;
    let trail_px = 13.0;
    let pad_x = 10.0;
    let gap = 6.0;
    let trailing_extra = if trailing_icon.is_some() {
        4.0 + trail_px
    } else if has_dot {
        10.0
    } else {
        0.0
    };
    let total_w = pad_x * 2.0 + icon_px + gap + galley.size().x + trailing_extra;
    let total_h = 26.0;

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, border, fg) = if active {
            (ACCENT_PURPLE_SUBTLE, ACCENT_PURPLE, Color32::WHITE)
        } else if hovered {
            (BG_ELEVATED, ACCENT_PURPLE_HOVER, Color32::WHITE)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_PRIMARY)
        };

        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(5), fill);
        p.rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );

        let icon_center = Pos2::new(rect.left() + pad_x + icon_px * 0.5, rect.center().y);
        paint_icon(
            p,
            Rect::from_center_size(icon_center, Vec2::splat(icon_px)),
            icon,
            fg,
        );

        let text_x = rect.left() + pad_x + icon_px + gap;
        p.text(Pos2::new(text_x, rect.center().y), Align2::LEFT_CENTER, label, font_id, fg);

        if let Some(t_icon) = trailing_icon {
            let trail_center = Pos2::new(rect.right() - pad_x - trail_px * 0.5, rect.center().y);
            paint_icon(
                p,
                Rect::from_center_size(trail_center, Vec2::splat(trail_px)),
                t_icon,
                fg,
            );
        } else if has_dot {
            let dot_center = Pos2::new(rect.right() - pad_x - 1.5, rect.center().y);
            p.circle_filled(dot_center, 3.0, ACCENT_PURPLE_HOVER);
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Compact filter chip button with optional trailing vector icon (zero tofu boxes).
pub fn filter_chip_button(
    ui: &mut Ui,
    label: &str,
    trailing_icon: Option<Icon>,
    active: bool,
) -> Response {
    let font_id = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_id.clone(), TEXT_PRIMARY);
    let trail_px = 12.0;
    let pad_x = 7.0;
    let trail_extra = if trailing_icon.is_some() { 3.0 + trail_px } else { 0.0 };
    let total_w = pad_x * 2.0 + galley.size().x + trail_extra;
    let total_h = 22.0;

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, border, fg) = if active {
            (ACCENT_PURPLE, ACCENT_PURPLE, TEXT_ON_ACCENT)
        } else if hovered {
            (BG_ELEVATED, ACCENT_PURPLE_HOVER, Color32::WHITE)
        } else {
            (BG_PANEL, BORDER_SUBTLE, TEXT_PRIMARY)
        };

        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(4), fill);
        p.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );

        p.text(
            Pos2::new(rect.left() + pad_x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font_id,
            fg,
        );

        if let Some(t_icon) = trailing_icon {
            let trail_center = Pos2::new(rect.right() - pad_x - trail_px * 0.5, rect.center().y);
            paint_icon(
                p,
                Rect::from_center_size(trail_center, Vec2::splat(trail_px)),
                t_icon,
                fg,
            );
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Filmora-style section header with a subtle vector icon + strong title.
pub fn section_header(ui: &mut Ui, icon: Icon, title: &str, icon_color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
        paint_icon(ui.painter(), icon_rect, icon, icon_color);
        ui.label(egui::RichText::new(title).strong().size(13.0).color(TEXT_PRIMARY));
    });
}

/// Filled pill tab button preserving previous structure with vector icon.
pub fn filmora_tab_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    has_dot: bool,
) -> Response {
    let font_id = FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_id.clone(), TEXT_PRIMARY);
    let icon_px = 14.0;
    let pad_x = 10.0;
    let gap = 5.0;
    let dot_extra = if has_dot { 10.0 } else { 0.0 };
    let total_w = pad_x * 2.0 + icon_px + gap + galley.size().x + dot_extra;
    let total_h = 26.0;

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::SelectableLabel, true, label));

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        let (fill, border, fg) = if active {
            (ACCENT_PURPLE, ACCENT_PURPLE, TEXT_ON_ACCENT)
        } else if hovered {
            (BG_ELEVATED, ACCENT_PURPLE_HOVER, Color32::WHITE)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_PRIMARY)
        };

        p.rect_filled(rect, CornerRadius::same(5), fill);
        p.rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );

        let icon_center = Pos2::new(rect.left() + pad_x + icon_px * 0.5, rect.center().y);
        paint_icon(
            p,
            Rect::from_center_size(icon_center, Vec2::splat(icon_px)),
            icon,
            fg,
        );

        let text_x = rect.left() + pad_x + icon_px + gap;
        p.text(Pos2::new(text_x, rect.center().y), Align2::LEFT_CENTER, label, font_id, fg);

        if has_dot {
            let dot_center = Pos2::new(rect.right() - 8.0, rect.center().y);
            let dot_col = if active { TEXT_ON_ACCENT } else { ACCENT_PURPLE_HOVER };
            p.circle_filled(dot_center, 3.0, dot_col);
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
