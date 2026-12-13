//! egui panels: token connect, page tree with tri-state checkboxes, export bar.
//!
//! All network work runs on background threads; this module only polls their
//! channels each frame, so the UI never blocks.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use egui::{Context, RichText};

use crate::export::{self, Event, Stats};
use crate::load;
use crate::notion_api::{NotionClient, NotionError};
use crate::tree::{ExportPage, NodeState, TreeModel};

pub(crate) enum LoadEvent {
    /// `found` = pages seen so far (search exposes no total); `(done, total)`
    /// = untitled-page previews finished.
    Progress { found: usize, done: usize, total: usize },
    Done(TreeModel, usize), // tree + database-rows skipped
    Err(String),
}

pub(crate) enum ConnectEvent {
    Done(String),
    Err(String),
}

#[derive(Default)]
pub struct AppState {
    // Connection
    pub(crate) token: String,
    pub(crate) connecting: bool,
    pub(crate) connected_as: Option<String>,
    pub(crate) connect_error: Option<String>,
    pub(crate) connect_rx: Option<Receiver<ConnectEvent>>,
    // Tree
    pub(crate) tree: Option<TreeModel>,
    pub(crate) loading: bool,
    pub(crate) load_rx: Option<Receiver<LoadEvent>>,
    pub(crate) load_error: Option<String>,
    pub(crate) load_found: usize,
    pub(crate) load_done: usize,
    pub(crate) load_total: usize,
    pub(crate) db_rows_skipped: usize,
    pub(crate) filter: String,
    // Export
    pub(crate) out_dir: String,
    pub(crate) format: usize, // 0 = Markdown (only option for now)
    pub(crate) force: bool,
    pub(crate) exporting: bool,
    pub(crate) export_rx: Option<Receiver<Event>>,
    pub(crate) cancel: Option<Arc<AtomicBool>>,
    pub(crate) progress: (usize, usize),
    pub(crate) log: Vec<String>,
    pub(crate) summary: Option<String>,
}

impl AppState {
    /// Signal a running export worker to stop (used on window close).
    pub fn request_cancel(&self) {
        if let Some(c) = &self.cancel {
            c.store(true, Ordering::Relaxed);
        }
    }
}

fn err_string(e: NotionError) -> String {
    e.to_string()
}

fn push_log(app: &mut AppState, line: String) {
    app.log.push(line);
    if app.log.len() > 200 {
        app.log.drain(..app.log.len() - 200);
    }
}

/// Drain background channels; repaints when anything arrived.
fn poll(app: &mut AppState, ctx: &Context) {
    // Collect first (immutable borrow of the channel), then mutate state.
    let mut connect_events = Vec::new();
    if let Some(rx) = &app.connect_rx {
        while let Ok(ev) = rx.try_recv() {
            connect_events.push(ev);
        }
    }
    for ev in connect_events {
        match ev {
            ConnectEvent::Done(name) => {
                app.connecting = false;
                app.connected_as = Some(name);
                app.connect_error = None;
            }
            ConnectEvent::Err(e) => {
                app.connecting = false;
                app.connected_as = None;
                app.connect_error = Some(e);
            }
        }
        ctx.request_repaint();
    }
    let mut load_events = Vec::new();
    if let Some(rx) = &app.load_rx {
        while let Ok(ev) = rx.try_recv() {
            load_events.push(ev);
        }
    }
    for ev in load_events {
        match ev {
            LoadEvent::Progress { found, done, total } => {
                app.load_found = found;
                app.load_done = done;
                app.load_total = total;
            }
            LoadEvent::Done(tree, db) => {
                app.loading = false;
                app.tree = Some(tree);
                app.db_rows_skipped = db;
                app.load_error = None;
            }
            LoadEvent::Err(e) => {
                app.loading = false;
                app.load_error = Some(e);
            }
        }
        ctx.request_repaint();
    }
    let mut export_events = Vec::new();
    if let Some(rx) = &app.export_rx {
        while let Ok(ev) = rx.try_recv() {
            export_events.push(ev);
        }
    }
    for ev in export_events {
        match ev {
            Event::Page { path, words, skipped } => push_log(
                app,
                if skipped { format!("skip  {path}") } else { format!("ok    {path} ({words} words)") },
            ),
            Event::Failed { title, error } => push_log(app, format!("FAIL  {title}: {error}")),
            Event::Warn { title, message } => push_log(app, format!("warn  {title}: {message}")),
            Event::Progress { done, total } => app.progress = (done, total),
            Event::Done { stats, cancelled } => {
                app.exporting = false;
                app.summary = Some(format_summary(&stats, cancelled));
            }
        }
        ctx.request_repaint();
    }
    if app.connecting || app.loading || app.exporting {
        ctx.request_repaint();
    }
}

