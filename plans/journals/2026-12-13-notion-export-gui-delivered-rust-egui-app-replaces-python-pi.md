---
title: Notion Export GUI delivered — Rust/egui app replaces Python pipeline
date: 2026-12-13
summary: "Built + reviewed + E2E-verified notion-gui (5.88 MB binary, 137 MB RAM, 120/120 pages match old manifest); cleaned up Python pipeline after user confirmation."
---

# Notion Export GUI delivered — Rust/egui app replaces Python pipeline

## What happened

- Completed notion-gui (Rust/egui 0.38) replacing the notion-export.py Python pipeline: PAT input -> page tree -> tri-state selection -> Markdown export with resume. Plan notion-export/261212-1635 closed, all 7 phases done.
- Fixed 3 real bugs found by tests: tree descendant counts computed in index order instead of bottom-up; pages with database parents silently dropped in NotionPage::from_value (bool::then(...)? returned None); tri-state selection lost information on leaf deselect (reworked to an own-flag model with derived states).
- egui/eframe 0.38 API surprises vs older docs: TopBottomPanel -> Panel::top/bottom, Password widget -> TextEdit::singleline().password(true), App::update -> App::ui, FontData index field for .ttc. reqwest 0.13 renamed feature rustls-tls -> rustls.
- Code-review subagent found 10 findings; all fixed: export deadlock on client construction failure (always send Done), silent filesystem errors (now reported as failures + log events), selected pages dropped under unselected parents (pass-through recursion in export_selection), filter matches hidden behind collapsed nodes (ignore collapse while filtering), sibling/root sort parity with Python (raw title), cancel latency (interruptible retry sleeps via cancel flag on NotionClient), export worker surviving window close (Drop sets cancel), eprintln warnings routed to GUI log (Event::Warn), stale .part cleanup, inert eframe wayland/x11 features removed.
- Verification: 21 unit tests green, clippy clean, release binary 5.88 MB (target <=15), idle RAM 137.4 MB (target <=150, includes 9 MB Meiryo CJK fallback font), live E2E against real API: 120/120 pages match the old Python manifest word-count exactly (36,805 words, 0 failures, 66 s).
- Phase 7 (user confirmed): deleted notion-export.py, group-for-notebooklm.py, probe-*.py, notion-token.txt, export/, notebooklm/; rewrote README.md for the app. Repo now holds README.md + notion-gui/ + plans/.

## Decision

- Split crate into lib + bin so integration tests (tests/e2e.rs) can drive the pipeline directly.
- CJK font loaded at runtime from C:\Windows\Fonts (first candidate found: Meiryo) instead of embedding — keeps binary small; one font only to keep RAM margin.
- E2E tolerates <=10% word-count drift vs the old manifest (content may change between runs) and the comparison is optional once the old export/ is gone.
- Token stays memory-only: masked field, never logged/persisted, error Display excludes it; NotionError::Cancelled added so cancel during retry backoff is not counted as a page failure.

## Next steps

- User should REVOKE the old PAT in Notion -> Settings -> Developer connections (token file deleted; app needs a fresh PAT per run).
- Repo is not a git repo yet — awaiting user decision on git init + first commit.
- Optional hardening: live wrong-token UI check and a second resume run into a real folder (both currently verified via unit tests only).

> Historical work record — not durable authority. Prefer docs/specs/ADRs for current decisions.
