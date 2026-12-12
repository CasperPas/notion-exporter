---
phase: 1
title: "Crate scaffold"
status: todo
priority: P1
effort: "1h"
dependencies: []
---

# Phase 1: Crate scaffold

## Overview
Create crate `notion-gui/` with the finalized dependencies and empty module skeletons for later phases to fill in.

## Requirements
- Functional: `cargo run` opens an empty egui window; `cargo test` runs (0 tests).
- Non-functional: dependencies exactly the frozen list; size-optimized release profile already in place.

## Architecture
Standalone crate in `notion-gui/`, no dependency on Python code. Workspace = current repo directory
(crate placed alongside the Python scripts).

## Related Code Files
- Create: `notion-gui/Cargo.toml`
- Create: `notion-gui/src/main.rs` (empty App, window 900x640)
- Create: `notion-gui/src/{notion_api,tree,fsname,export,ui}.rs` (empty stubs)

## Implementation Steps
1. `cargo init notion-gui` (or create `Cargo.toml` by hand).
2. Declare dependencies at the exact finalized versions:
   ```toml
   [dependencies]
   eframe = { version = "0.38", default-features = false, features = ["glow", "default_fonts"] }
   egui = "0.38"
   rfd = "0.18"
   reqwest = { version = "0.13", default-features = false, features = ["json", "rustls-tls", "blocking"] }
   serde = { version = "1.0", features = ["derive"] }
   serde_json = "1.0"

   [profile.release]
   opt-level = "s"
   lto = "fat"
   codegen-units = 1
   panic = "abort"
   strip = true
   ```
3. `main.rs`: struct `NotionExportApp` implementing `eframe::App`, `ui.rs::show()` renders a placeholder.
4. Run `cargo run` to confirm the window opens; `cargo build --release` to confirm a clean build.

## Success Criteria
- [x] `cargo run` opens the egui window without errors.
- [x] `cargo build --release` succeeds, no blocking warnings.
- [x] Cargo.lock contains only dependencies from the list (+ required transitive deps).

## Risk Assessment
egui 0.38 may have changed its API vs old docs → if `default-features` causes missing fonts, enable
`default_fonts` (already added). Low risk.
