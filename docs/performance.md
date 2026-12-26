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
   - Trang hiện ngay với dữ liệu lần trước của repo (`graph_repos`), hoặc khung ghi "Đang đọc …" (`views::progress::placeholder`).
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
| `?`, Tab, `3` Logs, `4` Workers (sơ đồ thẻ lúc đo), Ctrl+P | 11–30 / 11–30 ms | 12–28 / 12–28 ms |
| `5` Settings | 11–16 / **khoảng 1.000 ms** | 12–16 / **12–16 ms** |
| `2` Branch | 12–17 / **275–1.361 ms** | 13–16 / 200–270 ms (trang đã hiện ở 13–16 ms, graph điền vào sau) |

Trong chế độ test driver (pipe): `a` 7–13 ms, `2` 5–8 ms (trước đây 130–620 ms), `?` 7–30 ms.

## Kiểm tra hồi quy

- `crates/kapygit/tests/driver.rs` có test `keys_open_their_screen_within_the_latency_budget`. Với `a`, Ctrl+P, `2`, `3`, `4`, `5` và `z`, test đo từ lúc gửi phím đến khung hình đích, lấy trung vị của 3 lần.
- Ngưỡng mặc định là 150 ms; đổi bằng `KAPYGIT_LATENCY_BUDGET_MS` khi máy CI quá chậm.
- Đo tay qua ConPTY: script PowerShell/C# chạy `kapygit` trong pseudo console, gửi phím và ghi thời điểm có output (không nằm trong repo). Cách này gần với Windows Terminal hơn test driver.

## Dữ liệu cũng dưới 150 ms

Đợt hai: không chỉ trang hiện ngay, mà dữ liệu Git đọc từ máy cũng đến trong 150 ms.

1. **Lệnh Git độc lập chạy song song** (`runner::joined` với `std::thread::scope`): một trang chờ lệnh chậm nhất, không chờ tổng.
   - **Graph:** 7 lệnh cùng lúc (`for-each-ref` ×2, `remote`, tag, `status`, `worktree list`, `log`). `log --all` đã gồm HEAD nên không phải chờ `status` (bỏ `refs/stash`, xem thẻ Stash).
   - **Chi tiết commit:** `show` và `diff-tree <sha>^1 <sha>` chạy cùng lúc. Commit gốc (không có cha) được đọc lại bằng `--root`.
   - **Trang xem:** tên branch chạy cùng lúc với phần đọc riêng của từng trang. Working tree: `status` và hai `numstat`. Tags: tag, `tag --merged HEAD`, `describe`. Stash: danh sách và file.
   - **Danh tính Git:** kiểm tra repo và `git config` chạy cùng lúc.
2. **Cache theo SHA:** chi tiết commit, diff từng file và file mới (untracked) của stash không bao giờ đổi với một SHA, nên đọc một lần là đủ (tối đa 256 / 512 mục).
3. **Đọc trước:**
   - Khi Workspace đang hiện, graph và stash của repo đang chọn được đọc ở mức ưu tiên thấp.
   - Trong Branch, commit đang chọn và diff của file đầu tiên được đọc sau khoảng 60 ms; lựa chọn mới nhất thắng.
   - Enter trên một commit vì vậy gần như tức thì.
4. **Không chờ việc phụ:**
   - Graph không chờ lượt đọc trạng thái cho thanh repo (lượt đó chạy riêng).
   - Mở commit không còn kéo theo lượt đọc lại trạng thái các repo, vì chỉ là trang đọc.

Số đo: thời gian đến khung hình có dữ liệu, chế độ test driver, Windows, repo 40 commit, 4 tag, 1 stash, 4 lần mỗi thao tác.

| Thao tác | Trước | Sau, debug | Sau, release |
|---|---|---|---|
| Branch (graph) | 126–494 ms | 43–64 ms | 62–116 ms |
| Stash | 247–264 ms | 68–88 ms | 117–132 ms |
| Working tree | 157–193 ms | 62–114 ms | 117–129 ms |
| Tags | 210–441 ms | 90–124 ms | 119–133 ms |
| Settings (danh tính Git) | 145–168 ms | 101–122 ms | 95–137 ms |
| Mở commit + diff | 246–422 ms | 6–19 ms | 4–7 ms |

Bản release không nhanh hơn rõ rệt vì thời gian chủ yếu là khởi động tiến trình `git`. Lần đo release chạy ngay sau khi build nên máy còn bận.

## Không thể dưới 150 ms

Pull, fetch, push, Pull all, kiểm tra kết nối và tình trạng tag trên remote phải đi qua mạng, nên thời gian phụ thuộc remote. Khi đó app:

- hiện tiến độ sau 150 ms (nhanh hơn thì chỉ hiện kết quả, không nháy), dừng được bằng `Esc`;
- không chặn các trang chỉ đọc;
- đọc tình trạng remote của trang Tags ở nền, nên danh sách tag local hiện trước.

## Khởi động, mạng và thoát

Đo bản release trên Linux (4 nhân), 40 repo mẫu, cùng một script cho cả hai bản. Git được bọc để mỗi tiến trình chậm thêm 45 ms (như Windows) ở các dòng có ghi, và lệnh mạng trả lời sau thời gian đã ghi.

| Tình huống | 2.6.0 | Bản này |
|---|---|---|
| Thẻ Branch có dữ liệu, tính từ khung hình đầu tiên (40 repo, Git +45 ms, remote 1 s) | 1,98 s | 0,38 s |
| Fetch 8 repo (remote 1 s) | 2,21 s | 1,17 s |
| `q` khi 8 repo đang chờ remote 10 s | 28,8 s | 0,02 s |
| Phím di chuyển, 40 repo: trung vị / p95 | 1,2 / 1,7 ms | 1,2 / 1,7 ms |
| CPU khi rảnh 5 giây | 10–20 ms | 10–20 ms |
| Bộ nhớ cao nhất | 17,6 MiB | 18,1 MiB |

Cách làm:

- **Luồng mạng riêng** (`jobs::pool`): việc chờ remote không chiếm worker, tối đa 2 × số worker việc cùng lúc.
- **Khởi động không giữ khóa `busy`:** trạng thái repo đọc ở nền, repo đang chọn trước.
- **Dừng được** (`core::cancel`): mỗi thao tác có một `CancelToken`; `Esc` và lúc thoát hủy nó. Chỉ `fetch` và `ls-remote` bị dừng giữa chừng; các bước ghi kiểm tra token *trước* khi bắt đầu.
- **Lượt đọc cũ không đè lượt mới:** mỗi lượt đọc trạng thái nhớ lúc bắt đầu.
