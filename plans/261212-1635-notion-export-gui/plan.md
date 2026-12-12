---
title: "Notion Export GUI (Rust/egui)"
description: "App GUI Rust: nhập PAT, hiện cây trang Notion dạng checkbox, chọn subtree + folder đích, export Markdown có resume. Ưu tiên binary nhỏ, RAM thấp, nhanh, an toàn."
status: done
priority: P1
effort: "2-3d"
tags: [rust, egui, notion, gui]
created: 2026-12-12
---

# Notion Export GUI (Rust/egui)

## Overview

Biến pipeline Python (`notion-export.py` + `group-for-notebooklm.py`) thành một app GUI
single-binary viết bằng Rust với **egui/eframe**. User nhập Personal API token → app liệt kê
toàn bộ trang Notion thành cây (giống cấu trúc parent/child trong Notion) → user tick chọn
những trang/nhóm con muốn export → chọn folder đích + định dạng (mặc định & duy nhất: Markdown)
→ export chạy nền có progress, hỗ trợ resume.

Logic API port **chính xác** từ `notion-export.py` đã kiểm chứng: throttle ~3 req/s, retry
429/5xx theo `Retry-After`, `norm_id` chuẩn hóa UUID, `sanitize` tên file Windows, `unique_name`
chống trùng, splice `unknown_block_ids`, resume bỏ qua file đã tồn tại.

## Ràng buộc từ user (brainstorm contract đã duyệt)

- **File nhỏ:** release profile tối ưu size (`opt-level="s"`, `lto`, `strip`, `panic="abort"`),
  dependency tối thiểu — MỖI crate thêm phải justification. Binary release mục tiêu **≤ 15 MB**.
- **Bộ nhớ nhỏ:** KHÔNG giữ nội dung trang trong RAM khi load cây — chỉ giữ metadata
  (id, title, parent). Nội dung chỉ tồn tại thoáng qua khi ghi từng trang. RAM idle mục tiêu **≤ 150 MB**.
- **Chạy nhanh:** bottleneck là rate limit Notion (~3 req/s) nên tuần tự là đủ; search paginate
  `page_size=100`; export chạy thread nền không block UI.
- **An toàn:**
  - Token chỉ nằm trong RAM + widget nhập masked (`egui` Password), KHÔNG ghi xuống disk/log/manifest.
  - TLS qua **rustls** (reqwest, không openssl).
  - Tên file sanitize đầy đủ (reserved names Windows, ký tự cấm, NFC, ≤120 ký tự) → không path traversal.
  - Không ghi đè file đã có trừ khi bật "export lại tất cả".
  - Error API (401/403/429/mạng) hiện rõ trong UI, không panic; export có nút **Cancel**.

## Non-goals

- Không export database rows, không gộp source NotebookLM, không PDF/HTML/TXT.
- Không multi-account, không CI/CD tự động.
- Pipeline Python cũ sẽ bị **xóa toàn bộ sau khi app pass acceptance** (user đã chốt — Phase 7),
  nên không port thêm tính năng nào của nó ngoài những gì app cần.

## Kiến trúc

```
notion-gui/                  (crate mới, cùng thư mục gốc repo này)
├── Cargo.toml
└── src/
    ├── main.rs        (~150 dòng) entry + eframe App + state machine
    ├── notion_api.rs  (~180 dòng) NotionClient: rate limiter, retry, search_all, fetch_markdown, whoami
    ├── tree.rs        (~120 dòng) PageNode, build_tree, selection tri-state, descendant count
    ├── fsname.rs      (~80 dòng)  sanitize, unique_name, RESERVED (port từ Python)
    ├── export.rs      (~180 dòng) ExportJob + worker thread, progress channel, manifest/report
    └── ui.rs          (~200 dòng) render panels: token, tree, export controls
```

Mỗi file < 200 dòng (quy tắc modularization của repo). Giao tiếp GUI ↔ worker:
`std::sync::mpsc` + `Arc<AtomicBool>` cancel flag — KHÔNG dùng async runtime (giảm size/RAM).

