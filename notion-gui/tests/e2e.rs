//! End-to-end test against the live Notion API.
//!
//! Skipped unless `NOTION_E2E=1` is set and `../notion-token.txt` exists.
//! Exports the 5 sections from the original pipeline (old README.md) with the
//! real client and compares per-page word counts against the old Python
//! pipeline's `export/manifest.json`. Small content drift since the old run
//! (2026-12-11) is tolerated; broken exports are not.
//!
//! Run: `$env:NOTION_E2E='1'; cargo test --test e2e -- --nocapture`

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;

use notion_gui::export;
use notion_gui::notion_api::{norm_id, NotionClient, NotionPage};
use notion_gui::tree::TreeModel;

/// The 5 section roots exported by the original Python pipeline.
const ROOTS: [&str; 5] = [
    "1431d839b4744d5cbdcd4f95bafb6c2f", // Hospitalia
    "32c2c5c548528041a418f10ae4f5a7d1", // 生成AI Web
    "3ca2c5c5485280ff872ef4736b90ac44", // 生成AI 開発 コンサル
    "3d72c5c548528015847cc2cf63895db6", // WebRTC(hospitalia voice support)
    "3d72c5c5485280b0a649ffd8edd58ff3", // その他
];

#[test]
fn e2e_export_matches_python_manifest() {
    if std::env::var("NOTION_E2E").ok().as_deref() != Some("1") {
        eprintln!("skip: set NOTION_E2E=1 to run the live E2E test");
        return;
    }
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let token = std::fs::read_to_string(repo.join("notion-token.txt"))
        .expect("notion-token.txt missing")
        .trim()
        .to_string();
    assert!(!token.is_empty(), "token file is empty");

    let mut client = NotionClient::new(token).unwrap();
    let who = client.whoami().expect("token verify failed");
    eprintln!("connected as: {who}");

    let pages: Vec<NotionPage> = client
        .search_all_pages()
        .unwrap()
        .into_iter()
        .filter(|p| !p.is_db_row)
        .collect();
    eprintln!("searched {} doc pages", pages.len());
    let mut tree = TreeModel::build(&pages);

    // Select the 5 section subtrees (whole subtree per root).
    let mut found = 0;
    for root in ROOTS {
        match tree.find(root) {
            Some(i) => {
                tree.set_subtree(i, true);
                found += 1;
            }
            None => eprintln!("root not visible to this token: {root}"),
        }
    }
    assert_eq!(found, ROOTS.len(), "all 5 section roots must be visible");
    let selected = tree.export_selection();
    eprintln!(
        "export forest: {} root(s), {} page(s) selected",
        selected.len(),
        tree.selected_count()
    );

    let out = std::env::temp_dir().join(format!("notion-gui-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let (tx, _rx) = channel();
    let cancel = AtomicBool::new(false);
    let stats = export::run(&mut client, &out, &selected, false, &cancel, tx);
    eprintln!(
        "export done: written={} skipped={} words={} failures={}",
        stats.written,
        stats.skipped,
        stats.words,
        stats.failures.len()
    );
    for (t, e) in &stats.failures {
        eprintln!("  FAIL {t}: {e}");
    }
    assert!(
        stats.failures.is_empty(),
        "export must not have page failures"
    );

    // Compare per-page word counts against the old Python manifest, if the
    // old export is still around (it was removed in the pipeline cleanup).
    let old_manifest_path = repo.join("export/manifest.json");
    if !old_manifest_path.is_file() {
        eprintln!("skip compare: old export/manifest.json not present");
        let _ = std::fs::remove_dir_all(&out);
        assert!(stats.written + stats.skipped > 0, "nothing exported");
        return;
    }
    let old: Vec<serde_json::Value> = serde_json::from_str(
        &std::fs::read_to_string(old_manifest_path).unwrap(),
    )
    .unwrap();
    let old_map: HashMap<String, (String, usize)> = old
        .iter()
        .map(|e| {
            (
                norm_id(e["id"].as_str().unwrap()),
                (
                    e["title"].as_str().unwrap_or("?").to_string(),
                    e["words"].as_u64().unwrap_or(0) as usize,
                ),
            )
        })
        .collect();

    let new_manifest: Vec<serde_json::Value> = serde_json::from_str(
        &std::fs::read_to_string(out.join("manifest.json")).unwrap(),
    )
    .unwrap();
    let mut matched = 0;
    let mut mismatched = Vec::new();
    let mut new_ids = std::collections::HashSet::new();
    for e in &new_manifest {
        let id = norm_id(e["id"].as_str().unwrap());
        new_ids.insert(id.clone());
        let words = e["words"].as_u64().unwrap_or(0) as usize;
        match old_map.get(&id) {
            Some((_, old_words)) if *old_words == words => matched += 1,
            Some((title, old_words)) => {
                mismatched.push(format!("{title}: old={old_words} new={words}"))
            }
            None => mismatched.push(format!("not in old manifest: {}", e["title"])),
        }
    }
    let missing: Vec<&String> = old_map
        .iter()
        .filter(|(k, _)| !new_ids.contains(*k))
        .map(|(_, (title, _))| title)
        .collect();

    eprintln!(
        "compare: old={} matched={matched} mismatched={} missing={}",
        old_map.len(),
        mismatched.len(),
        missing.len()
    );
    for m in &mismatched {
        eprintln!("  DIFF   {m}");
    }
    for m in &missing {
        eprintln!("  MISSING {m}");
    }
    let _ = std::fs::remove_dir_all(&out);

    // Tolerate ≤10% drift (pages edited since the old run); fail otherwise.
    let drift = mismatched.len() + missing.len();
    assert!(
        drift <= old_map.len() / 10,
        "too much drift vs old manifest: {drift} of {}",
        old_map.len()
    );
}
