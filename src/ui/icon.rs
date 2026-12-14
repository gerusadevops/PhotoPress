use eframe::egui::{self, TextureHandle};

use crate::ui::widgets::texture_from_rgba;

pub const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// RGBA icon for the OS window/dock, decoded from the embedded PNG.
pub fn window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?;
    let resized = image
        .resize_exact(256, 256, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    Some(egui::IconData {
        rgba: resized.into_raw(),
        width: 256,
        height: 256,
    })
}

/// Sets the application icon for the running OS where winit's window icon is
/// not applicable (macOS uses the dock icon instead).
pub fn install_platform_icon() {
    #[cfg(target_os = "macos")]
    {
        use objc2::AnyThread;
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::NSData;

        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let data = NSData::with_bytes(APP_ICON_PNG);
        let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: called on the main thread with a valid NSImage.
        unsafe {
            app.setApplicationIconImage(Some(&image));
        }
    }
}

pub fn load_icon_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?;
    let rgba = image.thumbnail(64, 64).to_rgba8();
    Some(texture_from_rgba(ctx, "app-icon", &rgba))
}