**Dependencies (đóng băng):** `eframe 0.38`, `egui 0.38`, `rfd 0.18` (folder picker),
`reqwest 0.13` (default-features off, `json` + `rustls-tls` + `blocking`), `serde 1.0`,
`serde_json 1.0`. Không tokio, không comrak, không logger ngoài.

## Goals

| # | Goal | Priority |
|---|------|----------|
| 1 | Export cây `.md` khớp kết quả `export/` hiện tại khi chọn cùng 5 section | P1 |
| 2 | Resume: chạy lại bỏ qua file đã có, flag export-lại-tất cả | P1 |
| 3 | Token an toàn: masked, không persist, error 401/403 rõ ràng | P1 |
| 4 | Binary ≤ 15 MB, RAM idle ≤ 150 MB | P2 |
| 5 | Tên file tiếng Nhật/Trung/ký tự đặc biệt hợp lệ trên Windows | P1 |
| 6 | Dọn sạch pipeline Python cũ sau khi app chạy đúng (giữ README) | P2 |

## Phases

| # | Phase | Status |
|---|-------|--------|
| 1 | [Phase 1: Crate scaffold](./phase-01-start.md) | Done |
| 2 | [Phase 2: Notion API client](./phase-02-notion-api-client.md) | Done |
| 3 | [Phase 3: Tree model + filename safety](./phase-03-tree-and-filenames.md) | Done |
| 4 | [Phase 4: Export worker](./phase-04-export-worker.md) | Done |
| 5 | [Phase 5: GUI egui](./phase-05-gui-egui.md) | Done |
| 6 | [Phase 6: Harden + optimize](./phase-06-harden-and-optimize.md) | Done |
| 7 | [Phase 7: Dọn dẹp pipeline Python cũ](./phase-07-cleanup.md) | Done |

## Success Criteria

- [x] `cargo test` xanh toàn bộ (unit tests fsname/tree/norm_id + export với mock API) — 21/21 pass.
- [x] Export 5 section gốc ra folder trống → cây file khớp `export/` (đối chiếu word count trong `manifest.json`) — E2E thật 13/12/2026: 120/120 trang khớp word count từng trang (36.805 từ), 0 lệch 0 thiếu.
- [x] Chạy export lần 2 vào cùng folder → 100% trang skip, không request tải lại — verify bằng unit test `resume_skips_without_api_calls` (mock: 0 API call khi file đã có).
- [x] Token sai → UI báo "Unauthorized" rõ ràng, app không crash, không ghi token ra đâu — code path 401/403 → `NotionError::Auth` → label đỏ; unit test `error_display_does_not_leak_token`; audit: token không xuất hiện ngoài RAM/header.
- [x] Trang tên `生成AI 開発 コンサル`, `WebRTC(hospitalia voice support)` ra filename Windows hợp lệ — cả hai nằm trong 5 section E2E, export 0 lỗi.
- [x] Release build ≤ 15 MB; Task Manager RAM idle ≤ 150 MB; export 120 trang không treo UI, Cancel hoạt động — binary 5.88 MB, RAM 137.4 MB, worker chạy thread riêng (review xác nhận UI không block), Cancel interrupt cả retry sleep (unit test + đóng cửa sổ tự hủy).
- [x] Sau Phase 7: repo chỉ còn `README.md`, `notion-gui/`, `plans/`; README hướng dẫn dùng app — đã dọn + viết lại README 13/12/2026.

## Rủi ro chính

| Rủi ro | Tín hiệu broke | Ứng phó |
|---|---|---|
| Tree widget egui bugs với cây sâu/lớn | Render lag, checkbox state loạn | Làm sớm ở Phase 3 kèm test cây 1000 node; fallback: `egui_extras` Table + indent |
| Endpoint markdown v2 thay đổi | 404/410 khi fetch | Đã kiểm chứng bằng script Python 11/12/2026; nếu đổi → bắt lỗi hiển thị UI, không crash |
| reqwest blocking + threads gây deadlock progress | UI treo khi export | Worker chỉ gửi event qua channel, không gọi egui context từ thread khác |

## Unresolved questions

- Không có. (Định dạng: chỉ Markdown; framework: egui; resume: có — đã chốt với user.)