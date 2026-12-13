//! The "Load pages" pipeline, independent of egui so it can be tested
//! (and driven by integration tests) with the real API client.
//!
//! Two phases, in order:
//! 1. Search — paginated `/search`, 100 pages per round-trip. The API exposes
//!    no total (cursor pagination), so progress can only be "found so far".
//! 2. Previews — every untitled page gets one throttled markdown fetch to
//!    derive a short content snippet for its tree label. This phase has a
//!    real total, so the UI can show a proper progress bar (done/total).

use crate::notion_api::{NotionApi, NotionClient, NotionError, NotionPage};
use crate::tree::TreeModel;
use crate::untitled;

/// Progress updates emitted while [load_workspace] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadProgress {
    /// Search batch finished: `found` doc pages seen so far (no total known).
    Found(usize),
    /// Preview phase: `done` of `total` untitled pages fetched.
    Preview { done: usize, total: usize },
}

/// Full workspace load: search → tree build → untitled-page previews.
/// Calls `on_progress` as work advances; returns the tree and the number of
/// database rows that were skipped (rows are not exportable documents).
pub fn load_workspace(
    mut client: NotionClient,
    mut on_progress: impl FnMut(LoadProgress),
) -> Result<(TreeModel, usize), NotionError> {
    let pages: Vec<NotionPage> = client.search_all_pages_with(|found| {
        on_progress(LoadProgress::Found(found));
    })?;
    let db_rows = pages.iter().filter(|p| p.is_db_row).count();
    let doc_pages: Vec<NotionPage> =
        pages.into_iter().filter(|p| !p.is_db_row).collect();
    let mut tree = TreeModel::build(&doc_pages);

    let untitled: Vec<usize> = (0..tree.nodes.len())
        .filter(|i| tree.nodes[*i].title.is_empty())
        .collect();
    // Announce the total up front so a progress bar can show 0/N immediately.
    if !untitled.is_empty() {
        on_progress(LoadProgress::Preview { done: 0, total: untitled.len() });
    }
    for (k, i) in untitled.iter().enumerate() {
        let id = tree.nodes[*i].id.clone();
        // Fetch failures are non-fatal: the node keeps its id-based fallback.
        if let Ok(md) = client.fetch_markdown(&id) {
            let _ = client.take_warnings(); // load-time splices are cosmetic
            tree.set_preview(*i, untitled::snippet(&md, untitled::PREVIEW_CHARS));
        }
        on_progress(LoadProgress::Preview { done: k + 1, total: untitled.len() });
    }
    Ok((tree, db_rows))
}