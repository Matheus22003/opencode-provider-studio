//! Tema visual (cores, fontes e estilos dos widgets), fiel ao visual escuro da versão web.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x0d, 0x11, 0x17);
pub const BG_ELEV: Color32 = Color32::from_rgb(0x13, 0x1a, 0x24);
pub const BG_SOFT: Color32 = Color32::from_rgb(0x1a, 0x23, 0x32);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x1e, 0x29, 0x3b);
pub const BORDER: Color32 = Color32::from_rgb(0x24, 0x30, 0x42);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x33, 0x41, 0x55);
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xed, 0xf3);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8b, 0x9b, 0xb0);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x64, 0x74, 0x8b);
pub const ACCENT: Color32 = Color32::from_rgb(0x63, 0x66, 0xf1);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x81, 0x8c, 0xf8);
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(0x16, 0x17, 0x2b, 0x40);
pub const GREEN: Color32 = Color32::from_rgb(0x34, 0xd3, 0x99);
pub const GREEN_SOFT: Color32 = Color32::from_rgb(0x0f, 0x2a, 0x24);
pub const RED: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
pub const RED_SOFT: Color32 = Color32::from_rgb(0x33, 0x17, 0x1b);
pub const AMBER: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
pub const AMBER_SOFT: Color32 = Color32::from_rgb(0x33, 0x29, 0x10);

pub fn title_font() -> FontId {
    FontId::new(19.0, FontFamily::Proportional)
}

pub fn heading_font() -> FontId {
    FontId::new(15.5, FontFamily::Proportional)
}

pub fn body_font() -> FontId {
    FontId::new(13.5, FontFamily::Proportional)
}

pub fn small_font() -> FontId {
    FontId::new(12.0, FontFamily::Proportional)
}

pub fn tiny_font() -> FontId {
    FontId::new(11.0, FontFamily::Proportional)
}

pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Aplica o visual escuro + estilos arredondados no contexto do egui.
pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = BG_ELEV;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.override_text_color = Some(TEXT);
    visuals.extreme_bg_color = egui::Color32::from_rgb(0x0a, 0x0e, 0x14);
    visuals.faint_bg_color = BG_ELEV;
    visuals.code_bg_color = BG;

    visuals.widgets.noninteractive.bg_fill = BG_ELEV;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    visuals.widgets.noninteractive.expansion = 0.0;

    visuals.widgets.inactive.bg_fill = BG_SOFT;
    visuals.widgets.inactive.weak_bg_fill = BG_SOFT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x47, 0x55, 0x69));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = BG_HOVER;
    visuals.widgets.active.weak_bg_fill = ACCENT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = BG_SOFT;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = Color32::from_rgb(0x2b, 0x33, 0x6b);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_HOVER);
    visuals.hyperlink_color = ACCENT_HOVER;
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(8);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(19.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        ),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.interact_size.y = 26.0;
    ctx.set_style(style);
}
