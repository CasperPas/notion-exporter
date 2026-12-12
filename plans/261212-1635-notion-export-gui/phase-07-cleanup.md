---
phase: 7
title: "Dọn dẹp pipeline Python cũ"
status: todo
priority: P2
effort: "30m"
dependencies: [6]
---

# Phase 7: Dọn dẹp pipeline Python cũ

## Overview
Sau khi app Rust đã pass acceptance (Phase 6), xóa toàn bộ pipeline Python cũ khỏi repo —
user đã chốt: **xóa hết, chỉ giữ README**.

## Requirements
- Functional:
  - XÓA: `notion-export.py`, `group-for-notebooklm.py`, `probe-workspace.py`,
    `probe-roots.py`, `notion-token.txt`, `export/` (120 trang), `notebooklm/` (5 file gộp).
  - GIỮ: `README.md`, `plans/`, `notion-gui/`.
  - BEFORE xóa: nhắc user (1 lần, blocking) xác nhận đã sao lưu giá trị token nếu còn cần —
    app yêu cầu nhập token tay; và nhắc revoke PAT cũ trên Notion dashboard (mọi trường hợp,
    vì file token sẽ bị xóa nhưng token vẫn sống đến khi revoke).
- Non-functional: xóa xong repo sạch — `Get-ChildItem` chỉ thấy README, notion-gui/, plans/.

## Architecture
Không ảnh hưởng code app. Thứ tự: Phase 6 pass → hỏi user xác nhận lần cuối → xóa → cập nhật
README (bỏ toàn bộ hướng dẫn chạy Python, thay bằng hướng dẫn dùng app; giữ mục giới hạn
NotebookLM; thêm ghi chú "dữ liệu export cũ đã được xóa ngày <date>, tạo lại bằng app nếu cần").

## Related Code Files
- Delete: `notion-export.py`, `group-for-notebooklm.py`, `probe-workspace.py`,
  `probe-roots.py`, `notion-token.txt`, `export/`, `notebooklm/`
- Modify: `README.md`

## Implementation Steps
1. Kiểm tra Phase 6 success criteria đều xong (đặc biệt E2E đã chạy với token thật).
2. Nhắc user: sao lưu token (nếu cần) + revoke PAT cũ. Chờ xác nhận.
3. `Remove-Item` các file/folder liệt kê ở trên (xóa có kiểm soát từng path, không dùng wildcard
   phủ rộng).
4. Viết lại README theo phương án ở Architecture.
5. Chạy lại `notion-gui` 1 lần cuối để chắc app không phụ thuộc file cũ (app không đọc
   `notion-token.txt` — đã audit ở Phase 6).

## Success Criteria
- [x] Repo chỉ còn: `README.md`, `notion-gui/`, `plans/`.
- [x] README không còn hướng dẫn Python; hướng dẫn app chạy được theo từng bước.
- [x] App vẫn export bình thường sau khi xóa (chạy thử 1 trang nhỏ).

## Risk Assessment
Xóa mất dữ liệu mà user chưa upload NotebookLM xong → đã có bước xác nhận blocking ở step 2.
Tín hiệu broke: user trả lời chưa sao lưu → dừng, không xóa, báo lại.