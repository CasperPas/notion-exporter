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
Tạo crate `notion-gui/` với dependency đã chốt và skeleton module rỗng để các phase sau fill vào.

## Requirements
- Functional: `cargo run` mở được cửa sổ egui trống; `cargo test` chạy được (0 test).
- Non-functional: dependency tối đa đúng danh sách đóng băng; release profile tối ưu size sẵn.

## Architecture
Crate độc lập trong `notion-gui/`, không phụ thuộc code Python. Workspace = thư mục repo hiện tại
(đặt crate ngang cấp với các script Python).

## Related Code Files
- Create: `notion-gui/Cargo.toml`
- Create: `notion-gui/src/main.rs` (App rỗng, window 900x640)
- Create: `notion-gui/src/{notion_api,tree,fsname,export,ui}.rs` (stub rỗng)

## Implementation Steps
1. `cargo init notion-gui` (hoặc tạo tay `Cargo.toml`).
2. Khai báo dependency đúng version đã chốt:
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
3. `main.rs`: struct `NotionExportApp` implement `eframe::App`, `ui.rs::show()` render placeholder.
4. Chạy `cargo run` xác nhận cửa sổ mở; `cargo build --release` xác nhận build sạch.

## Success Criteria
- [x] `cargo run` mở cửa sổ egui không lỗi.
- [x] `cargo build --release` thành công, không warning blocking.
- [x] Cargo.lock chỉ chứa dependency trong danh sách (+ transitive bắt buộc).

## Risk Assessment
egui 0.38 có thể đổi API so với document cũ → nếu `default-features` gây thiếu font thì bật
`default_fonts` (đã thêm sẵn). Rủi ro thấp.