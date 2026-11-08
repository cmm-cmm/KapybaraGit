# Kapybara Git · Kiến trúc (Rust)

Bản 2.x viết bằng Rust, chia ba crate theo lớp. Mỗi lớp chỉ phụ thuộc lớp bên dưới; giao diện không chạy Git, phần Git không biết gì về terminal.

```
crates/
  kapygit-core/     nghiệp vụ: Git, cấu hình, journal, worker, i18n, bảng action. Không vẽ, không đọc phím
    src/git/        runner, paths, status, fingerprint, sync, merge, connection, custom
    src/jobs/       worker pool và các job (status, clean, check, fetch, sync, prepare, merge, abort)
    tests/          test tích hợp Git với repo tạm và bare remote
  kapygit-tui/      terminal: đọc phím/chuột, vẽ, các màn hình và dialog. Không chạy tiến trình
    src/render/     screen (màu, độ rộng, panel, viewport), terminal (chỉ gửi phần đổi)
    src/views/      common (khung trang, dòng danh sách), dialog, logs, …
    tests/golden/   kết quả mẫu do bản TypeScript ghi ra
  kapygit/          file chạy: tham số, khởi động, nối core với tui, chế độ test driver; `agent.rs`: `kapygit ai` (JSON) và `kapygit mcp` (máy chủ MCP)
i18n/en.json        catalog tiếng Anh (khóa là câu tiếng Việt)
schema/             JSON Schema của cấu hình
docs/               hướng dẫn, kiến trúc, kế hoạch chuyển đổi, ảnh chụp (screenshots/)
```
## kapygit-core

| Module | Trách nhiệm |
| --- | --- |
| `git::runner` | Chạy `git` không qua shell, tắt prompt/editor, giới hạn thời gian và output, đếm lệnh |
| `git::paths` | Thư mục gốc repo, so sánh đường dẫn (tên 8.3, symlink, dấu phân cách, hoa/thường) |
| `git::status` | Trạng thái working tree, branch, remote, operation đang chạy; nhánh bảo vệ; kiểm tra cây sạch. `status()` luôn đọc đầy đủ (dùng cho thao tác ghi); `status_for_display()` cho làm mới định kỳ |
| `git::fingerprint` | Chữ ký `stat` của thư mục Git (ref, cấu hình) để làm mới định kỳ bỏ qua `for-each-ref`/`git remote`/`rev-parse` khi không có gì đổi |
| `git::sync` | Fetch mọi remote, fast-forward, import nhánh remote — một giao dịch `update-ref` |
| `git::merge` | Lập kế hoạch merge, kiểm tra lại SHA, thực thi, quay về nhánh cũ, abort |
| `git::connection` | Kiểm tra remote bằng `ls-remote` |
| `config` | Cấu hình: kiểu dữ liệu, kiểm tra hợp lệ, lưu nguyên khối và gộp thay đổi của phiên khác |
| `journal` | Log JSONL xoay vòng, che thông tin nhạy cảm |
| `jobs` | Worker pool: xếp hàng theo repo / thư mục Git chung, ưu tiên, gộp lần đọc trùng, epoch thay đổi |
| `i18n` | Ngôn ngữ hiển thị, `t!()` |
| `time` | Thời gian RFC 3339 không cần thư viện ngoài |

## kapygit-tui

| Module | Trách nhiệm |
| --- | --- |
| `render::screen` | Màu ANSI, độ rộng hiển thị (ký tự rộng, dấu kết hợp), cắt dòng giữ SGR, panel, `ListViewport` |
| `render::terminal` | `TerminalFrame`: chỉ gửi dòng đổi, vá từng ô khi ngắn hơn và an toàn |
| `input` | Giải mã byte bàn phím/chuột (CSI, SS3, SGR mouse, Esc có thời gian chờ) thành phím |
| `mouse` | Vùng click/cuộn; mỗi vùng mang một `Hit` (dữ liệu) để ứng dụng thực hiện |
| `views::common` | Header, tab, footer, dòng repo/branch, overview |
| `views::dialog` | Dialog nhập liệu, xác nhận, menu, thông báo; giữ chuột khi đang mở |
| `views::logs` | Trang Logs: bộ lọc, LIVE/tạm dừng, bảng log |

Mọi lỗi dùng `core::Error`: `Git` (lệnh thất bại, kèm output), `Refused` (một lớp bảo vệ từ chối, thông điệp đã dịch), `Io`.

## Quy tắc bảo trì

1. **Ranh giới lớp.** `kapygit-tui` không gọi `std::process`; mọi thao tác Git đi qua `core::jobs`. Màn hình nhận dữ liệu đã đọc và trả về hành động.
2. **Bảo vệ trước khi ghi.** Mọi thao tác ghi có preview, xác nhận, và kiểm tra lại trạng thái ngay trước khi thực hiện. Không reset, rebase hay push cưỡng bức; `main`/`master` chỉ xem/pull.
3. **Chuỗi hiển thị.** Viết câu tiếng Việt trong `t!()` và thêm bản dịch vào `i18n/en.json`; test của core báo câu thiếu và placeholder lệch.
4. **Test.** Logic thuần có unit test cạnh code (`#[cfg(test)]`); thao tác Git có test tích hợp với repo tạm và bare remote; giao diện được so từng ký tự với dữ liệu golden do bản TypeScript ([cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript), `scripts/rust-oracle/`) ghi ra, và bằng bộ E2E `test/tui.test.ts` của repo đó chạy với binary Rust.
5. **Định dạng.** `cargo fmt` (cấu hình `rustfmt.toml`), `cargo clippy --all-targets` không cảnh báo.
