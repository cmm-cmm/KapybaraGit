# Hiệu năng: phản hồi phím dưới 150 ms

Mục tiêu: **mọi phím và click có phản hồi trên màn hình trong 150 ms.** Trang và hộp thoại mở xong trong ngưỡng đó. Việc phải chờ Git, như đọc graph, pull hay fetch, hiện tiến trình ngay và điền kết quả khi Git trả lời.

## Vì sao trước đây chậm

| Nguyên nhân | Ảnh hưởng |
|---|---|
| Mỗi tiến trình `git` trên Windows tốn **40–80 ms** (đo trên máy dev: `git config --get` 42–81 ms, `git status` 40–61 ms, `git log` 43–67 ms) | Màn hình chờ *n* lệnh `git` nối tiếp thì tốn *n* × 40–80 ms |
| Branch, Settings và các trang xem (Working tree, Stash, Tags…) chỉ đổi màn hình **sau khi** worker đọc xong | Settings mất khoảng 1.000 ms (7 lệnh `git`), Branch 275–1.361 ms |
| Các việc đọc này giữ khóa `busy` | Trong lúc đó phím bị bỏ qua, còn `2` và `5` bị bỏ qua hoàn toàn; người dùng phải nhấn lại nên cảm giác trễ |

## Cách làm hiện tại

1. **Mở trang ngay, điền sau** (`flows::show_graph_now`, `open_settings`, `open_inspect`):
   - Trang hiện ngay với dữ liệu lần trước của repo (`graph_repos`), hoặc khung trống kèm "Đang đọc dữ liệu Git…".
   - Dữ liệu mới thay vào khi worker xong.
   - Nếu tải lỗi, app quay về trang trước và báo lỗi tại đó.
2. **Đọc không giữ khóa `busy`** (`flows::run_read`):
   - Việc tải dữ liệu hiển thị không chặn phím.
   - Kết quả đến muộn (người dùng đã chuyển trang) bị bỏ qua nhờ kiểm tra `view_revision`.
   - Thao tác ghi vẫn dùng `run` và vẫn chạy từng thao tác một.
3. **Gộp lệnh Git:**
   - Danh tính Git (`user.name`/`user.email` ở global, local và giá trị hiệu lực) đọc bằng một lệnh `git config --show-scope --show-origin --get-regexp` thay vì 6 lệnh.
   - Với lệnh kiểm tra repo, Settings còn 2 tiến trình `git`.

## Số đo (debug build, Windows, qua ConPTY như Windows Terminal)

"Đầu tiên" là lúc có byte output đầu tiên; "xong" là output cuối cùng trước 150 ms im lặng.

| Phím | Trước: đầu tiên / xong | Sau: đầu tiên / xong |
|---|---|---|
| `a` Thêm repo | 11–27 / 11–27 ms | 13–27 / 13–27 ms |
| `?`, Tab, `3` Logs, `4` Workers, Ctrl+P | 11–30 / 11–30 ms | 12–28 / 12–28 ms |
| `5` Settings | 11–16 / **khoảng 1.000 ms** | 12–16 / **12–16 ms** |
| `2` Branch | 12–17 / **275–1.361 ms** | 13–16 / 200–270 ms (trang đã hiện ở 13–16 ms, graph điền vào sau) |

Trong chế độ test driver (pipe): `a` 7–13 ms, `2` 5–8 ms (trước đây 130–620 ms), `?` 7–30 ms.

## Kiểm tra hồi quy

- `crates/kapygit/tests/driver.rs` có test `keys_open_their_screen_within_the_latency_budget`. Với `a`, Ctrl+P, `2`, `3`, `4`, `5` và `z`, test đo từ lúc gửi phím đến khung hình đích, lấy trung vị của 3 lần.
- Ngưỡng mặc định là 150 ms; đổi bằng `KAPYGIT_LATENCY_BUDGET_MS` khi máy CI quá chậm.
- Đo tay qua ConPTY: script PowerShell/C# chạy `kapygit` trong pseudo console, gửi phím và ghi thời điểm có output (không nằm trong repo). Cách này gần với Windows Terminal hơn test driver.

## Còn chậm hơn 150 ms (dữ liệu, không phải phản hồi)

- Graph của Branch điền vào sau 200–270 ms với repo nhỏ, lâu hơn với repo lớn. Trang và phím vẫn dùng được trong lúc chờ.
- Chi tiết commit, diff, pull, fetch, merge: phụ thuộc Git và mạng. Màn hình hiện trạng thái đang chạy ngay.
- Hướng tiếp theo: gộp các lệnh Git khi đọc graph và chi tiết commit, và cache kết quả theo fingerprint `.git` như cache trạng thái repo.
