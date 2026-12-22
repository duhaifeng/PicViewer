mod app;
mod decode;
mod formats;
mod gallery;
mod i18n;
mod loader;
#[cfg(target_os = "macos")]
mod macos_open;
mod theme;
mod thumb_cache;

use std::path::PathBuf;

use app::PicViewerApp;

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    macos_open::install();

    let initial_path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().to_string_lossy().starts_with('-'));

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 800.0])
        .with_min_inner_size([720.0, 480.0])
        .with_title("PicViewer");

    if cfg!(target_os = "macos") {
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "PicViewer",
        native_options,
        Box::new(move |cc| Ok(Box::new(PicViewerApp::new(cc, initial_path)))),
    )
}
