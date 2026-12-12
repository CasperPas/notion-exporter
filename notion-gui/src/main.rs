//! Notion Export GUI — browse the Notion page tree, pick pages, export Markdown.
//!
//! The pipeline lives in the library crate (`lib.rs`: notion_api, tree,
//! fsname, export, ui); this binary only adds the eframe app shell.

// GUI app: no console window when launched on Windows.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::sync::Arc;

use eframe::egui;
use notion_gui::ui;

/// Window/taskbar icon: 256x256 RGBA pixels, generated from assets/app-icon.png.
const APP_ICON_RGBA: &[u8] = include_bytes!("../assets/app-icon.rgba");

/// Top-level application state shared by the UI and background threads.
pub struct NotionApp {
    pub inner: ui::AppState,
}

impl NotionApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_cjk_fallback(cc.egui_ctx.clone());
        Self {
            inner: ui::AppState::default(),
        }
    }
}

impl eframe::App for NotionApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui::show(&mut self.inner, ui);
    }
}

impl Drop for NotionApp {
    fn drop(&mut self) {
        // Window closed: stop any running export worker so its thread exits.
        self.inner.request_cancel();
    }
}

/// CJK font candidates per platform (first one that exists wins). Nothing is
/// embedded in the binary (keeps the exe small); only one font is loaded (keeps
/// idle RAM low). Latin/Vietnamese stay covered by the built-in default fonts.
fn cjk_font_candidates() -> Vec<std::path::PathBuf> {
    use std::path::Path;
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        let dir = Path::new(r"C:\Windows\Fonts");
        for f in ["meiryo.ttc", "msgothic.ttc", "YuGothR.ttc", "malgun.ttf", "mingliub.ttc"] {
            out.push(dir.join(f));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let dir = Path::new("/System/Library/Fonts");
        for f in ["Hiragino Sans.ttc", "PingFang.ttc", "STHeiti Light.ttc"] {
            out.push(dir.join(f));
        }
        out.push(Path::new("/Library/Fonts/Arial Unicode.ttf").to_path_buf());
    }
    #[cfg(target_os = "linux")]
    {
        let dirs = [
            "/usr/share/fonts/opentype/noto",
            "/usr/share/fonts/truetype/noto",
            "/usr/share/fonts/truetype/wqy",
            "/usr/share/fonts/truetype/droid",
        ];
        for f in [
            "NotoSansCJK-Regular.ttc",
            "NotoSansCJKsc-Regular.otf",
            "wqy-zenhei.ttc",
            "DroidSansFallbackFull.ttf",
            "DroidSansFallback.ttf",
        ] {
            for d in dirs {
                out.push(Path::new(d).join(f));
            }
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        // No known system-font locations: skip the CJK fallback.
    }
    out
}

/// Load the first available CJK system font as an extra fallback so
/// Japanese/Chinese/Korean page titles render.
fn install_cjk_fallback(ctx: egui::Context) {
    let Some(path) = cjk_font_candidates().into_iter().find(|p| p.is_file()) else {
        return;
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    let name = format!("system-cjk-{}", path.file_name().map(|s| s.to_string_lossy()).unwrap_or_default());
    // index 0 (default) = primary face of a .ttc collection.
    fonts
        .font_data
        .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.push(name);
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 640.0])
            .with_min_inner_size([700.0, 500.0])
            .with_icon(egui::IconData {
                rgba: APP_ICON_RGBA.to_vec(),
                width: 256,
                height: 256,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "Notion Export",
        options,
        Box::new(|cc| Ok(Box::new(NotionApp::new(cc)))),
    )
}
