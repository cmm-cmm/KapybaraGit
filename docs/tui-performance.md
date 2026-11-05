# Kapybara Git · độ trễ TUI

Đo trên Windows với Node 26.8.1, so sánh CLI JavaScript đã build của bản 1.0.4 và 1.0.5 trên cùng máy. Dùng repo tổng hợp một commit và hai branch; không đọc/sửa repo người dùng hoặc truy cập mạng.

Mỗi màn hình Workspace, Branch, Logs, Workers, Settings có ba lần mở phần chi tiết/ô nhập rồi nhấn Esc. Số đo bắt đầu khi gửi byte Esc, kết thúc khi tiến trình CLI xuất frame đã quay lại đúng danh sách/ngữ cảnh; không bao gồm thời gian terminal/desktop vẽ pixel.

| Phép đo (15 mẫu) | 1.0.4 | 1.0.5 |
| --- | ---: | ---: |
| Esc p50 | 511.77 ms | 45.45 ms |
| Esc p95 | 521.67 ms | 52.64 ms |
| Frame mỗi lần Esc | 2 | 1 |

Trung vị giảm khoảng 91%. Đây là số đo tại máy thử nghiệm; độ trễ thay đổi theo terminal, tải máy và kết nối SSH.

Esc local chờ 35 ms thay cho 500 ms; SSH dùng 200 ms mặc định và có thể điều chỉnh `KAPYGIT_ESCAPE_TIMEOUT_MS`. Mã CSI/SS3 chưa đủ dữ liệu vẫn chờ 500 ms riêng. Render được gộp theo vòng lặp sự kiện; stdout chỉ nhận các dòng thay đổi và được kiểm soát khi buffer đầy. Resize/theme/quay lại từ công cụ ngoài vẫn vẽ lại toàn bộ. Thao tác đổi focus/quay lại không phát sinh lệnh Git.

Lặp lại sau khi build:

```powershell
npm run build
npm run benchmark:tui -- --entry dist/cli.js --out .git/tui-latency.json
```

Benchmark tạo và dọn fixture riêng. Kiểm thử đi kèm xác nhận: mã phím bị chia nhỏ vẫn nguyên vẹn, mỗi đợt thông báo chỉ vẽ một lần, thay một dòng chỉ ghi dòng đó, màn hình được xóa đúng khi thu nhỏ và click không lọt xuống nền dialog khi render được gộp.

## Dialog và cập nhật terminal · 1.0.6

So sánh CLI đã build 1.0.5/1.0.6, cùng máy và fixture như trên. Mỗi thao tác gửi phím riêng, chờ frame không bận rồi mới gửi tiếp; mã Esc mở rộng dùng cho phép đo đóng dialog để tách thời gian giải mã Esc đơn. Menu có 11 mục, nhận 12 lần ↓ mỗi lượt, gồm hai lần chạm cuối danh sách. Các frame headless không có màu; phép đo số byte bên dưới bật ANSI màu rõ ràng.

| Thao tác | Số mẫu | 1.0.5 p50 / p95 | 1.0.6 p50 / p95 |
| --- | ---: | ---: | ---: |
| Gõ một ký tự | 69 | 1.67 / 2.53 ms | 0.42 / 0.78 ms |
| Đổi focus dialog | 3 | 1.64 / 2.29 ms | 0.34 / 0.47 ms |
| Phím ↓ trong menu | 36 | 1.19 / 1.72 ms | 0.41 / 0.56 ms |
| Mở dialog nhập | 3 | 1.51 / 10.30 ms | 1.76 / 6.38 ms |
| Đóng dialog nhập | 3 | 2.10 / 2.10 ms | 1.13 / 3.39 ms |
| Dựng lại preview 1.000 dòng khi cuộn, có màu | 49 | 3.684 / 7.172 ms | 0.075 / 0.296 ms |
| Byte ANSI mỗi lần thêm ký tự vào ô nhập | 39 | 579 / 579 byte | 163 / 163 byte |

Trung vị gõ giảm khoảng 75%, di chuyển menu 66%, dựng preview đã mở 98%; lượng byte giảm 72%. Preview đo trực tiếp hàm dựng dialog sau lần đầu, không bao gồm I/O terminal. Mở/đóng chỉ có ba mẫu mỗi loại nên biến động cao; số đo không chứng minh mọi thao tác đều nhanh hơn. Esc đơn trên 15 mẫu vẫn khoảng 45 ms (p95 52 ms), giữ cơ chế phân biệt mã phím và SSH của bản trước.

Nền dialog giữ yên khi nhập/cuộn; đóng dialog làm mới trang nền. Resize/theme/thay đổi trạng thái bận cũng hủy nền cũ. Preview được ngắt dòng lại khi nội dung hoặc chiều rộng đổi. Danh sách menu chỉ cuộn khi chạm mép và cập nhật vùng click theo viewport. Worker/log được gộp theo nhịp 16 ms; phím, chuột, resize và `drain` được ưu tiên.

Terminal chỉ gửi vùng ký tự khác nhau, khôi phục foreground/background/bold và tính cột CJK. Dòng có emoji, dấu kết hợp, điều khiển/SGR ngoài tập hỗ trợ hoặc thay đổi độ rộng dùng cách vẽ nguyên dòng. Resize/theme/quay lại từ công cụ ngoài vẫn vẽ toàn bộ. Kiểm thử có mô phỏng terminal độc lập để đối chiếu ký tự và màu sau mỗi bản cập nhật, cùng các ca hủy/xác nhận liên tiếp và Unicode dài.

```powershell
npm run build
npm run benchmark:tui -- --dialogs --entry dist/cli.js --out .git/dialog-latency.json
```

Ảnh [menu cuộn](dialog-menu.png) lấy từ output ANSI của CLI có màu, dựng lại các cập nhật hàng/cột để kiểm tra trực quan. Kết quả phụ thuộc terminal, SSH và tải máy; các số đo không bao gồm thời gian desktop vẽ pixel.

Kiểm tra bản 1.0.6: bộ đầy đủ `npm run check` đạt **191/194**, ba ca Unix/Linux bỏ qua trên Windows. Sau khi bổ sung fixture ANSI tường minh để kiểm tra màu kể cả khi môi trường bật `NO_COLOR`, **38/38** ca dialog/input/chuột/render đạt. Bộ tương ứng kèm lưu trữ/TUI dùng entry JavaScript của gói `.tgz` đạt **80/81**, một ca Linux bỏ qua; `--version` và `--diagnostics` xác nhận 1.0.6.
