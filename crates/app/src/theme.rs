use egui::{Color32, Context, CornerRadius, Stroke, Style, Visuals};

pub const BG_DARKEST: Color32 = Color32::from_rgb(16, 18, 23);
pub const BG_PANEL: Color32 = Color32::from_rgb(24, 28, 36);
pub const BG_CARD: Color32 = Color32::from_rgb(33, 38, 49);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(44, 52, 66);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(48, 55, 69);

pub const ACCENT_PURPLE: Color32 = Color32::from_rgb(142, 68, 236);
pub const ACCENT_PURPLE_HOVER: Color32 = Color32::from_rgb(165, 102, 255);
pub const ACCENT_PURPLE_LIGHT: Color32 = Color32::from_rgb(184, 132, 255);
pub const ACCENT_PURPLE_SUBTLE: Color32 = Color32::from_rgb(64, 38, 102);
pub const TEXT_ON_ACCENT: Color32 = Color32::WHITE;
pub const PLAYHEAD_RED: Color32 = Color32::from_rgb(255, 77, 79);

pub const SUCCESS: Color32 = Color32::from_rgb(46, 196, 146);
pub const ERROR: Color32 = Color32::from_rgb(239, 83, 80);

pub const CLIP_VIDEO: Color32 = Color32::from_rgb(43, 96, 145);
pub const CLIP_VIDEO_SEL: Color32 = Color32::from_rgb(58, 128, 194);
pub const CLIP_AUDIO: Color32 = Color32::from_rgb(38, 118, 96);
pub const CLIP_AUDIO_SEL: Color32 = Color32::from_rgb(52, 158, 128);
pub const CLIP_TEXT: Color32 = Color32::from_rgb(122, 74, 158);
pub const CLIP_TEXT_SEL: Color32 = Color32::from_rgb(156, 98, 200);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 240, 246);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 158, 176);
pub const TEXT_DISABLED: Color32 = Color32::from_rgb(95, 105, 122);

pub fn apply_filmora_theme(ctx: &Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_PANEL;
    visuals.faint_bg_color = BG_CARD;
    visuals.extreme_bg_color = BG_DARKEST;

    visuals.selection.bg_fill = ACCENT_PURPLE;
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT_ON_ACCENT);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);

    visuals.widgets.inactive.bg_fill = BG_CARD;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    visuals.widgets.hovered.bg_fill = BG_ELEVATED;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_PURPLE_HOVER);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

    visuals.widgets.active.bg_fill = ACCENT_PURPLE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_ON_ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);

    ctx.set_style(style);
}
