---
phase: 7
title: "Clean up old Python pipeline"
status: todo
priority: P2
effort: "30m"
dependencies: [6]
---

# Phase 7: Clean up old Python pipeline

## Overview
Once the Rust app passes acceptance (Phase 6), delete the entire old Python pipeline from the repo —
user decided: **delete everything, keep only the README**.

## Requirements
- Functional:
  - DELETE: `notion-export.py`, `group-for-notebooklm.py`, `probe-workspace.py`,
    `probe-roots.py`, `notion-token.txt`, `export/` (120 pages), `notebooklm/` (5 merged files).
  - KEEP: `README.md`, `plans/`, `notion-gui/`.
  - BEFORE deleting: remind the user (once, blocking) to confirm they backed up the token value if still needed —
    the app requires typing the token in manually; and remind them to revoke the old PAT in the Notion dashboard (in all cases,
    since the token file will be deleted but the token stays alive until revoked).
- Non-functional: repo clean after deletion — `Get-ChildItem` shows only README, notion-gui/, plans/.

## Architecture
No impact on app code. Order: Phase 6 passes → ask the user for final confirmation → delete → update the
README (drop all Python run instructions, replace with app usage; keep the NotebookLM limitations
section; add a note "old export data was deleted on <date>, recreate with the app if needed").

## Related Code Files
- Delete: `notion-export.py`, `group-for-notebooklm.py`, `probe-workspace.py`,
  `probe-roots.py`, `notion-token.txt`, `export/`, `notebooklm/`
- Modify: `README.md`

## Implementation Steps
1. Verify all Phase 6 success criteria are done (especially that E2E ran with a real token).
2. Remind the user: back up the token (if needed) + revoke the old PAT. Wait for confirmation.
3. `Remove-Item` the files/folders listed above (controlled deletion path by path, no broad wildcards).
4. Rewrite the README per the approach in Architecture.
5. Run `notion-gui` one last time to confirm the app doesn't depend on old files (the app does not read
   `notion-token.txt` — audited in Phase 6).

## Success Criteria
- [x] Repo only has: `README.md`, `notion-gui/`, `plans/`.
- [x] README no longer has Python instructions; app instructions are step-by-step runnable.
- [x] App still exports normally after deletion (test run on 1 small page).

## Risk Assessment
Deleting data the user hasn't finished uploading to NotebookLM → the blocking confirmation step in step 2 covers this.
Broke signal: user replies not backed up → stop, don't delete, report back.
