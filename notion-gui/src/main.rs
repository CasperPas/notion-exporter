//! Notion Export GUI — browse the Notion page tree, pick pages, export Markdown.
//!
//! The pipeline lives in the library crate (`lib.rs`: notion_api, tree,
//! fsname, export, ui); this binary only adds the eframe app shell.

use std::sync::Arc;

use eframe::egui;
use notion_gui::ui;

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

/// Load the first available Windows CJK system font as an extra fallback so
/// Japanese/Chinese/Korean page titles render. Nothing is embedded in the
/// binary (keeps the exe small); only one font is loaded (keeps idle RAM low).
/// Latin/Vietnamese stay covered by the built-in default fonts.
fn install_cjk_fallback(ctx: egui::Context) {
    const CANDIDATES: &[&str] = &[
        "meiryo.ttc",   // Japanese (smallest of the common ones)
        "msgothic.ttc", // Japanese
        "YuGothR.ttc",  // Japanese
        "malgun.ttf",   // Korean
        "mingliub.ttc", // Traditional Chinese
    ];
    let dir = std::path::Path::new(r"C:\Windows\Fonts");
    let Some(file) = CANDIDATES.iter().find(|f| dir.join(f).is_file()) else {
        return;
    };
    let Ok(bytes) = std::fs::read(dir.join(file)) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    let name = format!("system-cjk-{file}");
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
            .with_min_inner_size([700.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Notion Export",
        options,
        Box::new(|cc| Ok(Box::new(NotionApp::new(cc)))),
    )
}
