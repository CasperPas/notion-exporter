---
phase: 3
title: "Tree model + filename safety"
status: todo
priority: P1
effort: "3h"
dependencies: [2]
---

# Phase 3: Tree model + filename safety

## Overview
Build the page tree from the API's flat list (port `build_tree`), manage tri-state selection for the UI,
and port `sanitize`/`unique_name` so filenames are safe on Windows. Foundation for the Phase 5 GUI.

## Requirements
- Functional:
  - `PageNode { id, title, parent_id, children: Vec<usize>, depth }` — metadata only, NO content.
  - `build_tree(pages) -> (roots, nodes)`: a page whose `parent.page_id` is in the set → child;
    otherwise (parent outside the set / database / workspace) → root. Sort children by title.
  - Per-node tri-state selection: `Selected | Partial | Unselected`. Ticking a parent → selects the whole subtree;
    a child changes → parent recomputes to Partial. `selected_ids()` returns the pages to export.
  - `descendant_count(node)` shows the descendant page count next to each node (so the user sees the scale before ticking).
  - `sanitize(name, fallback)`: NFC, strip `[<>:"/\|?*\x00-\x1f]`, collapse whitespace, trim `.`/spaces,
    append `_` to Windows reserved names (CON/PRN/AUX/NUL/COM1-9/LPT1-9), cap at 120 chars, empty → fallback.
  - `unique_name(base, taken) -> String`: append ` 2`, ` 3`… until no collision (case-insensitive compare),
    updating `taken`.
- Non-functional: the tree must handle ≥ 1000 nodes smoothly (a whole-workspace probe can be large).

## Architecture
`tree.rs` keeps a flat `Vec<PageNode>` + id→index map; selection is a parallel `Vec<NodeState]`.
No allocation proportional to child count when only a count is needed (memoized recursive count or precompute).
`fsname.rs` is separate because the export worker (Phase 4) also uses it.

## Related Code Files
- Modify: `notion-gui/src/tree.rs`
- Modify: `notion-gui/src/fsname.rs`
- Test: unit tests in both files

## Implementation Steps
1. `fsname.rs`: port `RESERVED`, `sanitize`, `unique_name` from Python (lines 40-42, 116-125, 163-170).
2. `tree.rs`: struct `PageNode`, `build_tree` ported from Python `build_tree` (lines 148-160) + normalize
   ids with `norm_id` when mapping parents.
3. Selection: enum `NodeState`, functions `set_subtree(node, selected)`, `recompute_ancestors`,
   `selected_ids`. Store `parent_index` to walk upward.
4. `descendant_count` precomputed once after build (walk children-before-parents order).
5. Test `sanitize`: `{"con","prn","a:b","a/b","  ","x".repeat(200),"生成AI 開発 コンサル",
   "WebRTC(hospitalia voice support)"}` → expected results.
6. Test `unique_name`: 2 pages with the same title → `Foo`, `Foo 2`; `taken` shared between files & folders.
7. Test `build_tree` + selection with a 5-page fixture with parent/child/grandchild: tick the parent → selected_ids
   has all 5; uncheck one leaf → parent becomes Partial.

## Success Criteria
- [x] `sanitize`/`unique_name`/`build_tree`/selection tests green.
- [x] 1000-node tree build + selection recompute < 50ms (quick benchmark in test).
- [x] No page content kept in `PageNode` (id/title/parent only).

## Risk Assessment
egui tree render + indent is the most bug-prone part (noted in the plan). This phase only builds the DATA model,
UI rendering in Phase 5 — separated so the logic can be tested without a GUI. If recursive selection recompute is slow
on very deep trees → switch to an iterative stack. Broke signal: 1000-node test > 200ms → optimize with memo.
