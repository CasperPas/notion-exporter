---
phase: 2
title: "Notion API client"
status: todo
priority: P1
effort: "3h"
dependencies: [1]
---

# Phase 2: Notion API client

## Overview
Port the entire API-calling layer from `notion-export.py` to Rust: rate limiter, 429/5xx retry,
search pagination, markdown fetch, and token verify. Pure logic layer, testable without a GUI.

## Requirements
- Functional:
  - `whoami(token)` → `GET /v1/users/me` to verify the token, returns the bot/user name or `AuthError`.
  - `search_all_pages(token)` → paginate `POST /v1/search` (`page_size=100`, filter object=page),
    collecting every page via `has_more`/`next_cursor`.
  - `fetch_markdown(token, page_id)` → `GET /v1/pages/{id}/markdown?markdown_version=v2`,
    splice `unknown_block_ids` (fetch each block, skip 404s).
  - Automatic retry: 429 sleeps per `Retry-After` + attempt; 5xx sleeps `2*(attempt+1)`; max 5 tries.
  - Rate limiter ~3 req/s (min interval 0.34s) between requests.
- Non-functional: NEVER log/write the token to console or files; clear error types (`Auth`, `RateLimit`,
  `Server`, `Network`, `Api{code,message}`) for the UI to display.

## Architecture
`notion_api.rs` exposes struct `NotionClient { http: reqwest::blocking::Client, token: String }`.
Pure functions, take `&self`, return `Result<T, NotionError>`. The rate limiter is an internal field
(`last: Instant`) since the client is used sequentially on one thread. `NotionError` is an enum with a safe
`Display` (never contains the token).

## Related Code Files
- Modify: `notion-gui/src/notion_api.rs` (replace stub with full implementation)
- Test: unit tests in the same file (mock via trait or injectable functions)

## Implementation Steps
1. Define the `NotionError` enum + `Display`/`Error`.
2. `RateLimiter::wait(&mut self)` using `Instant`/`thread::sleep`.
3. `api_call(&self, method, path, body) -> Result<serde_json::Value>`: retry loop, attach headers
   `Authorization: Bearer`, `Notion-Version: 2026-12-01`, `Content-Type`. Parse Notion errors
   (`{"object":"error","message":...}`) → map to `NotionError`.
4. `search_all_pages`: cursor loop, collect `results`, no post-filtering (leave as-is for Phase 3 to handle db-rows).
5. `fetch_markdown`: call the endpoint, accumulate `markdown`, walk `unknown_block_ids[..100]`.
6. `whoami`: call `/users/me`, return `Result<String, NotionError>` (the `name` or workspace `bot`).
7. Tests: `norm_id` (normalize UUIDs with/without dashes); mock server (or `wiremock`-free by
   extracting `api_call` behind a seam later) to test retry — if infra is missing, test `norm_id` + `sanitize` first,
   HTTP tested manually in Phase 6.

## Success Criteria
- [x] `norm_id("1431d839-b474-4d5c-bdcd-c4f95bafb6c2f") == norm_id("1431d839b4744d5cbdcd4f95bafb6c2f")`.
- [x] Wrong token → `whoami` returns `NotionError::Auth`, message contains no token.
- [x] `search_all_pages` with a real token returns ≥ the page count in `export/manifest.json`.
- [x] No `println!`/`eprintln!` prints the token variable.

## Risk Assessment
`reqwest::blocking` cannot run inside an async context — OK because we use a separate thread (Phase 4),
not embedded in eframe update. If the `blocking` feature conflicts with `rustls-tls`, check
Cargo.lock. Broke signal: feature build error → switch to `reqwest` async + `tokio` current-thread
(changes the size trade-off, must be recorded in the plan).
