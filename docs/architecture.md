# Kapybara Git · Kiến trúc (Rust)

Bản 2.x viết bằng Rust, chia ba crate theo lớp. Mỗi lớp chỉ phụ thuộc lớp bên dưới; giao diện không chạy Git, phần Git không biết gì về terminal.

```
crates/
  kapygit-core/     nghiệp vụ: Git, cấu hình, journal, worker, i18n — không vẽ, không đọc phím
  kapygit-tui/      terminal: đọc phím/chuột, vẽ, các màn hình và dialog — không chạy tiến trình
  kapygit/          file chạy: tham số, khởi động, nối core với tui, chế độ test driver
i18n/en.json        catalog tiếng Anh dùng chung (khóa là câu tiếng Việt)
schema/             JSON Schema của cấu hình
docs/               tài liệu, ảnh chụp, kế hoạch chuyển đổi
test/               bộ E2E điều khiển TUI qua giao thức JSON frame (dùng cho cả bản TS và Rust)
```

## kapygit-core

| Module | Trách nhiệm |
| --- | --- |
| `git::runner` | Chạy `git` không qua shell, tắt prompt/editor, giới hạn thời gian và output, đếm lệnh |
| `git::paths` | Thư mục gốc repo, so sánh đường dẫn (tên 8.3, symlink, dấu phân cách, hoa/thường) |
| `git::status` | Trạng thái working tree, branch, remote, operation đang chạy; nhánh bảo vệ; kiểm tra cây sạch |
| `git::sync` | Fetch mọi remote, fast-forward, import nhánh remote — một giao dịch `update-ref` |
| `git::merge` | Lập kế hoạch merge, kiểm tra lại SHA, thực thi, quay về nhánh cũ, abort |
| `git::connection` | Kiểm tra remote bằng `ls-remote` |
| `config` | Cấu hình: kiểu dữ liệu, kiểm tra hợp lệ, lưu nguyên khối và gộp thay đổi của phiên khác |
| `journal` | Log JSONL xoay vòng, che thông tin nhạy cảm |
| `jobs` | Worker pool: xếp hàng theo repo / thư mục Git chung, ưu tiên, gộp lần đọc trùng, epoch thay đổi |
| `i18n` | Ngôn ngữ hiển thị, `t!()` |
| `time` | Thời gian RFC 3339 không cần thư viện ngoài |

Mọi lỗi dùng `core::Error`: `Git` (lệnh thất bại, kèm output), `Refused` (một lớp bảo vệ từ chối, thông điệp đã dịch), `Io`.

## Quy tắc bảo trì

1. **Ranh giới lớp.** `kapygit-tui` không gọi `std::process`; mọi thao tác Git đi qua `core::jobs`. Màn hình nhận dữ liệu đã đọc và trả về hành động.
2. **Bảo vệ trước khi ghi.** Mọi thao tác ghi có preview, xác nhận, và kiểm tra lại trạng thái ngay trước khi thực hiện. Không reset, rebase hay push cưỡng bức; `main`/`master` chỉ xem/pull.
3. **Chuỗi hiển thị.** Viết câu tiếng Việt trong `t!()` và thêm bản dịch vào `i18n/en.json`; test của core báo câu thiếu và placeholder lệch.
4. **Test.** Logic thuần có unit test cạnh code (`#[cfg(test)]`); thao tác Git có test tích hợp với repo tạm và bare remote; giao diện được kiểm bằng bộ E2E trong `test/`.
5. **Định dạng.** `cargo fmt` (cấu hình `rustfmt.toml`), `cargo clippy --all-targets` không cảnh báo.
