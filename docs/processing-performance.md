# Kapybara Git · TUI và xử lý Git 1.0.7

So sánh bản JavaScript 1.0.6 tại đầu phiên với 1.0.7 trên cùng máy Windows/Node 26.8.1/Git 2.56. Cả hai giữ cách đếm commit theo lô và đọc đầy đủ output Git. Benchmark chỉ tạo repo tạm, không truy cập mạng hay sửa repo đang dùng.

## Đọc Git và dựng màn hình

Fixture gồm 200 commit, 501 branch local, 500 branch remote và 2.000 bản ghi log; cây sạch, không operation đang chạy. Mỗi phép đo bỏ lần chạy đầu. Git đo bảy mẫu; dựng màn hình đo 150 mẫu có ANSI màu, kích thước 108×19.

| Phép đo | 1.0.6 p50 / p95 (ms) | 1.0.7 p50 / p95 (ms) | Lệnh Git mỗi lượt |
| --- | ---: | ---: | ---: |
| Đọc trạng thái repo | 240.586 / 244.563 | 125.600 / 141.971 | 10 → 4 |
| Kiểm tra cây sạch | 226.461 / 235.849 | 39.396 / 39.851 | 10 → 2 |
| Đọc graph đầy đủ | 339.773 / 347.410 | 250.835 / 263.372 | 9 → 7 |
| Tính/vẽ khi di chuyển Branch | 3.793 / 5.425 | 0.673 / 1.412 | 0 |
| Tính/vẽ khi di chuyển Logs | 3.443 / 4.615 | 0.234 / 0.431 | 0 |

Chu trình Branch di chuyển con trỏ, tra branch đang chọn tám lần để mô phỏng action/footer, rồi dựng trang. Logs dùng bộ lọc `branch`, đọc lựa chọn và dựng trang sau khi danh sách đã tạm dừng. Các số đo này không bao gồm việc terminal nhận/vẽ dữ liệu; chi phí lọc/nhóm lần đầu vẫn tồn tại.

## Phím và menu qua CLI

Một fixture riêng có 1.002 branch local. Tiến trình CLI nhận từng phím, xuất frame headless không bận rồi mới nhận phím tiếp theo. Thời gian tính từ gửi byte đến nhận frame; không đo thời gian desktop vẽ pixel.

| Thao tác | Số mẫu | 1.0.6 p50 / p95 (ms) | 1.0.7 p50 / p95 (ms) |
| --- | ---: | ---: | ---: |
| Mũi tên di chuyển branch | 36 | 4.70 / 14.32 | 1.23 / 1.98 |
| Mở Ctrl+P ở Branch | 3 | 10.27 / 11.15 | 1.29 / 2.77 |
| Gõ bộ lọc trong Ctrl+P | 18 | 1.80 / 3.36 | 0.49 / 0.87 |

Phép đo ANSI màu riêng trên graph 108×14, ba lượt xuống sáu/lên sáu dòng: tổng 36 lần cập nhật giảm **36.654 → 31.413 byte** (14%). p50 gần như không đổi (**905 → 904 byte**); p95 **1.440 → 1.089 byte**. Đây là lượng output do bộ vẽ tạo ra, không bao gồm độ trễ truyền/vẽ terminal.

Danh sách Workspace/Branch/Logs chỉ cuộn khi chạm mép, giữ đúng vùng click sau cuộn/resize. [Ảnh Branch](branch-scroll.png) chụp từ output ANSI của CLI: sau khi cuộn xuống rồi lên một dòng, vùng đang thấy giữ nguyên. Worker vẫn dùng số lượng đã thiết lập 1–4.

## Thay đổi và kiểm tra

HEAD, SHA và số file được đọc bằng một lệnh `status --porcelain=v2 --branch -z`; kiểm tra cây sạch luôn đọc mới và không ghi lại index. Rename/copy bỏ qua đúng bản ghi đường dẫn thứ hai, conflict/untracked được tính riêng. Đường dẫn các operation được lấy trong một lần `rev-parse`, giữ thứ tự ưu tiên marker và tách đúng linked worktree; đường dẫn chứa xuống dòng dùng cách đọc riêng.

Graph đọc log song song với worktree/merged metadata. TUI tái sử dụng nhóm L/R khi dữ liệu không đổi, phát hiện refs bị sửa tại chỗ và lập chỉ mục nhãn theo SHA. Logs làm mới kết quả lọc khi journal hoặc bộ lọc đổi, kể cả khi số bản ghi giữ nguyên do giới hạn bộ nhớ. Menu/footer tính trạng thái lệnh một lần. Hàng đợi quét tuyến tính theo số job/root, vẫn giữ rào thứ tự cho các job cùng repo và ưu tiên job độc lập.

Kiểm thử gồm HEAD chưa có commit/detached, không ghi index, rename/conflict, operation tại worktree riêng, thay đổi refs/cache tại chỗ, log live/pause/reload, ưu tiên đọc/ghi và phím/chuột sau cuộn. Việc bảo vệ main/master, dirty tree và revalidate trước thao tác ghi giữ nguyên; không dùng cache giao diện để chấp nhận preview Git.

`npm run check` đạt **200/204**, 0 lỗi; bốn ca Unix/Linux bỏ qua trên Windows, gồm đường dẫn có xuống dòng. Bộ dialog/input/chuột/render/lưu trữ/Logs/Branch/TUI với entry CLI JavaScript lấy từ `.tgz` đạt **102/103**, một ca Linux bỏ qua. Gói đã kiểm tra `--version`/`--diagnostics` là 1.0.7; mười module runtime trong gói khớp bản build.

## Lặp lại

```powershell
npm run build
npm run benchmark:processing -- --out .git/processing.json
npm run benchmark:tui -- --navigation --branches 1000 --entry dist/cli.js --out .git/large-tui.json
```

Dùng `--runtime <thư mục dist>` cho benchmark xử lý để so sánh bản build khác. Số đo phụ thuộc máy, Git, số refs/file, terminal và SSH. Mở menu chỉ có ba mẫu nên có độ biến động cao; không suy rộng thành cam kết tốc độ cho mọi repo.
