# Changelog

Lịch sử bản TypeScript (1.0.0–1.0.9) nằm trong `CHANGELOG.md` của [cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript).

## Chưa phát hành

- **Pull không cần xác nhận:** `p` ở Workspace và `f` ở Branch fetch rồi fast-forward ngay, báo "Đã pull … · thêm N commit" hoặc "đã mới nhất". Chỉ khi local và upstream phân kỳ mới mở menu **Rebase commit local lên upstream / Merge upstream vào branch / Hủy**; rebase và merge đều có preview và xác nhận. Trước đây nhánh phân kỳ chỉ bị từ chối. AI agent: `transfer_plan` trả thêm `ahead`/`behind` và `operation_plan` có thao tác `merge {sha, from}`.
- **Dữ liệu Git đến dưới 150 ms:**
  - **Chạy song song:** các lệnh Git độc lập của một trang chạy cùng lúc. Áp dụng cho graph, chi tiết commit, Working tree, Tags, Stash và danh tính Git.
  - **Cache theo SHA:** chi tiết commit, diff và file mới của stash được nhớ, vì không bao giờ đổi với một SHA.
  - **Đọc trước:** graph và stash của repo đang chọn được đọc trước từ Workspace. Commit đang chọn trong Branch được đọc trước, nên Enter mở gần như tức thì.
  - **Kết quả:** đến khung hình có dữ liệu mất 43–137 ms (trước đây 126–494 ms), mở commit + diff 4–19 ms (trước đây 246–422 ms). Số đo trong `docs/performance.md`.
- **Màn hình Tag rõ hơn:**
  - **Thứ tự và thông tin:** tag sắp theo phiên bản (mới nhất trước). Mỗi tag có loại, ngày, đánh dấu tag nằm trong lịch sử HEAD và tag gần HEAD nhất (`← HEAD +N`).
  - **Tình trạng trên từng remote:** `✓ origin`, `≠ origin` hoặc `chỉ local`, đọc ở nền nên trang mở ngay. Dòng tóm tắt ghi `N tag · M chỉ local`.
  - **Phím:** `n` tạo tag ở HEAD, `b` tạo branch từ tag, `X` xóa tag trên remote (chỉ khi tag trên remote vẫn đúng đối tượng của tag local; có xác nhận).
  - **AI agent:** lệnh `tag_remote_status`, `tag_delete_remote`.
- **Thẻ Stash và worker trong Settings:**
  - **Thanh thẻ** giờ là `1` Workspace, `2` Branch, `3` Stash, `4` Logs, `5` Settings. Thẻ Workers bị bỏ vì worker do ứng dụng tự điều phối; Settings hiện thẳng từng worker và các tác vụ đang chạy hoặc đang chờ, không có trang con. `w` ở Workspace mở Settings.
  - **Thẻ Stash:** mỗi stash ghi message, nhánh lúc lưu và số file (kèm file mới). Khi lưu, chọn tất cả, giữ phần đã stage, chỉ phần đã stage, hoặc các file đã chọn; tên được gợi ý sẵn.
  - **Apply/pop** báo trước file có thể xung đột.
  - **`b`** tạo branch từ stash.
  - **AI agent:** `stash_save` nhận `mode`, thêm thao tác `stash_branch`.
