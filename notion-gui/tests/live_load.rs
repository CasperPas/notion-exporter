//! Live smoke test for the "Load pages" pipeline against the real Notion API.
//!
//! Skipped unless `NOTION_LIVE=1` is set; the token comes from the
//! `NOTION_LIVE_TOKEN` environment variable (never persisted to disk).
//!
//! Run:
//!   `$env:NOTION_LIVE='1'; $env:NOTION_LIVE_TOKEN='<pat>'; cargo test --test live_load -- --nocapture`

use notion_gui::load::{self, LoadProgress};
use notion_gui::notion_api::NotionClient;

#[test]
fn live_load_reports_progress_and_previews() {
    if std::env::var("NOTION_LIVE").ok().as_deref() != Some("1") {
        eprintln!("skip: set NOTION_LIVE=1 to run the live load test");
        return;
    }
    let token = std::env::var("NOTION_LIVE_TOKEN").expect("NOTION_LIVE_TOKEN missing");
    let token = token.trim().to_string();
    assert!(!token.is_empty(), "token is empty");

    let mut client = NotionClient::new(token).expect("client init failed");
    let who = client.whoami().expect("token verify failed");
    eprintln!("connected as: {who}");

    let mut events: Vec<LoadProgress> = Vec::new();
    let (tree, db_rows) =
        load::load_workspace(client, |p| events.push(p)).expect("load_workspace failed");

    let doc_pages = tree.nodes.len();
    let untitled_count = tree.nodes.iter().filter(|n| n.title.is_empty()).count();
    let with_preview =
        tree.nodes.iter().filter(|n| n.title.is_empty() && n.preview.is_some()).count();

    // Search phase: batch counts must be non-decreasing and end at the raw
    // page count (doc pages + database rows, which the tree drops).
    let found: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            LoadProgress::Found(n) => Some(*n),
            LoadProgress::Preview { .. } => None,
        })
        .collect();
    assert!(!found.is_empty(), "search phase emitted no progress");
    assert!(found.windows(2).all(|w| w[0] <= w[1]), "found count went backwards: {found:?}");
    assert_eq!(
        *found.last().unwrap(),
        doc_pages + db_rows,
        "final found count != doc pages + db rows"
    );

    // Preview phase: consistent 0/N .. N/N sequence when untitled pages exist.
    let preview: Vec<(usize, usize)> = events
        .iter()
        .filter_map(|e| match e {
            LoadProgress::Preview { done, total } => Some((*done, *total)),
            LoadProgress::Found(_) => None,
        })
        .collect();
    if untitled_count > 0 {
        assert!(!preview.is_empty(), "untitled pages exist but no preview progress");
        assert!(preview.iter().all(|&(_, t)| t == untitled_count), "preview total != untitled count");
        assert_eq!(preview.first().unwrap().0, 0, "preview must announce 0/N up front");
        assert_eq!(preview.last().unwrap(), &(untitled_count, untitled_count), "preview never reached N/N");
    } else {
        assert!(preview.is_empty(), "no untitled pages but preview progress fired");
    }

    // Report for human eyes.
    eprintln!(
        "search: {} batch(es), raw pages={} | db rows skipped: {} | doc pages: {}",
        found.len(),
        doc_pages + db_rows,
        db_rows,
        doc_pages
    );
    eprintln!("untitled pages: {untitled_count} (previews fetched: {with_preview})");
    for n in tree.nodes.iter().filter(|n| n.title.is_empty()).take(5) {
        eprintln!("  {} -> {}", n.display_title(), n.id);
    }
}