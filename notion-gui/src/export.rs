//! Background export worker — ported from Python `export_page` + manifest/report.
//!
//! Runs on its own thread; reports progress through an `mpsc` channel and
//! checks a cancel flag before every page. Files are written to `.part` first
//! and renamed, so an interrupted export never leaves a truncated file that
//! would fool the resume check.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use serde::Serialize;

use crate::fsname::{sanitize, unique_name};
use crate::notion_api::NotionApi;
use crate::tree::ExportPage;
use crate::untitled;

#[derive(Debug, Clone)]
pub enum Event {
    /// One page finished: `skipped` means it already existed (resume).
    Page { path: String, words: usize, skipped: bool },
    Failed { title: String, error: String },
    /// Non-fatal note (e.g. a block splice that failed) shown in the log.
    Warn { title: String, message: String },
    Progress { done: usize, total: usize },
    Done { stats: Stats, cancelled: bool },
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub written: usize,
    pub skipped: usize,
    /// Untitled pages whose content was blank — dropped without a file.
    pub empty: usize,
    pub words: usize,
    pub failures: Vec<(String, String)>,
}

#[derive(Serialize)]
struct ManifestEntry {
    id: String,
    title: String,
    path: String,
    words: usize,
    depth: usize,
}

fn words_of(text: &str) -> usize {
    text.split_whitespace().count()
}

struct Frame<'a> {
    page: &'a ExportPage,
    dir: PathBuf,
    depth: usize,
}