- **Commit thông minh, Commit & Push:** `c` trong working tree mở ô message điền sẵn tiền tố từ tên nhánh (`ABC-12: `, `fix: `, `feat: `…), `↑↓` gọi lại message gần đây và đếm độ dài tiêu đề. Enter cho chọn **Commit**, **Commit & Push** (một xác nhận cho cả hai, push đúng đích đã xem) hoặc **Amend** (từ chối khi commit đã lên upstream). Chưa stage gì thì có "Stage tất cả rồi commit", preview liệt kê từng file. AI agent: thao tác `commit` nhận thêm `all` và `amend`.
- **Test trên Windows:** test sửa danh tính Git global chạy trong tiến trình riêng (`tests/git_identity.rs`). Trước đây, khi nó ghi file cấu hình global dùng chung, các test chạy song song đôi khi gặp lỗi "Permission denied".
- **Thông tin stage rõ hơn:** working tree chia file thành các nhóm Xung đột / Đã stage / Một phần đã stage / Chưa stage / File mới, mỗi nhóm có số file và tổng số dòng. Mỗi file có ký hiệu thay đổi, tên cũ khi đổi tên và số dòng `+/−`; file vừa stage vừa sửa tiếp hiện cả hai phía. Dòng cuối tóm tắt cả working tree. Workspace ghi `2 staged · 1 chưa stage · 1 mới` thay cho `3 thay đổi` (bộ `classic` giữ như cũ). AI agent: `inspect kind=working` trả thêm `change` cho mỗi file.
- **Phản hồi dưới 150 ms:** Branch, Settings và các trang xem (Working tree, Stash, Tags…) mở ngay với dữ liệu lần trước của repo hoặc dòng "Đang đọc dữ liệu Git…", rồi điền khi Git trả lời. Việc đọc này không còn chặn phím: trước đây trong lúc tải, `2`, `5` và nhiều phím khác bị bỏ qua. Settings đọc danh tính Git bằng 1 lệnh `git config` thay vì 6 và mở trong khoảng 15 ms thay vì khoảng 1 s. Số đo và cách kiểm tra trong [docs/performance.md](docs/performance.md); test driver giữ ngưỡng 150 ms.
- **Repo GitHub đổi tên thành `cmm-cmm/KapybaraGit`:** README, lệnh `git clone`/`cargo install` và manifest phát hành dùng địa chỉ mới.
- **Pull all remote về local:** `u` ở Workspace (các repo đã chọn, hoặc repo hiện tại) và `Y` ở Branch fetch mọi remote, fast-forward mọi nhánh local đang chậm hơn upstream và tạo nhánh local cho nhánh chỉ có trên remote. Nhánh không di chuyển được (phân kỳ, đang ở worktree khác, nhánh đang checkout có thay đổi chưa commit, có ở nhiều remote) được bỏ qua và liệt kê kèm lý do, các nhánh khác vẫn được cập nhật. Không merge, rebase, reset hay force. AI agent: lệnh `pull_all`.
- **Ô của nhánh bảo vệ nằm giữa:** xem mục Ô chọn bên dưới.
- **Chuột và phím trên Windows:** console được đặt ở chế độ VT input và tắt QuickEdit trong lúc chạy, nên click chuột trái/phải, phím mũi tên và các nút trong hộp thoại hoạt động trong Windows Terminal, PowerShell và cmd. Chế độ cũ được trả lại khi thoát, khi mở shell/editor và khi gặp lỗi nội bộ.
- **Thêm repo / Quét thư mục có trình duyệt thư mục:** hộp thoại mở sẵn thư mục cạnh repo đang chọn và liệt kê thư mục con, đánh dấu repo Git (`⎇ repo Git`). `↑↓` chọn, `Tab`/`→` mở thư mục (Tab hoàn thành tên đang gõ), `..` lên thư mục cha, `Enter` chọn; click để chọn, click lần nữa hoặc nhấp đúp để mở, cuộn chuột để di chuyển.
- **Icon Settings** của bộ `unicode` đổi từ `⚙` sang `☼`. `⚙` có thuộc tính Emoji nên Windows Terminal vẽ bằng font emoji; `☼` có sẵn trong Cascadia Mono/Code và CaskaydiaCove Nerd Font như `⌂` và `≣`, nên cùng nét với các tab khác. Test bộ icon nay từ chối mọi ký tự có thuộc tính Emoji.
- **Icon Workers** của bộ `unicode` đổi từ `⟳` sang `◐` (đang xử lý). `⟳` không có trong Cascadia Mono/Code và CaskaydiaCove nên được vẽ bằng font khác; các font này không có mũi tên vòng nào, còn `◐` cùng nhóm hình học với `◈ ◉ ◷`.
- **Ô nhập** là một khung bo góc, viền cyan khi đang nhập; trước đây viền và nền tách thành ba dải màu lệch nhau.
- **Đường dẫn sai** báo "Không tìm thấy thư mục" hoặc "Không phải repository Git" thay vì lỗi hệ điều hành của Git (cả trong `kapygit ai`).
- **Clippy với Rust 1.88:** gộp các `if` lồng nhau thành let-chain theo gợi ý `collapsible_if` (bật khi `rust-version` ≥ 1.88).
- **Ô chọn mới:** repo và nhánh được chọn hiện `[■]` màu xanh lá, chưa chọn là `[ ]` mờ, nhánh bảo vệ là `[−]` (không dùng `⊘` vì Cascadia/CaskaydiaCove không có ký tự này: font dự phòng vẽ nó rộng hơn một ô và thấp hơn tâm `[ ]`, nên ô trông lệch). Ô chọn không còn nền màu riêng và không lặp lại dấu `✓` của repo sạch đứng ngay cạnh (bộ `nerd` dùng ô vuông đặc thay cho dấu check; bộ `classic` giữ nguyên giao diện 1.x).
- **Rust tối thiểu là 1.88** (trước là 1.85), cho phép dùng let-chain của edition 2024. Đã chạy toàn bộ test với Rust 1.88.
- **Test chạy được trên Windows và ở mọi múi giờ** (chỉ sửa test, code ứng dụng không đổi):
  - test đổi thời gian của file hoặc thư mục (`git::fingerprint`, `status_cache`) mở chúng với quyền ghi thuộc tính và backup semantics. Trước đây `status_cache` bỏ qua lỗi này, và CI chưa từng chạy tới nó vì dừng ở lỗi trước;
  - đường dẫn tuyệt đối trong `include.path` được so theo cách Windows nối đường dẫn (giữ ổ đĩa);
  - golden test hiển thị giờ theo UTC (`screen::use_utc_times`), nên không còn hỏng trên máy có múi giờ khác UTC. Windows bỏ qua biến `TZ`.

