---
phase: 6
title: "Harden + optimize"
status: todo
priority: P1
effort: "3h"
dependencies: [5]
---

# Phase 6: Harden + optimize

## Overview
Lock in the user's "small – light – fast – safe" constraints: audit the token, measure size/RAM, run
acceptance end-to-end against the existing `export/`, update the README.

## Requirements
- Functional:
  - E2E acceptance: export the 5 original sections (Page IDs in the README) to an empty folder → compare
    `manifest.json` against `export/manifest.json` (page names + word counts; small drift allowed from
    differently-handled unknown blocks — note any drift).
  - E2E resume: second run into the same folder → 100% skip, 0 re-download requests.
- Non-functional (measure and record the numbers in the report):
  - `cargo build --release` → binary ≤ 15 MB (check with `Get-Item`).
  - Idle RAM after the tree loads ≤ 150 MB (Task Manager / `Get-Process`).
  - Audit: `rg -n "token" notion-gui/src` → nowhere prints/writes the token; no `println!` containing
    the token variable; manifest/report contain no token.
  - `cargo clippy` no `panic` errors in library code; new dependencies = 0 (beyond the list).

## Architecture
No architecture changes — this phase is verification + patching. Every logic fix
(fsname/tree/export) must come with a test; UI fixes re-run the Phase 5 manual-test checklist.

## Related Code Files
- Modify: `notion-gui/src/*` (patch per findings)
- Modify: `README.md` (replace the Python run instructions with app usage + token
  safety note + revoke instructions)

## Implementation Steps
1. Run E2E acceptance with a real token (token currently in `notion-token.txt` — after use,
   remind the user to revoke it as the README says).
2. Measure binary size + idle RAM, record the numbers.
3. Audit the token (grep + carefully read all 6 src files).
4. `cargo clippy --all-targets` + fix meaningful warnings.
5. Update the README: "App GUI (Rust)" section — how to build/run, usage flow, comparison table vs the old
   Python pipeline; keep the NotebookLM limitations section.
6. If size/RAM numbers exceed the thresholds → cut dependencies (candidates: drop `rfd` and use a text box for the path,
   glow stays — it's the lightest; review eframe features).

## Success Criteria
- [x] E2E export matches `export/` (or drift noted with reasons).
- [x] Binary ≤ 15 MB, idle RAM ≤ 150 MB — numbers recorded in the plan's report.md.
- [x] Token audit 100% clean.
- [x] README updated.

## Risk Assessment
Word-count drift between Python and Rust from the counting method (`split()` vs unicode) or differing unknown-block splices
→ standardize: use the same formula as Python's approximate `len(md.split())`, i.e. `text.split_whitespace().count()`; if drift >5% on ≥5 pages,
adjust until it matches — do not accept silent drift. Broke signal: manifest comparison shows >5 pages drifting >5%.
