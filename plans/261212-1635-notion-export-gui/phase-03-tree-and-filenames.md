---
phase: 3
title: "Tree model + filename safety"
status: todo
priority: P1
effort: "3h"
dependencies: [2]
---

# Phase 3: Tree model + filename safety

## Overview
Xây cây trang từ list phẳng của API (port `build_tree`), quản lý selection tri-state cho UI,
và port `sanitize`/`unique_name` để tên file an toàn trên Windows. Là nền cho GUI Phase 5.

## Requirements
- Functional:
  - `PageNode { id, title, parent_id, children: Vec<usize>, depth }` — chỉ metadata, KHÔNG content.
  - `build_tree(pages) -> (roots, nodes)`: trang có `parent.page_id` nằm trong tập → con;
    còn lại (parent ngoài tập / database / workspace) → root. Sắp xếp con theo title.
  - Selection tri-state per node: `Selected | Partial | Unselected`. Tick cha → chọn cả subtree;
    con đổi → cha recompute Partial. `selected_ids()` trả danh sách trang cần export.
  - `descendant_count(node)` hiện số trang con cạnh mỗi node (để user thấy quy mô trước khi tick).
  - `sanitize(name, fallback)`: NFC, bỏ `[<>:"/\|?*\x00-\x1f]`, gộp whitespace, trim `.`/space,
    reserved Windows (CON/PRN/AUX/NUL/COM1-9/LPT1-9) thêm `_`, giới hạn 120 ký tự, rỗng → fallback.
  - `unique_name(base, taken) -> String`: thêm ` 2`, ` 3`… đến khi trùng không (so lowercase),
    cập nhật `taken`.
- Non-functional: tree phải xử lý được ≥ 1000 node mượt (probe toàn workspace có thể lớn).

## Architecture
`tree.rs` giữ `Vec<PageNode>` phẳng + map id→index; selection là `Vec<NodeState]` song song.
Không cấp phát theo số trang con khi chỉ cần count (đếm đệ quy có memo hoặc precompute).
`fsname.rs` tách riêng vì dùng cả bởi export worker (Phase 4).

## Related Code Files
- Modify: `notion-gui/src/tree.rs`
- Modify: `notion-gui/src/fsname.rs`
- Test: unit test trong cả hai file

## Implementation Steps
1. `fsname.rs`: port `RESERVED`, `sanitize`, `unique_name` từ Python (dòng 40-42, 116-125, 163-170).
2. `tree.rs`: struct `PageNode`, `build_tree` port từ Python `build_tree` (dòng 148-160) + chuẩn hoá
   id bằng `norm_id` khi map parent.
3. Selection: enum `NodeState`, hàm `set_subtree(node, selected)`, `recompute_ancestors`,
   `selected_ids`. Lưu `parent_index` để đi lên.
4. `descendant_count` precompute 1 lần sau build (duyệt theo thứ tự con trước cha).
5. Test `sanitize`: `{"con","prn","a:b","a/b","  ","x".repeat(200),"生成AI 開発 コンサル",
   "WebRTC(hospitalia voice support)"}` → kết quả mong đợi.
6. Test `unique_name`: 2 trang cùng title → `Foo`, `Foo 2`; taken shared giữa file & folder.
7. Test `build_tree` + selection với fixture 5 trang có cha/con/cháu: tick cha → selected_ids
   đủ 5; bỏ 1 lá → cha thành Partial.

## Success Criteria
- [x] Test `sanitize`/`unique_name`/`build_tree`/selection xanh.
- [x] Tree 1000 node build + recompute selection < 50ms (benchmark nhanh trong test).
- [x] Không giữ nội dung trang trong `PageNode` (chỉ id/title/parent).

## Risk Assessment
egui tree render + indent là phần dễ bugs nhất (đã nêu ở plan). Phase này chỉ làm DATA model,
UI render ở Phase 5 — tách rời để test logic không cần GUI. Nếu selection recompute đệ quy chậm
với cây rất sâu → chuyển sang iterative stack. tín hiệu broke: test 1000 node > 200ms → tối ưu memo.