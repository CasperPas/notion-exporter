# Notion Export GUI

App Rust nhỏ thay thế pipeline Python cũ: dán **Notion PAT** → duyệt cây trang → tick chọn trang/subtree → chọn folder → **Export Markdown**. Binary ~5.9 MB · RAM idle ~137 MB · không cần cài gì thêm (chỉ cần Windows + font hệ thống cho CJK).

## Tính năng

- **Chọn tri-state**: tick cha = chọn cả subtree; hiện `◐` khi chọn một phần; lọc theo tên (tự mở rộng node cha của kết quả khớp).
- **Export Markdown** qua API chính thức (`GET /pages/{id}/markdown?markdown_version=v2`), cây thư mục lồng theo cấp trang con, tên file an toàn Windows (reserved names, ký tự cấm, ≤120 ký tự, trùng tên → `Tên 2`).
- **Resume**: chạy lại vào cùng folder sẽ bỏ qua file đã có (>0 byte) mà không gọi API; tick "Export lại tất cả" để tải lại hết.
- **Chạy nền, không treo UI**: tải danh sách + export chạy thread riêng, có progress bar và nút **Hủy** (hủy ngay cả khi đang chờ retry; đóng cửa sổ = tự hủy).
- **Bền với rate limit**: throttle ~3 request/giây, tự retry 429 (theo `Retry-After`) và 5xx, tối đa 5 lần.
- Trang quá dài bị cắt (>20.000 block) tự fetch bù qua `unknown_block_ids`; thiếu tiêu đề thì thêm `# <tên trang>`; database rows mặc định bỏ qua (có hiện số đã bỏ qua).
- Font Nhật/Trung/Hàn fallback từ font hệ thống Windows (Meiryo/Malgun/...), không nhúng vào binary.

## Build & chạy

```powershell
cd notion-gui
cargo build --release
# → notion-gui\target\release\notion-gui.exe
```

Cần [Rust toolchain](https://rustup.rs) (đã test với cargo 1.100). Chạy: double-click exe hoặc `.\target\release\notion-gui.exe`.

## Cách dùng

1. Dán PAT (`ntn_...` hoặc `secret_...`) → **Kết nối** (kiểm tra token qua `/users/me`).
2. **Tải danh sách trang** — quét toàn bộ trang token thấy được (phân trang, ~3 req/s).
3. Tick chọn trang/subtree (hoặc **Chọn tất cả** / **Bỏ chọn**). Số trang đã chọn hiện bên cạnh.
4. **Folder đích** → **Chọn…** (hoặc gõ đường dẫn) → **Export**.
5. Xem progress + log ở panel dưới; folder đích luôn có `manifest.json` + `report.md`.

Export lại nhiều lần vào cùng folder là an toàn — file cũ không mất (không ghi đè trừ khi tick "Export lại tất cả").

## Bảo mật

- Token chỉ nằm **trong RAM**, ô nhập dạng password, không ghi file/log, không xuất hiện trong error message.
- PAT có toàn bộ quyền của tài khoản — **revoke token trong Notion → Settings → Developer connections sau khi dùng xong**.

## Phát triển

```powershell
cd notion-gui
cargo test                                  # 21 unit test (tree, filename, export worker, API)
$env:NOTION_E2E='1'; cargo test --test e2e -- --nocapture   # E2E thật (cần notion-token.txt ở thư mục cha)
cargo clippy --all-targets                  # lint
```

Cấu trúc (`src/`, mỗi module <200 dòng):

| Module | Nhiệm vụ |
|---|---|
| `main.rs` | eframe app shell + font CJK fallback + hủy khi đóng cửa sổ |
| `ui.rs` | panel egui: token, cây trang tri-state, hàng export, poll channel |
| `notion_api.rs` | HTTP client: rate limit, retry, parse trang, splice block thiếu |
| `tree.rs` | cây trang + chọn tri-state + dựng rừng export |
| `export.rs` | worker export: resume, cancel, ghi `.part`+rename, manifest/report |
| `fsname.rs` | sanitize + unique_name kiểu Windows |

Lịch sử pipeline Python cũ (export/NotebookLM grouping) đã được thay thế hoàn toàn và xóa theo chốt ngày 13/12/2026; quy trình cũ tham khảo thêm trong `plans/261212-1635-notion-export-gui/`.
