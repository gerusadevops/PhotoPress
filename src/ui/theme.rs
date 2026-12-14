use std::sync::Arc;

use eframe::egui::{self, Color32};

pub const FONT_TITLE: f32 = 18.0;
pub const FONT_SECTION: f32 = 14.0;
pub const FONT_BODY: f32 = 12.0;
pub const FONT_SECTION_ICON: f32 = 16.0;
pub const SECTION_ICON_COLUMN: f32 = 20.0;
pub const SECTION_HEADER_HEIGHT: f32 = 20.0;

pub const COLOR_ACCENT: Color32 = Color32::from_rgb(240, 170, 60);
pub const COLOR_ON_ACCENT: Color32 = Color32::from_rgb(24, 26, 29);
pub const COLOR_TITLE: Color32 = COLOR_ACCENT;
pub const COLOR_SECTION: Color32 = Color32::from_rgb(232, 237, 242);
pub const COLOR_LABEL: Color32 = Color32::from_rgb(148, 157, 168);
pub const COLOR_MUTED: Color32 = Color32::from_rgb(118, 127, 139);
pub const COLOR_ERROR: Color32 = Color32::from_rgb(230, 110, 110);
pub const COLOR_SUCCESS: Color32 = Color32::from_rgb(120, 200, 120);
pub const COLOR_WARNING: Color32 = Color32::from_rgb(230, 190, 90);
pub const COLOR_SURFACE_DARK: Color32 = Color32::from_rgb(34, 38, 43);
pub const COLOR_BORDER: Color32 = Color32::from_rgb(64, 70, 78);

pub const ICON_FOLDER: &str = "\u{e0d7}";
pub const ICON_COMPRESSION: &str = "\u{e220}";
pub const ICON_WATERMARK: &str = "\u{e3bb}";
pub const ICON_OUTPUT: &str = "\u{e331}";
pub const ICON_PROCESS_DEFAULT: &str = "\u{e0ba}";
pub const ICON_PROCESS_AUTO_ENHANCE: &str = "\u{e220}";
pub const ICON_PROCESS_SHARPEN: &str = "\u{e3bb}";
pub const ICON_PROCESS_COLOR_PROFILE: &str = "\u{e331}";

pub fn configure_appearance(ctx: &egui::Context) {
    configure_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);

    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.text_styles = [
            (
                egui::TextStyle::Heading,
                egui::FontId::new(FONT_TITLE, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Body,
                egui::FontId::new(FONT_BODY, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Button,
                egui::FontId::new(FONT_BODY, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Small,
                egui::FontId::new(10.0, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Monospace,
                egui::FontId::new(FONT_BODY, egui::FontFamily::Monospace),
            ),
        ]
        .into();
        style.visuals.weak_text_color = Some(COLOR_MUTED);

        let border = Color32::from_rgb(96, 104, 114);
        let accent = COLOR_ACCENT;
        let background = Color32::from_rgb(28, 31, 35);
        let surface = Color32::from_rgb(42, 46, 51);
        let surface_hover = Color32::from_rgb(56, 61, 68);
        let surface_active = Color32::from_rgb(70, 76, 84);
        let text = Color32::from_rgb(226, 229, 233);

        let visuals = &mut style.visuals;
        visuals.panel_fill = background;
        visuals.window_corner_radius = egui::CornerRadius::ZERO;
        visuals.menu_corner_radius = egui::CornerRadius::ZERO;

        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::ZERO;
            widget.expansion = 0.0;
        }

        visuals.widgets.noninteractive.bg_fill = background;
        visuals.widgets.noninteractive.weak_bg_fill = background;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.inactive.bg_fill = surface;
        visuals.widgets.inactive.weak_bg_fill = surface;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, border);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.hovered.bg_fill = surface_hover;
        visuals.widgets.hovered.weak_bg_fill = surface_hover;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.active.bg_fill = surface_active;
        visuals.widgets.active.weak_bg_fill = surface_active;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.open.bg_fill = surface_hover;
        visuals.widgets.open.weak_bg_fill = surface_hover;
        visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, accent);
        visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.selection.bg_fill = Color32::from_rgb(88, 74, 40);
        visuals.selection.stroke = egui::Stroke::new(1.0, accent);
    });
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "jetbrains_mono".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "jetbrains_mono".to_owned());
    }
    fonts.font_data.insert(
        "lucide_icons".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/lucide-icons.ttf"
        ))),
    );
    fonts.families.insert(
        egui::FontFamily::Name("icons".into()),
        vec!["lucide_icons".to_owned()],
    );
    ctx.set_fonts(fonts);
}
