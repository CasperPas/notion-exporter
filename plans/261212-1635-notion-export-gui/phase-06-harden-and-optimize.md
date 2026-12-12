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
Chốt các ràng buộc "nhỏ – nhẹ – nhanh – an toàn" của user: audit token, đo size/RAM, chạy
acceptance end-to-end against `export/` hiện có, cập nhật README.

## Requirements
- Functional:
  - Acceptance E2E: export 5 section gốc (Page ID trong README) ra folder trống → đối chiếu
    `manifest.json` với `export/manifest.json` (tên trang + word count, cho phép lệch do
    unknown-block đã xử lý khác biệt nhỏ — ghi chú nếu lệch).
  - Resume E2E: chạy lần 2 cùng folder → 100% skip, 0 request tải lại.
- Non-functional (đo và ghi số liệu vào report):
  - `cargo build --release` → binary ≤ 15 MB (kiểm tra bằng `Get-Item`).
  - RAM idle sau khi load xong tree ≤ 150 MB (Task Manager / `Get-Process`).
  - Audit: `rg -n "token" notion-gui/src` → không chỗ nào in/ghi token; không `println!` chứa
    biến token; manifest/report không chứa token.
  - `cargo clippy` không lỗi `panic` trong library code; dependency mới = 0 (ngoài danh sách).

## Architecture
Không đổi kiến trúc — phase này là kiểm định + vá. Mọi fix phải kèm test nếu thuộc logic
(fsname/tree/export); fix UI thì manual-test lại checklist Phase 5.

## Related Code Files
- Modify: `notion-gui/src/*` (vá theo phát hiện)
- Modify: `README.md` (thay hướng dẫn chạy Python bằng hướng dẫn dùng app + ghi chú token
  an toàn + hướng dẫn revoke)

## Implementation Steps
1. Chạy E2E acceptance với token thật (token hiện có trong `notion-token.txt` — dùng xong
   nhắc user revoke như README đã ghi).
2. Đo binary size + RAM idle, ghi số liệu.
3. Audit token (grep + đọc kỹ 6 file src).
4. `cargo clippy --all-targets` + sửa warning đáng kể.
5. Cập nhật README: mục "App GUI (Rust)" — cách build/run, flow sử dụng, bảng so với pipeline
   Python cũ; giữ phần giới hạn NotebookLM.
6. Nếu số liệu size/RAM vượt ngưỡng → cắt dependency (ứng viên: bỏ `rfd` dùng text box path,
   bỏ glow→glow vẫn là nhẹ nhất; xem lại feature eframe).

## Success Criteria
- [x] E2E export khớp `export/` (hoặc lệch có ghi chú + lý do).
- [x] Binary ≤ 15 MB, RAM idle ≤ 150 MB — số liệu ghi vào report.md của plan.
- [x] Audit token sạch 100%.
- [x] README cập nhật xong.

## Risk Assessment
Word count lệch giữa Python và Rust do cách đếm (`split()` vs unicode) hoặc unknown-block splice
khác nhau → chuẩn hóa: dùng cùng công thức `text.split_whitespace().count()` như Python
`len(md.split())` gần đúng; nếu lệch >5% ở ≥5 trang thì điều chỉnh cho khớp, không chấp nhận
lệch âm thầm. Tín hiệu broke: đối chiếu manifest có >5 trang lệch >5%.