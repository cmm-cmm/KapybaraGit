# Changelog

## Unreleased

- Thêm dialog giữa màn hình cho nhập liệu, menu, thông báo và xác nhận; nền mờ, chặn click/phím xuống nền, hỗ trợ Tab/chuột, chỉnh con trỏ và giữ dữ liệu khi nhập lỗi. Dialog merge hiển thị repo/đích và chỉ thực hiện sau xác nhận.

- Đổi tên màn hình Graph thành Branch trên tab 2, menu và trợ giúp; nhãn HEAD trong danh sách branch in đậm màu hồng san hô.

- Thống nhất action theo ngữ cảnh, tìm lệnh Ctrl+P, phím tùy chỉnh và thao tác chuột; bổ sung điều hướng giữ trạng thái, busy/idle và chống kết quả đọc cũ.
- Thêm so sánh ref, lịch sử theo file, đổi tên branch local, upstream/worktree và danh sách tag. Giữ L cyan/R tím, tên branch bảo vệ màu vàng.
- Thêm preset workspace, xuất/nhập cấu hình, schema, theme, chiều rộng panel, wrap diff và refresh có kiểm soát; giữ tương thích cấu hình phiên bản 1.
- Thêm working tree, stage/unstage file, stage hunk/dòng, commit, stash, xung đột, reflog và phục hồi bằng branch; quản lý worktree/submodule.
- Thêm workflow local cherry-pick/revert, rebase/squash/fixup tuyến tính và bisect; preview và kiểm tra lại trạng thái trước khi ghi, giữ bảo vệ main/master.
- Thêm word diff, tích hợp editor/difftool/clipboard/GitHub PR tùy chọn, custom command Git chỉ đọc, chẩn đoán và che credential trong log.
- Yêu cầu Git 2.38.2 trở lên. Gói cài dùng JavaScript đã build; mã nguồn vẫn chạy TypeScript trực tiếp bằng Node 22.18 trở lên.
- Thêm CI Windows/Linux, E2E TUI, benchmark và kiểm tra gói `.tgz` cài đặt thật. Xem [checklist và giới hạn nghiệm thu](docs/de-xuat-cai-tien-lazygit.md).

## 1.0.0

- Dashboard TypeScript quản lý nhiều repo, worker 1–4, đồng bộ fast-forward, preview merge, Graph/diff, branch/tag, Settings và journal.
- Tên sản phẩm Kapybara Git; lệnh gọi `kapygit`.