/// Export `pages` into `out`. Synchronous; the caller owns the thread.
pub fn run<A: NotionApi>(
    api: &mut A,
    out: &Path,
    pages: &[ExportPage],
    force: bool,
    cancel: &AtomicBool,
    tx: Sender<Event>,
) -> Stats {
    let mut stats = Stats::default();
    let mut manifest: Vec<ManifestEntry> = Vec::new();
    // Per output directory: (taken file stems, taken folder stems).
    let mut taken: HashMap<PathBuf, (HashSet<String>, HashSet<String>)> = HashMap::new();
    let total = count_pages(pages);
    let mut done = 0;

    let mut stack: Vec<Frame<'_>> = pages
        .iter()
        .rev()
        .map(|p| Frame { page: p, dir: out.to_path_buf(), depth: 0 })
        .collect();

    while let Some(frame) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let node = frame.page;
        let fallback = untitled::fallback(&node.id);
        let titled = !node.title.is_empty();

        // Untitled pages can only be named after seeing their content: blank
        // pages are dropped, the rest take a snippet of their text. The fetch
        // is kept for the write step, so the page is never requested twice.
        let mut fetched = None;
        let mut blank = false;
        if !titled {
            match api.fetch_markdown(&node.id) {
                Ok(md) => {
                    for w in api.take_warnings() {
                        let _ = tx.send(Event::Warn { title: fallback.clone(), message: w });
                    }
                    if untitled::is_blank(&md) {
                        blank = true;
                    } else {
                        fetched = Some(md);
                    }
                }
                Err(e) => {
                    if matches!(e, crate::notion_api::NotionError::Cancelled) {
                        break; // user cancelled mid-request; not a page failure
                    }
                    let msg = e.to_string();
                    stats.failures.push((fallback.clone(), msg.clone()));
                    let _ = tx.send(Event::Failed { title: fallback.clone(), error: msg });
                    // Python parity: a failed page skips its whole subtree.
                    done += 1;
                    let _ = tx.send(Event::Progress { done, total });
                    continue;
                }
            }
        }

        let title = if titled {
            node.title.clone()
        } else if let Some(md) = &fetched {
            untitled::snippet(md, untitled::PREVIEW_CHARS)
                .unwrap_or_else(|| fallback.clone())
        } else {
            fallback.clone() // blank page: only used for the child folder
        };
        let base = sanitize(&title, &fallback);
        let file_stem = {
            let (files, _dirs) = taken.entry(frame.dir.clone()).or_default();
            unique_name(&base, files)
        };
        let path = frame.dir.join(format!("{file_stem}.md"));

        if blank {
            // Nothing to write; children (if any) still export below.
            stats.empty += 1;
            let _ = tx.send(Event::Warn { title: fallback, message: "blank page - skipped".into() });
        } else if !force && path.is_file() && fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false) {
            // Resume: count words from the existing file. (An untitled page
            // may cost the fetch above — its name is only known afterwards.)
            let existing = fs::read_to_string(&path).unwrap_or_default();
            let w = words_of(&existing);
            stats.skipped += 1;
            stats.words += w;
            manifest.push(entry(node, &title, &path, out, w, frame.depth));
            // Clean a stale .part left by a crashed earlier run.
            let _ = fs::remove_file(path.with_extension("md.part"));
            let _ = tx.send(Event::Page { path: rel(&path, out), words: w, skipped: true });
        } else {
            let mut md = match fetched {
                Some(md) => md,
                None => match api.fetch_markdown(&node.id) {
                    Ok(md) => md,
                    Err(e) => {
                        if matches!(e, crate::notion_api::NotionError::Cancelled) {
                            break; // user cancelled mid-request; not a page failure
                        }
                        let msg = e.to_string();
                        stats.failures.push((title.clone(), msg.clone()));
                        let _ = tx.send(Event::Failed { title: title.clone(), error: msg });
                        done += 1;
                        let _ = tx.send(Event::Progress { done, total });
                        continue;
                    }
                },
            };
            // Surface any non-fatal block-splice warnings in the log.
            for w in api.take_warnings() {
                let _ = tx.send(Event::Warn { title: title.clone(), message: w });
            }
            if !md.trim_start().starts_with(&format!("# {title}")) {
                md = format!("# {title}\n\n{md}");
            }
            let part = path.with_extension("md.part");
            match write_atomic(&part, &path, &md) {
                Ok(()) => {
                    let w = words_of(&md);
                    stats.written += 1;
                    stats.words += w;
                    manifest.push(entry(node, &title, &path, out, w, frame.depth));
                    let _ = tx.send(Event::Page { path: rel(&path, out), words: w, skipped: false });
                }
                Err(e) => {
                    // Disk full / permissions / bad out_dir: report, keep going.
                    let msg = format!("write failed: {e}");
                    stats.failures.push((title.clone(), msg.clone()));
                    let _ = tx.send(Event::Failed { title: title.clone(), error: msg });
                }
            }
        }

        done += 1;
        let _ = tx.send(Event::Progress { done, total });

        // Children go into a sibling folder named after the page (folder name
        // is only reserved when actually used, like the Python exporter).
        if !node.children.is_empty() {
            let dir_stem = {
                let (_files, dirs) = taken.entry(frame.dir.clone()).or_default();
                unique_name(&base, dirs)
            };
            let child_dir = frame.dir.join(&dir_stem);
            match fs::create_dir_all(&child_dir) {
                Ok(()) => {
                    for child in node.children.iter().rev() {
                        stack.push(Frame { page: child, dir: child_dir.clone(), depth: frame.depth + 1 });
                    }
                }
                Err(e) => {
                    let msg = format!("cannot create folder '{}': {e}", child_dir.display());
                    stats.failures.push((title.clone(), msg.clone()));
                    let _ = tx.send(Event::Failed { title, error: msg });
                }
            }
        }
    }

    let cancelled = cancel.load(Ordering::Relaxed);
    if let Err(e) = write_reports(out, &manifest, &stats, total, cancelled) {
        let _ = tx.send(Event::Failed { title: "reports".into(), error: e.to_string() });
    }
    let _ = tx.send(Event::Done { stats: stats.clone(), cancelled });
    stats
}

fn count_pages(pages: &[ExportPage]) -> usize {
    pages.iter().map(|p| 1 + count_pages(&p.children)).sum()
}

fn entry(page: &ExportPage, title: &str, path: &Path, out: &Path, words: usize, depth: usize) -> ManifestEntry {
    ManifestEntry {
        id: page.id.clone(),
        title: title.to_string(),
        path: rel(path, out),
        words,
        depth,
    }
}