## 2.0.0-alpha.2 · 2026-11-08

Bản alpha.1 chưa từng được phát hành; mọi thay đổi của nó nằm trong mục này.

- **Ổn định:**
  - panic trong một tác vụ, một frame hoặc một phím chỉ dừng việc đó: TUI hiện hộp thoại "Lỗi nội bộ", ghi log, bỏ trạng thái bận và vẫn dùng được (lệnh thoát đang chờ vẫn được thực hiện);
  - panic không bắt được trả terminal về bình thường (raw mode, màn hình phụ, chuột, paste) trước khi thoát;
  - mọi panic, kể cả của worker, ghi kèm backtrace vào `crash.log` cạnh log thay vì in đè lên màn hình;
  - `kapygit ai` và `kapygit mcp` biến lệnh bị panic thành lỗi `internal`, máy chủ MCP vẫn chạy tiếp.
- **Hiệu năng:** tính độ rộng ô theo byte và dùng lại bố cục footer giữa các frame, mỗi phím từ khoảng 2,2 ms còn 2,0 ms (40 repo).
- **Giao diện:**
  - nhánh đã có trong đích đứng dưới dòng `── ✓ N nhánh đã có trong dev ──`;
  - dòng repo không còn hiện số `0` khi không có thay đổi;
  - màn hình trống gợi ý `kapygit mcp install`.
- **Lệnh cho AI agent và script, phủ mọi chức năng** ([docs/ai.md](docs/ai.md)):
  - `kapygit ai <lệnh>` chạy không cần terminal và in một object JSON. Có 47 lệnh:
    - workspace: repo, status, check, fetch, sync, merge, log, thêm/gỡ/sửa repo, thiết lập;
    - trang Branch: branch, graph, commit, diff, so sánh ref, tag, working tree, stash, reflog, worktree, submodule, hunk, danh tính Git, custom command, link PR;
    - ghi: tạo/xóa/đổi tên branch, tạo/xóa/push tag, pull/push một nhánh, mọi thao tác working tree và lịch sử (stage, commit, stash, cherry-pick, revert, rebase, squash/fixup, bisect, worktree, submodule, stage hunk/dòng), đặt danh tính Git;
  - `kapygit mcp` là máy chủ MCP qua stdio với cùng các lệnh làm tool (input schema, annotation đọc/ghi/mạng); danh sách lệnh, tham số CLI, tool MCP và `kapygit ai help` sinh từ một bảng chung;
  - lệnh ghi repo hoặc remote cần `--yes` / `"confirm": true`; merge, pull/push một nhánh và thao tác working tree/lịch sử đi qua `*-plan` → `*-apply`, bị từ chối nếu repo đổi sau preview; nhánh được bảo vệ không bao giờ bị ghi; không force; chỉ `tag-push` và `transfer-apply` push;
  - dùng chung cấu hình và log với TUI.
- **Bổ sung cho AI agent:**
  - lệnh `selection` (lựa chọn trong TUI) và `merge-plan --selection`;
  - `workspace-export` / `workspace-import`, `presets` / `preset-save` / `preset-load`, `keybindings` / `keybindings-set`, `identity-inherit`. Lệnh thay cả workspace cần xác nhận (effect `workspace-replace`);
  - MCP có thêm prompts (6 quy trình mẫu) và resources (`kapygit://guide`, `workspace`, `status`, `selection`, `logs`);
  - `kapygit ai guide` in hướng dẫn Markdown sinh từ bảng lệnh; `kapygit ai skill install claude-code|codex [--project]` cài hướng dẫn đó làm `SKILL.md`;
  - `kapygit mcp install` thêm Cursor, VS Code, Gemini CLI, Windsurf; `kapygit mcp status` cho biết client nào đã có kapybara-git;
  - trang Logs: phím `s` lọc được riêng các phiên AI.
- **Cài máy chủ MCP vào client:** `kapygit mcp install codex|opencode|claude-code|claude-desktop|antigravity [--project]` ghi mục `kapybara-git` vào tệp cấu hình của client. Lệnh giữ các mục khác, tạo `.bak`, và chạy lại không đổi gì; JSON có chú thích không bị sửa. `kapygit mcp config <client>` in mục đó ra.
- **TUI thấy việc AI làm:** log do tiến trình khác ghi hiện trong Activity và Logs sau khoảng 1 giây; mục của AI agent có icon `✦`, và header hiện `✦ AI · … phút trước` trong 10 phút sau lần cuối agent làm việc.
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
