# Notion Export GUI

[![Release](https://img.shields.io/github/v/release/CasperPas/notion-exporter?label=release)](https://github.com/CasperPas/notion-exporter/releases/latest)
[![Build](https://github.com/CasperPas/notion-exporter/actions/workflows/build.yml/badge.svg)](https://github.com/CasperPas/notion-exporter/actions/workflows/build.yml)

Small Rust app that replaces the old Python export pipeline: paste a **Notion PAT** → browse the page tree → tick pages/subtrees → pick a destination folder → **export Markdown**. Binary ~6 MB · idle RAM ~76 MB · no installation needed (Windows + system CJK fonts).

## Features

- **Tri-state selection**: ticking a parent selects its whole subtree; `◐` marks a partial selection; name filtering auto-expands ancestors of matches.
- **Markdown export** via the official API (`GET /pages/{id}/markdown?markdown_version=v2`), folder tree mirrors the page hierarchy, Windows-safe filenames (reserved names, forbidden characters, ≤120 chars, duplicates become `Name 2`).
- **Resume**: re-running into the same folder skips existing (>0-byte) files with zero API calls; tick **Re-export all** to re-download everything.
- **UI never blocks**: page listing and export run on background threads with a progress bar and a **Cancel** button (cancel interrupts retry backoffs; closing the window cancels too).
- **Rate-limit friendly**: ~3 requests/s throttle, automatic retries on 429 (honoring `Retry-After`) and 5xx, up to 5 attempts.
- Oversized pages (>20,000 blocks) fetch missing blocks through `unknown_block_ids`; a `# <title>` heading is prepended when missing; database rows are skipped by default (the skipped count is shown).
- Japanese/Chinese/Korean titles render via a system-font fallback (Windows: Meiryo/Malgun/…; macOS: Hiragino/PingFang; Linux: Noto/WQY/Droid) — nothing is embedded in the binary.

## Build & run

```powershell
cd notion-gui
cargo build --release
# → notion-gui\target\release\notion-gui.exe
```

Requires a [Rust toolchain](https://rustup.rs) (tested with cargo 1.100). Run: double-click the exe or `.\target\release\notion-gui.exe`.

Prebuilt binaries for Windows, macOS (arm64 + x86_64) and Linux are attached to every run of the **Build** Actions workflow.

Releases happen automatically: when `version` in `notion-gui/Cargo.toml` is newer than the newest `v*` tag, the build for that push on `main` creates the tag and publishes a GitHub Release with all four binaries (a version with a suffix like `0.2.0-rc1` becomes a prerelease). Manual tags (`git tag v0.2.0 && git push origin v0.2.0`) work too.

## Usage

1. Paste a PAT (`ntn_...` or `secret_...`) → **Connect** (verifies the token via `/users/me`).
2. **Load pages** — scans every page visible to the token (paginated, ~3 req/s).
3. Tick pages/subtrees (or **Select all** / **Clear**). The selected count is shown next to the filter.
4. **Destination folder** → **Browse…** (or type a path) → **Export**.
5. Watch progress + log in the bottom panel; the destination always gets a `manifest.json` + `report.md`.

Re-exporting into the same folder is safe — nothing is overwritten unless **Re-export all** is ticked.

## Security

- The token lives **in RAM only**: masked field, never logged, never persisted, never part of error messages.
- A PAT carries your account's full permissions — **revoke it in Notion → Settings → Developer connections when you're done**.

## Development

```powershell
cd notion-gui
cargo test                                  # 21 unit tests (tree, filenames, export worker, API)
$env:NOTION_E2E='1'; cargo test --test e2e -- --nocapture   # live E2E (needs ../notion-token.txt)
cargo clippy --all-targets                  # lint
```

Structure (`src/`, small modules):

| Module | Role |
|---|---|
| `main.rs` | eframe app shell + per-OS CJK font fallback + cancel on window close |
| `ui.rs` | egui panels: token bar, tri-state page tree, export row, channel polling |
| `notion_api.rs` | HTTP client: rate limit, retries, page parsing, missing-block splice |
| `tree.rs` | page tree + tri-state selection + export forest building |
| `export.rs` | export worker: resume, cancel, `.part`+rename writes, manifest/report |
| `fsname.rs` | Windows-style filename sanitize + unique_name |

The old Python pipeline (export + NotebookLM grouping) was fully replaced and removed (2026-12-13); the historical plan lives in `plans/261212-1635-notion-export-gui/`.

## License

Apache License 2.0 — see [LICENSE](LICENSE).
