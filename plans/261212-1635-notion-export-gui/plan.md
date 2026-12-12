---
title: "Notion Export GUI (Rust/egui)"
description: "Rust GUI app: enter PAT, show Notion page tree with checkboxes, select subtree + destination folder, Markdown export with resume. Priorities: small binary, low RAM, fast, safe."
status: done
priority: P1
effort: "2-3d"
tags: [rust, egui, notion, gui]
created: 2026-12-12
---

# Notion Export GUI (Rust/egui)

## Overview

Turn the Python pipeline (`notion-export.py` + `group-for-notebooklm.py`) into a single-binary GUI
app written in Rust with **egui/eframe**. User enters a Personal API token → app lists
all Notion pages as a tree (matching parent/child structure in Notion) → user ticks
pages/child groups to export → picks destination folder + format (default & only: Markdown)
→ background export with progress, resume supported.

API logic ported **exactly** from the proven `notion-export.py`: throttle ~3 req/s, retry
429/5xx per `Retry-After`, `norm_id` normalizes UUIDs, `sanitize` for Windows filenames, `unique_name`
for collisions, splice `unknown_block_ids`, resume skips existing files.

## User constraints (approved brainstorm contract)

- **Small file:** release profile optimized for size (`opt-level="s"`, `lto`, `strip`, `panic="abort"`),
  minimal dependencies — EVERY added crate needs justification. Release binary target **≤ 15 MB**.
- **Low memory:** do NOT keep page content in RAM while loading the tree — only metadata
  (id, title, parent). Content exists only transiently while writing each page. Idle RAM target **≤ 150 MB**.
- **Fast:** bottleneck is Notion's rate limit (~3 req/s) so sequential is fine; search paginated with
  `page_size=100`; export runs on a background thread, never blocks the UI.
- **Safe:**
  - Token lives only in RAM + masked input widget (`egui` Password), NEVER written to disk/log/manifest.
  - TLS via **rustls** (reqwest, not openssl).
  - Filenames fully sanitized (Windows reserved names, forbidden characters, NFC, ≤120 chars) → no path traversal.
  - Never overwrite existing files unless "re-export all" is enabled.
  - API errors (401/403/429/network) shown clearly in the UI, no panic; export has a **Cancel** button.

## Non-goals

- No database row export, no NotebookLM source merging, no PDF/HTML/TXT.
- No multi-account, no automated CI/CD.
- The old Python pipeline will be **fully deleted after the app passes acceptance** (user decided — Phase 7),
  so no features are ported beyond what the app needs.

## Architecture

```
notion-gui/                  (new crate, same repo root directory)
├── Cargo.toml
└── src/
    ├── main.rs        (~150 lines) entry + eframe App + state machine
    ├── notion_api.rs  (~180 lines) NotionClient: rate limiter, retry, search_all, fetch_markdown, whoami
    ├── tree.rs        (~120 lines) PageNode, build_tree, tri-state selection, descendant count
    ├── fsname.rs      (~80 lines)  sanitize, unique_name, RESERVED (ported from Python)
    ├── export.rs      (~180 lines) ExportJob + worker thread, progress channel, manifest/report
    └── ui.rs          (~200 lines) render panels: token, tree, export controls
```

Every file < 200 lines (repo modularization rule). GUI ↔ worker communication:
`std::sync::mpsc` + `Arc<AtomicBool>` cancel flag — NO async runtime (saves size/RAM).

**Dependencies (frozen):** `eframe 0.38`, `egui 0.38`, `rfd 0.18` (folder picker),
`reqwest 0.13` (default-features off, `json` + `rustls-tls` + `blocking`), `serde 1.0`,
`serde_json 1.0`. No tokio, no comrak, no external logger.

## Goals

| # | Goal | Priority |
|---|------|----------|
| 1 | `.md` tree export matching current `export/` results when selecting the same 5 sections | P1 |
| 2 | Resume: rerun skips existing files, re-export-all flag | P1 |
| 3 | Token safety: masked, not persisted, clear 401/403 errors | P1 |
| 4 | Binary ≤ 15 MB, idle RAM ≤ 150 MB | P2 |
| 5 | Japanese/Chinese/special-character filenames valid on Windows | P1 |
| 6 | Clean up old Python pipeline after app works correctly (keep README) | P2 |

## Phases

| # | Phase | Status |
|---|-------|--------|
| 1 | [Phase 1: Crate scaffold](./phase-01-start.md) | Done |
| 2 | [Phase 2: Notion API client](./phase-02-notion-api-client.md) | Done |
| 3 | [Phase 3: Tree model + filename safety](./phase-03-tree-and-filenames.md) | Done |
| 4 | [Phase 4: Export worker](./phase-04-export-worker.md) | Done |
| 5 | [Phase 5: GUI egui](./phase-05-gui-egui.md) | Done |
| 6 | [Phase 6: Harden + optimize](./phase-06-harden-and-optimize.md) | Done |
| 7 | [Phase 7: Clean up old Python pipeline](./phase-07-cleanup.md) | Done |

## Success Criteria

- [x] `cargo test` fully green (fsname/tree/norm_id unit tests + export with mock API) — 21/21 pass.
- [x] Export the 5 original sections to an empty folder → file tree matches `export/` (cross-check word counts in `manifest.json`) — real E2E 13/12/2026: 120/120 pages match per-page word count (36,805 words), 0 mismatch 0 missing.
- [x] Second export run into the same folder → 100% pages skipped, no re-download requests — verified by unit test `resume_skips_without_api_calls` (mock: 0 API calls when files exist).
- [x] Wrong token → UI shows clear "Unauthorized", app does not crash, token not written anywhere — code path 401/403 → `NotionError::Auth` → red label; unit test `error_display_does_not_leak_token`; audit: token appears nowhere except RAM/headers.
- [x] Pages named `生成AI 開発 コンサル`, `WebRTC(hospitalia voice support)` produce valid Windows filenames — both are in the 5 E2E sections, export 0 errors.
- [x] Release build ≤ 15 MB; Task Manager idle RAM ≤ 150 MB; exporting 120 pages does not freeze the UI, Cancel works — binary 5.88 MB, RAM 137.4 MB, worker runs on its own thread (review confirmed UI is not blocked), Cancel interrupts retry sleeps too (unit test + closing the window auto-cancels).
- [x] After Phase 7: repo only has `README.md`, `notion-gui/`, `plans/`; README documents how to use the app — cleaned up + README rewritten 13/12/2026.

## Main risks

| Risk | Broke signal | Response |
|---|---|---|
| egui tree widget bugs on deep/large trees | Render lag, chaotic checkbox state | Tackle early in Phase 3 with a 1000-node tree test; fallback: `egui_extras` Table + indent |
| markdown v2 endpoint changes | 404/410 on fetch | Verified with Python script 11/12/2026; if it changes → catch error, show in UI, no crash |
| reqwest blocking + threads cause progress deadlock | UI freezes during export | Worker only sends events via channel, never calls egui context from another thread |

## Unresolved questions

- None. (Format: Markdown only; framework: egui; resume: yes — confirmed with user.)