fn format_summary(stats: &Stats, cancelled: bool) -> String {
    let empty = if stats.empty > 0 { format!(", empty: {}", stats.empty) } else { String::new() };
    format!(
        "{} — written: {} files, skipped: {}{}, words: {}, errors: {}",
        if cancelled { "Cancelled" } else { "Done" },
        stats.written,
        stats.skipped,
        empty,
        stats.words,
        stats.failures.len()
    )
}

fn start_connect(app: &mut AppState) {
    let token = app.token.trim().to_string();
    if token.is_empty() {
        app.connect_error = Some("Token is empty".into());
        return;
    }
    let (tx, rx) = channel();
    app.connecting = true;
    app.connect_rx = Some(rx);
    std::thread::spawn(move || {
        let result = NotionClient::new(token).and_then(|mut c| c.whoami());
        let ev = match result {
            Ok(name) => ConnectEvent::Done(name),
            Err(e) => ConnectEvent::Err(err_string(e)),
        };
        let _ = tx.send(ev);
    });
}

fn start_load(app: &mut AppState) {
    let token = app.token.trim().to_string();
    let (tx, rx) = channel();
    app.loading = true;
    app.load_rx = Some(rx);
    app.load_found = 0;
    app.load_done = 0;
    app.load_total = 0;
    std::thread::spawn(move || {
        let client = match NotionClient::new(token) {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(LoadEvent::Err(err_string(e)));
                return;
            }
        };
        let result = load::load_workspace(client, |p| {
            let ev = match p {
                load::LoadProgress::Found(found) => {
                    LoadEvent::Progress { found, done: 0, total: 0 }
                }
                load::LoadProgress::Preview { done, total } => {
                    LoadEvent::Progress { found: 0, done, total }
                }
            };
            let _ = tx.send(ev);
        });
        let ev = match result {
            Ok((tree, db)) => LoadEvent::Done(tree, db),
            Err(e) => LoadEvent::Err(err_string(e)),
        };
        let _ = tx.send(ev);
    });
}

fn start_export(app: &mut AppState) {
    let Some(tree) = app.tree.as_ref() else { return };
    let pages: Vec<ExportPage> = tree.export_selection();
    if pages.is_empty() {
        app.summary = Some("No pages selected".into());
        return;
    }
    let out = PathBuf::from(app.out_dir.trim());
    if out.as_os_str().is_empty() {
        app.summary = Some("No destination folder chosen".into());
        return;
    }
    let token = app.token.trim().to_string();
    let force = app.force;
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    app.exporting = true;
    app.export_rx = Some(rx);
    app.cancel = Some(cancel.clone());
    app.progress = (0, 0);
    app.summary = None;
    app.log.clear();
    std::thread::spawn(move || {
        let mut client = match NotionClient::new(token) {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(Event::Failed { title: "client".into(), error: err_string(e) });
                // Always emit Done so the UI leaves the "exporting" state.
                let _ = tx.send(Event::Done { stats: Stats::default(), cancelled: false });
                return;
            }
        };
        // Lets retry/rate-limit sleeps be interrupted by "Cancel".
        client.set_cancel(cancel.clone());
        export::run(&mut client, &out, &pages, force, &cancel, tx);
    });
}

pub fn show(app: &mut AppState, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    poll(app, &ctx);
    top_panel(app, ui);
    bottom_panel(app, ui);
    central_panel(app, ui);
}

fn top_panel(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::top("top").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("Token:");
            let pw = egui::TextEdit::singleline(&mut app.token)
                .password(true)
                .hint_text("ntn_... or secret_...");
            if ui.add_enabled(!app.connecting && !app.exporting, pw).lost_focus() {
                app.token = app.token.trim().to_string();
            }
            if ui
                .add_enabled(!app.connecting && !app.exporting, egui::Button::new("Connect"))
                .clicked()
            {
                start_connect(app);
            }
            if let Some(name) = &app.connected_as {
                ui.colored_label(egui::Color32::GREEN, format!("✓ {name}"));
            }
            if let Some(e) = &app.connect_error {
                ui.colored_label(egui::Color32::RED, e);
            }
            if app.connecting {
                ui.spinner();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(app.connected_as.is_some() && !app.loading && !app.exporting, egui::Button::new("Load pages"))
                    .clicked()
                {
                    start_load(app);
                }
            });
        });
        if app.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                if app.load_total == 0 {
                    // Search phase: cursor pagination exposes no total, so we
                    // can only report the running count honestly.
                    ui.label(format!("Searching pages… found {}", app.load_found));
                } else {
                    ui.label(format!(
                        "Page previews ({}/{})",
                        app.load_done, app.load_total
                    ));
                    ui.add(
                        egui::ProgressBar::new(
                            app.load_done as f32 / app.load_total.max(1) as f32,
                        )
                        .desired_width(240.0),
                    );
                }
            });
        }
        if let Some(e) = &app.load_error {
            ui.colored_label(egui::Color32::RED, e);
        }
    });
}

