# Changelog

Lịch sử bản TypeScript (1.0.0–1.0.9) nằm trong `CHANGELOG.md` của [cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript).

## 2.0.0-alpha.1 · chưa phát hành

- **Lệnh cho AI agent và script** ([docs/ai.md](docs/ai.md)):
  - `kapygit ai <lệnh>` chạy không cần terminal và in một object JSON: `repos`, `status`, `check`, `fetch`, `sync`, `merge-plan`, `merge-apply`, `merge-abort`, `logs`, `help`;
  - `kapygit mcp` là máy chủ MCP qua stdio, cung cấp cùng các lệnh làm tool (có input schema và annotation đọc/ghi);
  - lệnh ghi cần `--yes` / `"confirm": true`; merge chỉ chạy từ plan của `merge-plan` và bị từ chối nếu nhánh đã đổi, tree bẩn hoặc nhánh được bảo vệ; không push;
  - dùng chung cấu hình và log với TUI.
- **Giao diện mới với icon.**
  - Tab, tiêu đề panel, trạng thái repo (`✓ ✎ ⇅ ⚑ ✗`), ô chọn `[✓]`/`[ ]`, nhánh (`◉ ≡ ↑↓ ◌`), log, job, toggle (`◉ BẬT`/`○ TẮT`) và dialog đều có icon; panel bo góc.
  - Bộ icon chọn được: `unicode` (mặc định), `nerd`, `ascii`, `classic` (giao diện 1.x), trong Settings, cấu hình `icons` hoặc `KAPYGIT_ICONS`.
  - Ảnh trong `docs/screenshots/` tạo lại từ binary Rust bằng `scripts/screenshots/all.sh`.
- **Hiệu năng** (đo trên 40 repo, xem `docs/improvements.md`):
  - làm mới định kỳ chỉ còn 1 tiến trình `git` mỗi repo khi không có gì đổi (160 → 40 mỗi lần);
  - CPU khi rảnh giảm hơn một nửa;
  - mỗi phím tốn 1,8 ms thay vì 5,2 ms vì frame không còn sao chép cấu hình và snapshot;
  - khởi động bớt 2 tiến trình `git` mỗi repo (202 → 162 với 40 repo): vị trí thư mục Git đọc thẳng từ `.git`, còn nhánh đã có trong đích lấy cùng lệnh đọc danh sách nhánh (`%(ahead-behind)`, Git 2.41+).
- **Chạy được ở terminal 80 × 24** (cỡ mặc định của phần lớn terminal): tối thiểu giảm từ 74 × 26 xuống 74 × 24; ở cửa sổ hẹp, số liệu trên header bỏ bớt mục ít quan trọng để nằm cùng dòng tab thay vì chiếm thêm một dòng.
- **Windows:** khi thoát, ứng dụng không hỏi lại stdin có phải terminal hay không (lần hỏi đó có thể treo khi stdin là pipe và đang có lệnh đọc chờ); kết quả hỏi lúc khởi động được dùng lại. Chưa kiểm chứng trên Windows.
- **Workflow phát hành** `release.yml`: tag `v*` build, test và đóng gói cho Linux, macOS và Windows, kèm `SHA256SUMS.txt`, vào một release nháp.
- **Đánh giá và đề xuất** cải thiện xử lý, hiệu năng và giao diện trong `docs/improvements.md`; các đề xuất đã được thực hiện (trạng thái từng mục ghi trong tài liệu đó):
  - không tự chọn nhánh mà nhánh đích đã chứa; nhánh đó hiện mờ `✓ đã có trong đích` và xếp cuối; thứ tự nhánh tự nhiên; đếm nhánh có commit mới;
  - danh sách repo một dòng khi dài; Activity gộp kết quả kết nối; footer tối đa 2 dòng; ngày tương đối trong graph; dòng trạng thái ghi thời điểm đọc;
  - theo dõi thư mục `.git` (commit/checkout/fetch từ nơi khác hiện sau khoảng 0,1 s);
  - làn mạng riêng cho kiểm tra kết nối, dùng lại kết quả theo máy chủ, số worker theo CPU, cache Git graph;
  - release thêm Linux ARM64, file Homebrew/Scoop và bước ký macOS (khi có secret); test chạy binary thật trên 3 hệ điều hành;
  - script benchmark trong `scripts/bench/`.
- **Viết lại bằng Rust**, giữ nguyên giao diện TUI.
  - Workspace Cargo gồm `kapygit-core` (Git, cấu hình, log, worker, i18n), `kapygit-tui` (phím/chuột, bộ vẽ, màn hình) và file chạy `kapygit`.
  - Đã port: chạy Git, trạng thái, sync, merge, kiểm tra kết nối, custom command, cấu hình (lưu gộp nhiều phiên), log JSONL, worker pool; bộ vẽ màn hình, frame terminal, giải mã phím/chuột, các view chung, dialog và trang Logs.
  - Các phần trên khớp bản TypeScript qua dữ liệu golden.
  - Còn lại ghi ở `docs/rust-migration.md`.
- **Tách repo.**
  - Bản TypeScript chuyển sang `cmm-cmm/Kapybara-Git-Type-Stript` cùng toàn bộ lịch sử; repo này chỉ còn mã Rust.
  - README được viết lại.
  - Hướng dẫn sử dụng chuyển sang `docs/usage.md`, ảnh chụp sang `docs/screenshots/`.
  - CI chạy `fmt`, `clippy` và `test` trên Linux/Windows/macOS, kèm một job với Git 2.38.2.
