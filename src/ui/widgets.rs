use eframe::egui::{self, RichText, TextureHandle};
use image::{DynamicImage, RgbaImage};

use crate::ui::theme::{
    COLOR_ACCENT, COLOR_LABEL, COLOR_MUTED, COLOR_SECTION, FONT_BODY, FONT_SECTION,
    FONT_SECTION_ICON, SECTION_HEADER_HEIGHT, SECTION_ICON_COLUMN,
};

/// Fixed-width cell so every section icon sits on the same vertical line.
pub fn section_icon_cell(ui: &mut egui::Ui, glyph: &str, active: bool) {
    ui.add_sized(
        [SECTION_ICON_COLUMN, SECTION_HEADER_HEIGHT],
        egui::Label::new(section_icon(glyph, active)),
    );
}

pub fn icon_text(glyph: &str, size: f32, color: egui::Color32) -> RichText {
    RichText::new(glyph)
        .font(egui::FontId::new(
            size,
            egui::FontFamily::Name("icons".into()),
        ))
        .color(color)
}

pub fn section_icon(glyph: &str, active: bool) -> RichText {
    icon_text(
        glyph,
        FONT_SECTION_ICON,
        if active { COLOR_ACCENT } else { COLOR_MUTED },
    )
}

pub fn section_title(text: &str) -> RichText {
    RichText::new(text)
        .size(FONT_SECTION)
        .strong()
        .color(COLOR_SECTION)
}

pub fn option_label(text: &str) -> RichText {
    RichText::new(text).size(FONT_BODY).color(COLOR_LABEL)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).size(FONT_BODY).color(COLOR_MUTED)
}

pub fn texture_from_rgba(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    );
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

pub fn texture_from_dynamic(
    ctx: &egui::Context,
    name: &str,
    image: &DynamicImage,
    max_edge: u32,
) -> TextureHandle {
    let thumbnail = image.thumbnail(max_edge, max_edge).to_rgba8();
    texture_from_rgba(ctx, name, &thumbnail)
}
