---
phase: 4
title: "Export worker"
status: todo
priority: P1
effort: "4h"
dependencies: [2, 3]
---

# Phase 4: Export worker

## Overview
Port hàm `export_page` + ghi `manifest.json`/`report.md` từ Python sang Rust, chạy trên thread
nền riêng, báo progress qua channel, có cancel flag và resume. Tách thành trait để test với mock.

## Requirements
- Functional:
  - `trait NotionApi { fn fetch_markdown(&self, page_id) -> Result<String, NotionError>; }` —
    `NotionClient` implement; test dùng mock.
  - Duyệt cây theo thứ tự: trang cha ghi `<Title>.md`, con ghi vào folder `<Title>/` cạnh đó
    (giống layout `export/` hiện tại), các trang cùng cấp chia sẻ tập tên đã dùng.
  - Resume: file tồn tại + size > 0 + không phải force → skip (vẫn ghi vào manifest).
  - Force ("export lại tất cả") → tải ghi đè.
  - Mỗi trang: nếu markdown không bắt đầu bằng `# <title>` thì thêm đề ở đầu file.
  - `unknown_block_ids` đã splice ở tầng API (Phase 2).
  - Progress event qua `mpsc::Sender`: `PageDone{path,words}`, `Skipped{path}`,
    `Failed{title,error}`, `Progress{done,total}`, `Finished{stats}`, `Cancelled`.
  - Cancel: `Arc<AtomicBool>` — check trước mỗi trang, dừng sạch sẽ (không ghi file dở).
  - Ghi `manifest.json` (id, title, path, words, depth) + `report.md` (tổng số, failures) vào
    folder đích khi xong/hủy.
- Non-functional: RAM chỉ giữ 1 trang tại một thời điểm; không giữ list nội dung trang.

## Architecture
`export.rs`: struct `ExportJob { api: Arc<dyn NotionApi>, out: PathBuf, force: bool,
cancel: Arc<AtomicBool>, tx: Sender<Event> }` + `fn run(job)`. Thread spawn ở `main.rs`
(không spawn trong export.rs để test gọi `run` đồng bộ). taken-name sets per directory như
Python (dòng 173-217).

## Related Code Files
- Modify: `notion-gui/src/export.rs`
- Modify: `notion-gui/src/notion_api.rs` (thêm `trait NotionApi`)

## Implementation Steps
1. Định nghĩa `trait NotionApi` + implement cho `NotionClient`.
2. Port `export_page` đệ quy → vòng lặp có stack (tránh tràn stack với cây sâu):
   queue item `(node, dir, taken_files, taken_dirs, depth)`.
3. Resume check trước khi gọi API (quan trọng: skip KHÔNG tốn request).
4. Gather stats + failures → ghi manifest/report (serde_json, `ensure_ascii` = giữ UTF-8).
5. Test với `MockApi` (HashMap id→markdown):
   - 3 trang cha-con-cháu → đúng cây file + folder;
   - chạy lần 2 → toàn bộ Skipped, mock API đếm số call = 0;
   - force → call lại đủ;
   - trang fail (mock trả Err) → vào failures, các trang khác vẫn export;
   - cancel giữa chừng → Finished/Cancelled, không file dở.

## Success Criteria
- [x] Test mock xanh đủ 5 kịch bản trên.
- [x] `cargo test` không call mạng.
- [x] Export 120 trang thật (thủ công, token có sẵn): không treo, progress chạy đúng,
      kết quả khớp word count trong `export/manifest.json`.

## Risk Assessment
Ghi file giữa chừng khi cancel/crash → file dở gây hiểu sai khi resume lần sau
(size > 0 nhưng thiếu nội dung).
Mitigation: ghi vào file tạm `.part` rồi rename — đảm bảo file chính luôn hoàn chỉnh.
Tín hiệu broke: phát hiện file 0-byte hoặc cụt trong test → đã có `.part` thì không xảy ra.