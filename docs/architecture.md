# Kapybara Git · Kiến trúc (Rust)

Bản 2.x viết bằng Rust, chia ba crate theo lớp. Mỗi lớp chỉ phụ thuộc lớp bên dưới; giao diện không chạy Git, phần Git không biết gì về terminal.

```
crates/
  kapygit-core/     nghiệp vụ: Git, cấu hình, journal, worker, i18n, bảng action. Không vẽ, không đọc phím
    src/git/        runner, runtime, paths, status, fingerprint, sync, merge, connection, refs, transfer,
                    graph, inspect, operations, commit_push, commit_context, identity, custom
    src/jobs/       worker pool và các job (status, clean, check, fetch, sync, prepare, merge, abort)
    tests/          test tích hợp Git với repo tạm và bare remote
  kapygit-tui/      terminal: đọc phím/chuột, vẽ, các màn hình và dialog. Không chạy tiến trình
    src/render/     screen (màu, độ rộng, panel, viewport), terminal (chỉ gửi phần đổi)
    src/views/      common (khung trang, dòng danh sách), dialog, logs, …
    tests/golden/   kết quả mẫu của bố cục 1.x (ghi từ bản TypeScript khi chuyển sang Rust)
  kapygit/          file chạy: tham số, khởi động, nối core với tui, chế độ test driver
    src/app/        trạng thái, luồng thao tác (flows), phím (keys), dựng khung hình (frame)
    src/agent/      `kapygit ai` (JSON) và `kapygit mcp` (máy chủ MCP): bảng lệnh, cài cho client, hướng dẫn
i18n/en.json        catalog tiếng Anh (khóa là câu tiếng Việt)
schema/             JSON Schema của cấu hình
docs/               hướng dẫn, phím, AI, kiến trúc, hiệu năng, khác biệt so với 1.x, ảnh chụp (screenshots/),
                    tài liệu đã xong (history/)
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
| `git::runtime` | Git có dùng được không (thiếu, ngoài PATH, quá cũ, lỗi) và hướng dẫn cài/cập nhật theo hệ điều hành; tính năng theo phiên bản Git |
| `git::refs` / `git::transfer` | Tạo/xóa/đổi tên branch và tag, push tag; pull/push một nhánh, pull all |
| `git::graph` / `git::inspect` | Git graph, chi tiết commit và diff; working tree, stash, tag, reflog, worktree, submodule, so sánh hai ref |
| `git::operations` | Thao tác working tree và lịch sử theo cặp lập kế hoạch / thực hiện (stage, commit, stash, cherry-pick, revert, rebase, bisect…) |
| `git::commit_push` / `git::commit_context` | Commit & Push một lần xác nhận; những gì commit sẽ lấy và message gợi ý |
| `git::identity` / `git::custom` | Danh tính Git theo phạm vi; lệnh tùy chọn chỉ đọc |
| `actions` | Bảng action: phím, nhãn, ngữ cảnh; dùng chung cho footer, `?`, Ctrl+P và phím tùy chỉnh |
| `workspace` / `search` / `folders` | Lọc và sắp xếp repo, tìm không phân biệt dấu, duyệt thư mục khi thêm repo |
| `config` | Cấu hình: kiểu dữ liệu, kiểm tra hợp lệ, lưu nguyên khối và gộp thay đổi của phiên khác |
| `update` | Phiên bản mới nhất (tag qua `git ls-remote`), nhận ra cách cài từ vị trí file chạy, lập kế hoạch và cập nhật: npm, hoặc tải gói phát hành + SHA-256 + thay file chạy |
| `journal` | Log JSONL xoay vòng, che thông tin nhạy cảm |
| `jobs` | Worker pool: xếp hàng theo repo / thư mục Git chung, ưu tiên, gộp lần đọc trùng, epoch thay đổi; luồng riêng cho việc chờ mạng |
| `cancel` | `CancelToken`: yêu cầu dừng, đi theo luồng; `runner` dừng `fetch`/`ls-remote`, các bước ghi hỏi trước khi bắt đầu |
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
| `views::progress` | Cách hiện việc đang chạy, dùng ở mọi nơi: spinner, thanh, dòng trạng thái, khung đang đọc |
| `views::dialog` | Dialog nhập liệu, xác nhận, menu, thông báo; giữ chuột khi đang mở |
| `views::logs` | Trang Logs: bộ lọc, LIVE/tạm dừng, bảng log |
| `views::graph` / `views::commit` | Branch: danh sách nhánh, Git graph, thanh chọn repo; chi tiết commit và diff |
| `views::inspect` | Stash, Tag, working tree và các trang xem khác; thẻ chi tiết |
| `views::settings` | Settings ứng dụng, danh tính Git, thẻ worker và hàng đợi |
| `navigation` / `help` | Lịch sử điều hướng giữa trang và dialog; nội dung `?` |

## kapygit

| Module | Trách nhiệm |
| --- | --- |
| `app` | Trạng thái ứng dụng, luồng thao tác (`flows`; `run_operation` cho thao tác giữ khóa, `run_read` cho trang đọc), tiến độ và cách dừng (`progress`), xử lý phím (`keys`), dựng khung hình (`frame`) |
| `agent` | `kapygit ai` và `kapygit mcp`: bảng lệnh (`catalog`), thực thi, cài cho MCP client (`clients`), hướng dẫn và skill (`guide`) |
| `crash` / `terminal` / `watch` / `runtime` | Bắt panic và trả terminal về bình thường; raw mode và luồng đọc stdin; theo dõi `.git`; executor cục bộ |

Mọi lỗi dùng `core::Error`: `Git` (lệnh thất bại, kèm output), `Refused` (một lớp bảo vệ từ chối, thông điệp đã dịch), `Io`, `Cancelled` (người dùng dừng). `error::advice` đổi lỗi Git hay gặp thành việc cần làm.

## Quy tắc bảo trì

1. **Ranh giới lớp.** `kapygit-tui` không gọi `std::process`; mọi thao tác Git đi qua `core::jobs`. Màn hình nhận dữ liệu đã đọc và trả về hành động.
2. **Bảo vệ trước khi ghi.** Mọi thao tác ghi có preview, xác nhận, và kiểm tra lại trạng thái ngay trước khi thực hiện. Không reset, rebase hay push cưỡng bức; `main`/`master` chỉ xem/pull.
3. **Chuỗi hiển thị.** Viết câu tiếng Việt trong `t!()` và thêm bản dịch vào `i18n/en.json`; test của core báo câu thiếu và placeholder lệch.
4. **Test.** Logic thuần có unit test cạnh code (`#[cfg(test)]`); thao tác Git có test tích hợp với repo tạm và bare remote; `crates/kapygit/tests/` chạy binary thật (test driver, `kapygit ai`, MCP). Giao diện được so từng ký tự với dữ liệu golden của bố cục 1.x (bộ icon `classic`); thay đổi có chủ đích ghi ở [differences.md](differences.md) trước khi ghi lại golden.
5. **Định dạng.** `cargo fmt` (cấu hình `rustfmt.toml`), `cargo clippy --all-targets` không cảnh báo.