fn central_panel(app: &mut AppState, ui: &mut egui::Ui) {
    egui::CentralPanel::default().show(ui, |ui| {
        let filter = app.filter.clone();
        let Some(tree) = app.tree.as_mut() else {
            ui.horizontal(|ui| {
                ui.label("Enter token → Connect → Load pages.");
            });
            return;
        };
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(&mut app.filter).desired_width(180.0));
            if ui.button("Select all").clicked() {
                tree.select_all();
            }
            if ui.button("Clear").clicked() {
                tree.clear_all();
            }
            ui.separator();
            ui.label(format!("selected: {}", tree.selected_count()));
            if app.db_rows_skipped > 0 {
                ui.label(RichText::new(format!("({} database rows skipped)", app.db_rows_skipped)).weak());
            }
        });
        ui.separator();
        // One flat pass over the exact render order — each row drawn once.
        let order = tree.render_order(&filter);
        let filtering = !filter.trim().is_empty();
        egui::ScrollArea::vertical().show(ui, |ui| {
            if filtering && order.is_empty() {
                ui.weak("No pages match the filter.");
            }
            for i in order {
                render_node(tree, ui, i);
            }
        });
    });
}

fn render_node(tree: &mut TreeModel, ui: &mut egui::Ui, i: usize) {
    let has_children = !tree.nodes[i].children.is_empty();
    ui.horizontal(|ui| {
        ui.add_space(tree.nodes[i].depth as f32 * 18.0);
        if has_children {
            let arrow = if tree.expanded[i] { "▾" } else { "▸" };
            if ui.add(egui::Button::new(arrow).frame(false).small()).clicked() {
                tree.expanded[i] = !tree.expanded[i];
            }
        } else {
            ui.add_space(18.0);
        }
        // Tri-state checkbox: Selected/Unselected via Checkbox, Partial via ◐.
        // Any click flips the whole subtree (Selected -> deselect, else select).
        match tree.states[i] {
            NodeState::Partial => {
                if ui
                    .add(egui::Button::new(RichText::new("◐").monospace()).frame(false).small())
                    .clicked()
                {
                    tree.toggle(i);
                }
            }
            state => {
                let mut checked = state == NodeState::Selected;
                if ui.add(egui::Checkbox::new(&mut checked, "")).clicked() {
                    tree.toggle(i);
                }
            }
        }
        let title = tree.nodes[i].display_title();
        let label = if has_children {
            format!("{}  ({})", title, tree.counts[i])
        } else {
            title
        };
        ui.label(label);
    });
    // No recursion here: central_panel renders the flat order produced by
    // TreeModel::render_order, so every node is drawn exactly once.
}

fn bottom_panel(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::bottom("bottom").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("Destination folder:");
            ui.add(egui::TextEdit::singleline(&mut app.out_dir).desired_width(260.0));
            if ui.button("Browse…").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    app.out_dir = dir.to_string_lossy().to_string();
                }
            }
            ui.separator();
            ui.label("Format:");
            egui::ComboBox::from_id_salt("format")
                .selected_text("Markdown")
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.format, 0, "Markdown (default)");
                });
            ui.checkbox(&mut app.force, "Re-export all");
        });
        ui.horizontal(|ui| {
            let can_export = app.connected_as.is_some()
                && app.tree.as_ref().map(|t| t.selected_count() > 0).unwrap_or(false)
                && !app.out_dir.trim().is_empty()
                && !app.exporting;
            if ui.add_enabled(can_export, egui::Button::new("Export")).clicked() {
                start_export(app);
            }
            if app.exporting {
                if ui.button("Cancel").clicked() {
                    if let Some(c) = &app.cancel {
                        c.store(true, Ordering::Relaxed);
                    }
                }
                let (done, total) = app.progress;
                ui.add(egui::ProgressBar::new(if total > 0 { done as f32 / total as f32 } else { 0.0 })
                    .text(format!("{done}/{total}")));
            }
            if let Some(s) = &app.summary {
                ui.label(s);
            }
        });
        let tail: Vec<String> = app.log.iter().rev().take(3).cloned().collect();
        for line in tail.into_iter().rev() {
            ui.monospace(RichText::new(line).small().weak());
        }
    });
}
