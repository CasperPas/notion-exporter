---
phase: 5
title: "GUI egui"
status: in-progress
priority: P1
effort: "5h"
dependencies: [3, 4]
---

# Phase 5: GUI egui

## Overview
Combine the API client + tree + export worker into a complete app: token input screen, checkbox tree,
destination folder picker, format picker, progress + cancel. All network runs on background threads.

## Requirements
- Functional (flow in the order the user asked for):
  1. **Token panel:** `egui` Password edit (masked) + "Connect" button → `whoami` → show
     "✓ Connected: <name>" or a red error. Token trimmed of whitespace, not stored.
  2. **Load:** "Load page list" button → background thread runs `search_all_pages` → build tree →
     show the tree. Show pages found + db-rows skipped (non-goal).
  3. **Tree panel:** each node: tri-state checkbox + name + `(child page count)` + expand/collapse button
     (▸/▾, indent by depth). Filter text box: type to filter nodes by title (keep parent nodes of
     matching results). "Select all" / "Clear selection" buttons.
  4. **Export bar:** destination folder path (readonly text + "Browse…" button opening `rfd::FileDialog`),
     format combobox (only "Markdown (default)" — disable other selections),
     "Re-export all (skip resume)" checkbox, "Export" + "Cancel" buttons.
  5. **Progress:** progress bar (done/total), latest log lines (2-3 lines); on completion show
     summary (files written/skipped/failed, total words) + folder path.
- Non-functional: UI never blocks during load/export (thread + `mpsc::Receiver` polled with
  `try_recv` each frame); window resizable, min size 700x500; CJK text renders correctly
  (eframe `default_fonts` is Latin-only → embed a CJK font if glyphs are missing, see risk).

## Architecture
`main.rs`: state struct `App { phase: Phase enum, token: String, connected: Option<String>,
tree: TreeModel, export_tx/rx, cancel: Arc<AtomicBool>, ... }` implementing `eframe::App`.
`ui.rs`: `show(&mut self, ui)` function split into 3 regions `TopBottom` (token+load) / `Central` (tree,
`egui::ScrollArea::vertical`) / `Bottom` (export bar + progress). All heavy logic lives in
Phases 2-4; `ui.rs` only orchestrates.

## Related Code Files
- Modify: `notion-gui/src/main.rs`
- Modify: `notion-gui/src/ui.rs`
- Possible: `notion-gui/src/fonts/` (CJK font if needed)

## Implementation Steps
1. State machine: `Idle → Connecting → Ready(loading tree) → Browsing → Exporting → Done/Error`.
2. Token panel + connect (call `whoami` on a short-lived thread, receive the result via channel).
3. Load the tree on a background thread; receive `Vec<PageNode>` → `TreeModel::from_nodes`.
4. Recursive tree render inside ScrollArea: checkbox + label + expand state `Vec<bool>`;
   filter via `tree.retain_matching` view-only (selection unchanged).
5. Export bar + spawn worker `export::run` when Export is pressed (clone `Arc<dyn NotionApi>`).
6. Poll `try_recv` each frame → update progress bar + log; `Finished` → back to Browsing + summary.
7. Manual test checklist: wrong token; 120-page workspace; tick a subtree; filter; cancel mid-
   export; change destination folder; rerun (resume).

## Success Criteria
- [x] End-to-end flow with a real token: connect → load → select → export → see summary.
- [x] UI never freezes at any step (tested with a 120-page export).
- [x] CJK page names (生成AI Web, その他) render correctly in the tree.
- [x] Token never shown in clear text (masked), never appears in log/summary.

## Risk Assessment
The `egui` default font (Ubuntu-Latin) has no CJK/kanji glyphs → tofu boxes. Mitigation: detect via
`ui.fonts(|f| f.has_glyphs(...))` or simply embed a Noto Sans JP/VN subset in
`FontDefinitions` (adds ~2-4 MB to the binary — weigh against the "small file" constraint; if it blows the
budget, load the Windows system font Yu Gothic via `egui::FontData::from_static` at runtime,
not embedded in the binary — preferred approach). Broke signal: CJK test renders tofu boxes.