fn rel(path: &Path, out: &Path) -> String {
    path.strip_prefix(out)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Write to `<path>.part` then rename — the final path is never half-written.
fn write_atomic(part: &Path, path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = part.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(part, content)?;
    fs::rename(part, path)
}

fn write_reports(out: &Path, manifest: &[ManifestEntry], stats: &Stats, total: usize, cancelled: bool) -> std::io::Result<()> {
    fs::create_dir_all(out)?;
    if let Ok(json) = serde_json::to_string_pretty(manifest) {
        fs::write(out.join("manifest.json"), json)?;
    }
    let mut report = vec![
        "# Notion export report".to_string(),
        String::new(),
        if cancelled { "- CANCELLED by user".to_string() } else { "- Finished".to_string() },
        format!("- pages selected: {total}"),
        format!("- files written: {}", stats.written),
        format!("- files skipped (already present): {}", stats.skipped),
    ];
    if stats.empty > 0 {
        report.push(format!("- blank untitled pages skipped: {}", stats.empty));
    }
    report.extend([
        format!("- total words: {}", stats.words),
        format!("- failures: {}", stats.failures.len()),
        String::new(),
    ]);
    for (title, err) in &stats.failures {
        report.push(format!("- FAILED: {title}: {err}"));
    }
    fs::write(out.join("report.md"), report.join("\n"))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap as Map;
    use std::sync::mpsc::channel;

    use super::*;

    struct MockApi {
        pages: Map<String, String>,
        calls: usize,
        fail_ids: Vec<String>,
    }

    impl MockApi {
        fn new() -> Self {
            Self { pages: Map::new(), calls: 0, fail_ids: Vec::new() }
        }
        fn with(mut self, id: &str, md: &str) -> Self {
            self.pages.insert(id.into(), md.into());
            self
        }
    }

    impl NotionApi for MockApi {
        fn fetch_markdown(&mut self, page_id: &str) -> Result<String, crate::notion_api::NotionError> {
            self.calls += 1;
            if self.fail_ids.iter().any(|f| f == page_id) {
                return Err(crate::notion_api::NotionError::Api { code: 500, message: "boom".into() });
            }
            Ok(self.pages.get(page_id).cloned().unwrap_or_default())
        }
    }

    fn page(id: &str, title: &str, children: Vec<ExportPage>) -> ExportPage {
        ExportPage { id: id.into(), title: title.into(), children }
    }

    #[test]
    fn writes_tree_layout() {
        let dir = std::env::temp_dir().join(format!("ng-test-layout-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut api = MockApi::new().with("a", "content A").with("b", "content B");
        let pages = vec![page("a", "A", vec![page("b", "B", vec![])])];
        let (tx, _rx) = channel();
        let stats = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert_eq!(stats.written, 2);
        assert!(dir.join("A.md").is_file());
        assert!(dir.join("A").join("B.md").is_file());
        assert!(dir.join("manifest.json").is_file());
        assert!(dir.join("report.md").is_file());
        assert!(!dir.join("A").join("A.md.part").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_skips_without_api_calls() {
        let dir = std::env::temp_dir().join(format!("ng-test-resume-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pages = vec![page("a", "A", vec![])];
        let (tx, _rx) = channel();
        let mut api = MockApi::new().with("a", "# A\n\nhello");
        let s1 = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx.clone());
        assert_eq!(s1.written, 1);
        let s2 = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert_eq!(s2.skipped, 1);
        assert_eq!(api.calls, 1, "resume must not re-fetch");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn force_refetches() {
        let dir = std::env::temp_dir().join(format!("ng-test-force-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pages = vec![page("a", "A", vec![])];
        let (tx, _rx) = channel();
        let mut api = MockApi::new().with("a", "# A\n\nhello");
        run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx.clone());
        let s = run(&mut api, &dir, &pages, true, &AtomicBool::new(false), tx);
        assert_eq!(s.written, 1);
        assert_eq!(api.calls, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failure_skips_subtree_but_others_continue() {
        let dir = std::env::temp_dir().join(format!("ng-test-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut api = MockApi::new().with("b", "content B").with("c", "content C");
        api.fail_ids.push("a".into());
        let pages = vec![
            page("a", "A", vec![page("b", "B", vec![])]),
            page("c", "C", vec![]),
        ];
        let (tx, _rx) = channel();
        let stats = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert_eq!(stats.failures.len(), 1);
        assert!(!dir.join("A.md").exists());
        assert!(!dir.join("A").join("B.md").exists(), "failed page skips subtree");
        assert!(dir.join("C.md").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_stops_cleanly() {
        let dir = std::env::temp_dir().join(format!("ng-test-cancel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pages: Vec<ExportPage> = (0..5).map(|i| page(&format!("id{i}"), &format!("P{i}"), vec![])).collect();
        let (tx, rx) = channel();
        let cancel = AtomicBool::new(true); // cancel immediately
        let stats = run(&mut MockApi::new(), &dir, &pages, false, &cancel, tx);
        assert_eq!(stats.written, 0);
        let events: Vec<Event> = rx.try_iter().collect();
        assert!(matches!(events.last(), Some(Event::Done { cancelled: true, .. })));
        assert!(!dir.join("P0.md").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_titles_get_unique_names() {
        let dir = std::env::temp_dir().join(format!("ng-test-dup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut api = MockApi::new().with("a1", "one").with("a2", "two");
        let pages = vec![page("a1", "Same", vec![]), page("a2", "Same", vec![])];
        let (tx, _rx) = channel();
        run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert!(dir.join("Same.md").is_file());
        assert!(dir.join("Same 2.md").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn untitled_page_takes_a_content_snippet() {
        let dir = std::env::temp_dir().join(format!("ng-test-untitled-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut api = MockApi::new().with("u1", "Buy groceries and walk the dog");
        let pages = vec![page("u1", "", vec![])];
        let (tx, _rx) = channel();
        let stats = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert_eq!(stats.written, 1);
        assert_eq!(stats.empty, 0);
        assert!(dir.join("Buy groceries and walk the dog.md").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blank_untitled_page_is_skipped_but_children_export() {
        let dir = std::env::temp_dir().join(format!("ng-test-blank-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut api = MockApi::new().with("b1", "child content");
        // Untitled blank parent, id "u2..." -> fallback folder "untitled-u2".
        let pages = vec![page("u2", "", vec![page("b1", "Child", vec![])])];
        let (tx, rx) = channel();
        let stats = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert_eq!(stats.written, 1);
        assert_eq!(stats.empty, 1);
        assert!(!dir.join("untitled-u2.md").exists(), "blank page writes no file");
        assert!(dir.join("untitled-u2").join("Child.md").is_file(), "children still export");
        let events: Vec<Event> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(e, Event::Warn { message, .. } if message.contains("blank"))));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn untitled_page_without_text_falls_back_to_id() {
        let dir = std::env::temp_dir().join(format!("ng-test-imgonly-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut api = MockApi::new().with("img123456789", "![photo](photo.png)");
        let pages = vec![page("img123456789", "", vec![])];
        let (tx, _rx) = channel();
        let stats = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert_eq!(stats.written, 1, "image-only pages are not blank");
        assert!(dir.join("untitled-img12345.md").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn untitled_resume_skips_without_rewriting() {
        let dir = std::env::temp_dir().join(format!("ng-test-untitled-resume-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pages = vec![page("r1", "", vec![])];
        let (tx, _rx) = channel();
        let mut api = MockApi::new().with("r1", "Plan for the week");
        let s1 = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx.clone());
        assert_eq!(s1.written, 1);
        assert!(dir.join("Plan for the week.md").is_file());
        // Second run: the name is re-derived (one fetch), then the existing
        // file is detected and counted as skipped.
        let s2 = run(&mut api, &dir, &pages, false, &AtomicBool::new(false), tx);
        assert_eq!(s2.skipped, 1);
        assert_eq!(s2.written, 0);
        assert_eq!(api.calls, 2);
        let _ = fs::remove_dir_all(&dir);
    }
}