---
phase: 4
title: "Export worker"
status: todo
priority: P1
effort: "4h"
dependencies: [2, 3]
---

# Phase 4: Export worker

## Overview
Port `export_page` + writing `manifest.json`/`report.md` from Python to Rust, running on a separate
background thread, reporting progress via channel, with a cancel flag and resume. Split into a trait for mock testing.

## Requirements
- Functional:
  - `trait NotionApi { fn fetch_markdown(&self, page_id) -> Result<String, NotionError>; }` —
    `NotionClient` implements it; tests use a mock.
  - Tree walk order: parent page written as `<Title>.md`, children written into folder `<Title>/` next to it
    (same layout as the current `export/`); pages at the same level share the used-name set.
  - Resume: file exists + size > 0 + not forced → skip (still recorded in manifest).
  - Force ("re-export all") → download and overwrite.
  - Per page: if the markdown does not start with `# <title>`, prepend a heading at the top of the file.
  - `unknown_block_ids` already spliced at the API layer (Phase 2).
  - Progress events via `mpsc::Sender`: `PageDone{path,words}`, `Skipped{path}`,
    `Failed{title,error}`, `Progress{done,total}`, `Finished{stats}`, `Cancelled`.
  - Cancel: `Arc<AtomicBool>` — checked before each page, stops cleanly (no partial files written).
  - Write `manifest.json` (id, title, path, words, depth) + `report.md` (totals, failures) into
    the destination folder when done/cancelled.
- Non-functional: RAM holds only 1 page at a time; no list of page contents kept.

## Architecture
`export.rs`: struct `ExportJob { api: Arc<dyn NotionApi>, out: PathBuf, force: bool,
cancel: Arc<AtomicBool>, tx: Sender<Event> }` + `fn run(job)`. Thread spawned in `main.rs`
(not spawned inside export.rs so tests can call `run` synchronously). Per-directory taken-name sets
like Python (lines 173-217).

## Related Code Files
- Modify: `notion-gui/src/export.rs`
- Modify: `notion-gui/src/notion_api.rs` (add `trait NotionApi`)

## Implementation Steps
1. Define `trait NotionApi` + implement it for `NotionClient`.
2. Port recursive `export_page` → stack-based loop (avoid stack overflow on deep trees):
   queue item `(node, dir, taken_files, taken_dirs, depth)`.
3. Resume check before calling the API (important: skipping costs NO request).
4. Gather stats + failures → write manifest/report (serde_json, `ensure_ascii` = keep UTF-8).
5. Test with `MockApi` (HashMap id→markdown):
   - 3 pages parent-child-grandchild → correct file + folder tree;
   - second run → all Skipped, mock API call count = 0;
   - force → all re-fetched;
   - failing page (mock returns Err) → lands in failures, other pages still export;
   - cancel midway → Finished/Cancelled, no partial files.

## Success Criteria
- [x] All 5 mock test scenarios above green.
- [x] `cargo test` makes no network calls.
- [x] Export 120 real pages (manual, token available): no freeze, progress correct,
      results match word counts in `export/manifest.json`.

## Risk Assessment
Writing files midway when cancelled/crashed → partial file misleads the next resume
(size > 0 but content missing).
Mitigation: write to a temp `.part` file then rename — guarantees the main file is always complete.
Broke signal: test finds 0-byte or truncated files → prevented by `.part`.
