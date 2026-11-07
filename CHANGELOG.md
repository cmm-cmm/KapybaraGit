# Changelog

Lịch sử bản TypeScript (1.0.0–1.0.9) nằm trong `CHANGELOG.md` của [cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript).

## 2.0.0-alpha.1 · chưa phát hành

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
