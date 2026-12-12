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
Port toàn bộ lớp gọi API từ `notion-export.py` sang Rust: rate limiter, retry 429/5xx,
pagination search, fetch markdown, và verify token. Đây là tầng thuần logic, test được không cần GUI.

## Requirements
- Functional:
  - `whoami(token)` → `GET /v1/users/me` để verify token, trả về tên bot/user hoặc `AuthError`.
  - `search_all_pages(token)` → paginate `POST /v1/search` (`page_size=100`, filter object=page)
    thu đủ mọi trang, theo `has_more`/`next_cursor`.
  - `fetch_markdown(token, page_id)` → `GET /v1/pages/{id}/markdown?markdown_version=v2`,
    splice `unknown_block_ids` (fetch từng block, bỏ qua 404).
  - Retry tự động: 429 ngủ theo `Retry-After` + attempt; 5xx ngủ `2*(attempt+1)`; tối đa 5 lần.
  - Rate limiter ~3 req/s (min interval 0.34s) giữa các request.
- Non-functional: KHÔNG log/ghi token ra console hay file; error type rõ ràng (`Auth`, `RateLimit`,
  `Server`, `Network`, `Api{code,message}`) để UI hiển thị.

## Architecture
`notion_api.rs` expose struct `NotionClient { http: reqwest::blocking::Client, token: String }`.
Hàm thuần, nhận `&self`, trả `Result<T, NotionError>`. Rate limiter là field nội bộ
(`last: Instant`) vì client dùng tuần tự trên 1 thread. `NotionError` là enum với `Display`
an toàn (không chứa token).

## Related Code Files
- Modify: `notion-gui/src/notion_api.rs` (thay stub bằng implementation đầy đủ)
- Test: unit test trong cùng file (mock qua trait hoặc hàm inject được)

## Implementation Steps
1. Định nghĩa `NotionError` enum + `Display`/`Error`.
2. `RateLimiter::wait(&mut self)` dùng `Instant`/`thread::sleep`.
3. `api_call(&self, method, path, body) -> Result<serde_json::Value>`: vòng retry, gắn header
   `Authorization: Bearer`, `Notion-Version: 2026-12-01`, `Content-Type`. Parse lỗi Notion
   (`{"object":"error","message":...}`) → map vào `NotionError`.
4. `search_all_pages`: vòng lặp cursor, gom `results`, lọc sau (giữ nguyên để Phase 3 xử lý db-row).
5. `fetch_markdown`: gọi endpoint, cộng dồn `markdown`, duyệt `unknown_block_ids[..100]`.
6. `whoami`: gọi `/users/me`, trả `Result<String, NotionError>` (tên `name` hoặc `bot` workspace).
7. Test: `norm_id` (chuẩn hoá UUID có/không dash); mock server (hoặc `wiremock`-free bằng cách
   tách `api_call` ra sau) để kiểm retry — nếu thiếu infra thì test `norm_id` + `sanitize` trước,
   phần HTTP test thủ công ở Phase 6.

## Success Criteria
- [x] `norm_id("1431d839-b474-4d5c-bdcd-c4f95bafb6c2f") == norm_id("1431d839b4744d5cbdcd4f95bafb6c2f")`.
- [x] Token sai → `whoami` trả `NotionError::Auth`, message không chứa token.
- [x] `search_all_pages` với token thật trả về ≥ số trang trong `export/manifest.json`.
- [x] Không có `println!`/`eprintln!` nào in ra biến token.

## Risk Assessment
`reqwest::blocking` không chạy được trong async context — OK vì ta dùng thread riêng (Phase 4),
không nhét vào eframe update. Nếu `blocking` feature conflict với `rustls-tls` thì kiểm tra
Cargo.lock. tín hiệu broke: build lỗi feature → chuyển sang `reqwest` async + `tokio` current-thread
(đổi trade-off size, phải ghi lại vào plan).