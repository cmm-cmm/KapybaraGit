# Changelog

## 1.0.4 · bản cài thử

- Workspace có Pull (`p`) và Push (`P`) theo branch đang chọn hoặc HEAD, chọn remote và preview/xác nhận; giữ bảo vệ main/master, dirty-tree và stale preview.
- Settings thêm `askPushAfterMergeAll`, mặc định tắt. Khi bật, Merge all thành công mới hỏi push nhánh đích từng repo; hủy giữ local, xác nhận kiểm tra lại tất cả repo trước khi push tuần tự, không force/tag.
- Nút Commit / Stage HEAD (`C`) hiện ở cả hai cột Branch, dùng dialog stage/commit và kiểm tra nhánh bảo vệ.

- Workspace: Enter/nhấp đúp tên repo chuyển focus sang Repo overview, Esc/chuột phải về danh sách repo. Overview dùng cột phải khi cửa sổ nhỏ và không làm thay đổi lựa chọn branch phía sau.
- Tab/Shift+Tab đi qua Repo → Overview → Branch; click chọn từng khung, giữ repo/branch đang chọn khi quay lại. Enter ở overview/branch mở thông tin; menu repo chuyển sang phím `o` và nút Menu.
- Workers: chọn job bằng bàn phím/chuột, Enter/nhấp đúp mở chi tiết; đóng về đúng dòng và giữ job khi danh sách cập nhật. Các màn hình Branch, commit/diff, Logs, Settings và working tree giữ quy tắc quay lại từng cấp.

## 1.0.3 · bản cài thử

- Esc/chuột phải không chuyển giữa 5 màn hình chính; dùng phím 1–5 hoặc click tab để chọn màn hình.
- Quay lại từng cấp: Git Graph về danh sách branch, diff commit về danh sách file, chi tiết working tree về danh sách. Giữ vị trí và dữ liệu đang xem.
- Giữ tab chính của màn hình con, menu và thông báo lỗi; Esc đóng đúng ngữ cảnh trước đó. Enter trong Workers không còn đưa về Workspace.
- Cập nhật trợ giúp/footer và kiểm thử Esc, chuột phải, dialog lồng nhau, lỗi đọc preset, lựa chọn branch và tác vụ đọc đang chạy.

## 1.0.2 · bản cài thử

- Sửa so khớp phím tùy chỉnh chưa khai báo khiến mũi tên, Tab, Home/End và Backspace bị hiểu nhầm thành lệnh về Workspace.
- Ghép mã phím terminal trước khi xử lý; hỗ trợ ANSI/SS3, CSI-u, ConPTY, phím lặp/nhả và dữ liệu chia nhỏ. Chặn mã điều khiển không hỗ trợ và nội dung paste kích hoạt nhầm phím tắt.
- Ổn định hướng chọn cột trong Workspace/Git identity; giữ lượt đổi worker khi nhấn nhanh, thêm điều hướng nhanh trong danh sách/menu và Home/End theo cột trong màn hình chi tiết.
- Sửa menu repo khi đổi phím tắt; kiểm tra kết quả bất đồng bộ để thao tác cũ không kéo người dùng về màn hình trước.

## 1.0.1 · bản cài thử

- Sửa mở thư mục Workspace: Windows dùng thao tác mở thư mục mặc định, chờ xác nhận từ lệnh mở và hiển thị lỗi thay vì báo thành công ngay khi spawn.
- Tối ưu Linux CLI/SSH: mở shell tại repo khi không có desktop, `exit` quay lại TUI và làm mới Git; hỗ trợ chọn `shell`/`desktop` qua `KAPYGIT_FOLDER_MODE`.
- Thêm thanh REPO trong Branch, danh sách tìm kiếm lấy từ Workspace và nút trước/sau; giữ ngữ cảnh từng repo, đồng bộ repo đang chọn và giữ repo cũ khi tải lỗi.

- Thêm mở thư mục repo bằng `O` trong Workspace/Branch, menu repo, Ctrl+P và footer; dùng trình quản lý tệp hệ điều hành, giữ TUI hoạt động và không thay đổi trạng thái Git.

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
