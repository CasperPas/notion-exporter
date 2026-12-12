---
phase: 5
title: "GUI egui"
status: in-progress
priority: P1
effort: "5h"
dependencies: [3, 4]
---

# Phase 5: GUI egui

## Overview
Ghép API client + tree + export worker thành app hoàn chỉnh: màn hình nhập token, cây checkbox,
chọn folder đích, chọn định dạng, progress + cancel. Toàn bộ network chạy thread nền.

## Requirements
- Functional (flow đúng thứ tự user yêu cầu):
  1. **Token panel:** `egui` Password edit (masked) + nút "Kết nối" → `whoami` → hiện
     "✓ Đã kết nối: <tên>" hoặc lỗi đỏ. Token trim whitespace, không lưu.
  2. **Load:** nút "Tải danh sách trang" → thread nền chạy `search_all_pages` → build tree →
     hiện cây. Hiện số trang tìm được + số db-row bị bỏ qua (non-goal).
  3. **Tree panel:** mỗi node: checkbox tri-state + tên + `(số trang con)` + nút expand/collapse
     (▸/▾, indent theo depth). Ô filter text: gõ để lọc node theo title (giữ node cha của
     kết quả match). Nút "Chọn tất cả" / "Bỏ chọn".
  4. **Export bar:** đường dẫn folder đích (text readonly + nút "Chọn…" mở `rfd::FileDialog`),
     combobox định dạng (chỉ "Markdown (mặc định)" — disable selection khác),
     checkbox "Export lại tất cả (bỏ resume)", nút "Export" + "Hủy".
  5. **Progress:** progress bar (done/total), dòng log gần nhất (2-3 dòng), khi xong hiện
     summary (số file ghi/skip/fail, tổng từ) + đường dẫn folder.
- Non-functional: UI không block khi load/export (thread + `mpsc::Receiver` poll bằng
  `try_recv` mỗi frame); cửa sổ resize được, min size 700x500; chữ CJK hiển thị đúng
  (eframe `default_fonts` chỉ có La-tinh → nhúng font CJK nếu thiếu glyph, xem risk).

## Architecture
`main.rs`: struct state `App { phase: Phase enum, token: String, connected: Option<String>,
tree: TreeModel, export_tx/rx, cancel: Arc<AtomicBool>, ... }` implement `eframe::App`.
`ui.rs`: hàm `show(&mut self, ui)` chia 3 vùng `TopBottom` (token+load) / `Central` (tree,
`egui::ScrollArea::vertical`) / `Bottom` (export bar + progress). Logic nặng nằm hết ở
Phase 2-4; `ui.rs` chỉ điều phối.

## Related Code Files
- Modify: `notion-gui/src/main.rs`
- Modify: `notion-gui/src/ui.rs`
- Possible: `notion-gui/src/fonts/` (font CJK nếu cần)

## Implementation Steps
1. State machine: `Idle → Connecting → Ready(loading tree) → Browsing → Exporting → Done/Error`.
2. Token panel + connect (gọi `whoami` qua thread ngắn, nhận về qua channel).
3. Load tree qua thread nền; nhận `Vec<PageNode>` → `TreeModel::from_nodes`.
4. Tree render đệ quy trong ScrollArea: checkbox + label + expand state `Vec<bool>`;
   filter bằng `tree.retain_matching` view-only (không đổi selection).
5. Export bar + spawn worker `export::run` khi bấm Export (clone `Arc<dyn NotionApi>`).
6. Poll `try_recv` mỗi frame → cập nhật progress bar + log; `Finished` → về Browsing + summary.
7. Manual test checklist: token sai; workspace 120 trang; tick subtree; filter; cancel giữa
   export; đổi folder đích; chạy lại (resume).

## Success Criteria
- [x] Flow end-to-end với token thật: kết nối → load → chọn → export → thấy summary.
- [x] Không freeze UI ở mọi bước (thử với export 120 trang).
- [x] Tên trang CJK (生成AI Web, その他) hiển thị đúng trong tree.
- [x] Token không hiện rõ (masked), không xuất hiện trong log/summary.

## Risk Assessment
`egui` default font (Ubuntu-Latin) không có glyph CJK/kanji → ô vuông. Mitigation: detect
`ui.fonts(|f| f.has_glyphs(...))` hoặc đơn giản nhúng font Noto Sans JP/VN subset vào
`FontDefinitions` (thêm ~2-4 MB vào binary — cân nhắc với ràng buộc "file nhỏ"; nếu vượt ngân
 sách thì dùng font hệ thống Windows Yu Gothic qua `egui::FontData::from_static` load lúc chạy,
 không nhúng vào binary — ưu tiên phương án này). Tín hiệu broke: test CJK ra ô vuông.