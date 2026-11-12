# Chuyển Kapybara Git từ TypeScript sang Rust

Quyết định ngày 07/11/2026: viết lại toàn bộ bằng Rust, **giao diện TUI giữ nguyên như bản TypeScript**. Bản TS đã chuyển sang repo riêng [cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript), giữ nguyên lịch sử. Nó chỉ nhận sửa lỗi và là chuẩn đối chiếu cho bản Rust. Đường dẫn `src/…`, `test/…`, `scripts/…` trong tài liệu này và trong comment mã Rust trỏ tới repo đó.

## Cách đảm bảo TUI không đổi

Bộ E2E `test/tui.test.ts` điều khiển ứng dụng qua chế độ test driver (`KAPYGIT_TEST_DRIVER=1`): mỗi frame là một dòng JSON gồm `view`, `page`, `busy`, `lines` (nội dung màn hình), `selection`, `dialog`, `statusReads`… Bản Rust phát cùng giao thức, nên cùng một bộ test chạy được cho cả hai bản: trong repo TS, `KAPYGIT_TEST_ENTRY=../KapybaraGit/target/release/kapygit node scripts/test.ts test/tui.test.ts` (driver chạy thẳng file không phải JS). Bản Rust chỉ được thay bản TS khi **toàn bộ** bộ E2E đạt mà không sửa kỳ vọng của test (trừ các khác biệt được ghi rõ ở cuối tài liệu này).

Các module giao diện (`screen`, `views`, `*-view`) được port sát từng hàm để cho ra đúng từng ký tự.

## Bảng đối chiếu

| TypeScript | Rust | Trạng thái |
| --- | --- | --- |
| `git.ts` (runner, paths, status, sync, merge, connection) | `core::git::{runner,paths,status,sync,merge,connection}` | ✅ đã port |
| `i18n.ts`, `i18n-en.ts` | `core::i18n`, `i18n/en.json` | ✅ |
| — | `core::time` | ✅ |
| `store.ts` | `core::config` | ✅ |
| `cache.ts`, `profiles.ts` | `core::config::{cache,profiles}` | ✅ |
| `journal.ts` | `core::journal`, `core::text` (redact/plain/safe) | ✅ |
| `pool.ts`, `worker.ts`, `work.ts` | `core::jobs::{pool, mod}` | ✅ pool + status/clean/check/fetch/sync/prepare/merge/abort (các job còn lại theo từng module Git) |
| `git-graph.ts`, `git-branches.ts`, `git-branch-transfer.ts`, `git-tags.ts` | `core::git::{graph,refs,transfer}` | ✅ (9 test tích hợp trong `tests/git_editing.rs`) |
| `custom-commands.ts` | `core::git::custom` | ✅ |
| `git-operations.ts`, `git-inspect.ts`, `git-identity.ts`, `git-runtime.ts` | `core::git::{operations,inspect,identity,runtime}` | ✅ |
| `external-tools.ts` | `core::tools` | ✅ |
| `search.ts` | `core::search` | ✅ |
| `repo-state.ts`, `merge-preview.ts` | `core::workspace` | ✅ |
| `screen.ts` | `tui::render::screen` (golden: 163 trường hợp khớp bản TS) | ✅ |
| `terminal-render.ts` (TerminalFrame) | `tui::render::terminal` (golden: từng byte) | ✅ |
| `mouse.ts` (MouseMap) | `tui::mouse` (vùng click trả về `Hit`) | ✅ |
| `terminal-keys.ts`, `mouse.ts` (TerminalInput), readline | `tui::input` (golden: 54 chuỗi byte, so với TerminalInput + readline thật) | ✅ |
| `actions.ts`, `ui-text.ts` | `core::actions` (bảng sinh bằng `scripts/rust-oracle/rust-tables.ts` của repo TS) | ✅ |
| `navigation.ts`, `help-text.ts` | `tui::{navigation,help}` | ✅ |
| `views.ts` | `tui::views::common` (golden: 142 trường hợp, vi + en) | ✅ |
| `dialog-view.ts` | `tui::views::dialog` (golden: 48 trường hợp) | ✅ |
| `log-view.ts` | `tui::views::logs` (golden: 36 trường hợp) | ✅ |
| `graph-view.ts`, `commit-view.ts`, `inspect-view.ts`, `inspect-controller.ts`, `settings-view.ts` | `tui::views::{graph,commit,inspect,settings}` (golden: 198 trường hợp trong `pages.json`) | ✅ |
| `cli.ts`, `cli-args.ts`, `startup.ts`, `version.ts`, `bin/kapygit.js` | `kapygit` (bin): `app::{flows,keys,frame}`, `runtime`, `terminal`, `args` | ✅ |
| `test/*.test.ts` (unit, tích hợp Git) | `#[test]` trong từng crate | ⏳ theo từng module |
| `test/tui.test.ts` (E2E) | giữ ở repo TS, chạy với binary Rust qua `KAPYGIT_TEST_ENTRY` | ✅ 60/60 với binary Rust |
| `scripts/package-smoke.ts`, `acceptance.ts`, `screenshots.ts` | dùng binary Rust | ⏳ |
| `.github/workflows/*` | CI Rust trên 3 hệ điều hành + Git 2.38.2; `release.yml` build binary khi có tag `v*` | ✅; chưa phát hành bản nào |
| tách repo TS / Rust | `cmm-cmm/Kapybara-Git-Type-Stript` / repo này | ✅ |

## Tiêu chí hoàn tất

- [ ] `cargo test`, `cargo clippy --all-targets` (không cảnh báo) và `cargo fmt --check` đạt trên Linux, Windows, macOS.
- [x] Toàn bộ `test/tui.test.ts` đạt với binary Rust (60/60, Linux).
- [ ] `npm run acceptance` và ảnh `docs/` tạo lại từ binary Rust giống bản TS.
- [x] Workflow phát hành đính kèm binary Linux/macOS/Windows (bản nháp khi có tag `v*`); README có cách cài đặt.
- [x] Mã TS tách sang repo riêng; repo này chỉ còn Rust.

## Cách kiểm tra từng module giao diện

Trong repo TS (clone cạnh repo này, hoặc chỉ đường dẫn bằng `--rust <thư mục>` / `KAPYGIT_RUST_REPO`):

```bash
node scripts/rust-oracle/render-golden.ts --no-color   # screen, views, dialog, logs, terminal → crates/kapygit-tui/tests/golden/
node scripts/rust-oracle/input-golden.ts               # byte → phím → golden/input.json
node scripts/rust-oracle/rust-tables.ts                # crates/kapygit-core/src/actions/table.rs (sau đó cargo fmt)
node scripts/rust-oracle/i18n-export.ts                # gộp bản dịch TS vào i18n/en.json, giữ khóa chỉ Rust dùng
```

Rồi `cargo test` ở repo này so từng ký tự với bản Rust. Mỗi module port xong thêm trường hợp vào `render-golden.ts` trước khi đánh dấu ✅.

## Bước tiếp theo

1. ~~`tui::input`~~ (xong).
2. ~~`tui::render::terminal`~~ (xong; RenderQueue được thay bằng vòng lặp sự kiện của binary).
3. Các view còn lại: ~~`dialog-view.ts`~~, `settings-view.ts`, ~~`log-view.ts`~~, `graph-view.ts`, `commit-view.ts`, `inspect-view.ts` (+ golden).
4. Các module Git còn lại: graph, branches, transfer, tags, operations, inspect, identity, runtime, tools; job tương ứng.
5. Binary `kapygit`: vòng lặp sự kiện, trạng thái app (port `cli.ts` theo từng hàm `*Keys`), chế độ test driver JSON frame; chạy `test/tui.test.ts` với `KAPYGIT_TEST_ENTRY`.

## Hiệu năng: thay đổi cách xử lý bên trong (giao diện giữ nguyên)

Số đo hiện tại (bản TS, 501 branch): đọc trạng thái 1 repo 10,9 ms = 4 tiến trình `git` (~2,6 ms mỗi tiến trình tạo); 40 repo × 4 = 160 tiến trình mỗi lần làm mới; làm mới tự động mỗi 15 s cho mọi repo dù không có gì đổi. Bản Rust đổi cách xử lý theo thứ tự rủi ro tăng dần:

1. **Bớt tiến trình khi đọc** (✅ theo cách khác: cache có chữ ký file, xem [improvements.md](improvements.md); làm mới định kỳ còn 1 tiến trình mỗi repo khi không có gì đổi). Đọc `remote.*`, thư mục Git chung và dấu hiệu operation (`MERGE_HEAD`, `rebase-merge`…) trực tiếp từ file trong `.git` thay vì `git remote` và `git rev-parse`; status còn 2 tiến trình (`status --porcelain=v2` và `for-each-ref`).
2. **Theo dõi file thay cho làm mới định kỳ.** Crate `notify` (inotify / FSEvents / ReadDirectoryChangesW) theo dõi `HEAD`, `index`, `refs/`, `packed-refs`, `FETCH_HEAD` của từng repo; chỉ đọc lại repo vừa đổi, gộp sự kiện trong ~100 ms. Khi không có thay đổi, CPU gần như 0; vẫn giữ lần làm mới định kỳ thưa (dự phòng khi hệ thống không hỗ trợ theo dõi, ví dụ ổ mạng).
3. **Đọc Git ngay trong tiến trình cho các lệnh chỉ đọc nóng** (status, danh sách ref, ahead/behind, log cho graph) bằng `gix` (gitoxide), sau cờ bật/tắt. Mọi thao tác ghi (sync `update-ref`, merge, push, fetch, stash, rebase…) vẫn chạy bằng `git` để giữ đúng hook, credential helper, `includeIf` và các lớp bảo vệ. Test so sánh kết quả `gix` với `git` trên các fixture (rename, conflict, worktree, submodule, sparse, ignore) trước khi bật mặc định; khác biệt → tự quay về `git`.
4. **Luồng đọc theo số nhân CPU, luồng ghi riêng.** Đọc chạy song song tối đa bằng số nhân; ghi vẫn tuần tự theo repo/thư mục Git chung như hiện tại.
5. **Kiểm tra kết nối theo máy chủ.** Gộp `ls-remote` cho các remote cùng host trong một lần kiểm tra; kết quả được cache theo phiên.

Ước tính (sẽ đo lại bằng benchmark khi xong từng bước): status 1 repo ~11 ms → 3–5 ms (bước 1) → dưới 2 ms (bước 3); làm mới 40 repo chỉ khi có thay đổi thay vì 160 tiến trình mỗi 15 s; khởi động ~90 ms → dưới 10 ms; bộ nhớ ~110 MB → 15–30 MB.

## Khác biệt có chủ đích

Từ khi bản TypeScript được giao cho nhóm khác (11/2026), bản Rust là nơi phát triển chính. Các khác biệt dưới đây có chủ đích; dữ liệu golden của các trường hợp liên quan được ghi lại từ output Rust (`KAPYGIT_BLESS=<file> cargo test -p kapygit-tui --test golden_views`). Các test E2E của bản TS còn giả định hành vi cũ, nên 4 test sau trượt là đúng; hành vi mới có test riêng bên Rust.

| Khác biệt | Lý do | Test bên Rust | Test E2E TS trượt |
| --- | --- | --- | --- |
| Không tự chọn nhánh mà nhánh đích đã chứa (cả lần đầu, nhánh mới và trong Merge all); nhánh đó hiện mờ `✓ đã có trong đích`, xếp cuối | Tránh lập kế hoạch hàng trăm merge rỗng | `workspace::update_branch_picks`, `tests/status_cache.rs`, `crates/kapygit/tests/driver.rs` | `a new branch tracking a remote is selected only with auto-select new…` (2 subtest), `Merge all checks every repo before syncing any…` |
| Thứ tự nhánh tự nhiên (`b2` trước `b10`), nhánh có commit mới lên đầu | Dễ đọc | `text::natural_cmp`, `driver.rs` | — |
| Danh sách repo một dòng khi dài hơn khung | Thấy 13 thay vì 6 repo ở 30 dòng | golden `repositoryRows` | — |
| Activity gộp các dòng "remote online" liên tiếp | Không bị 40 dòng kết nối lấp | — | — |
| Footer tối đa 2 dòng, `?` → "tất cả phím" | Gọn, ổn định | — | — |
| Ngày tương đối trong Git graph (7 ngày gần nhất) | Dễ đọc | golden graph (đồng hồ cố định) | — |
| Dòng trạng thái ghi "đọc lúc …" hoặc "cache" | Biết dữ liệu mới tới đâu | — | — |
| Số worker mặc định theo CPU (2–4) | Nhanh hơn trên máy nhiều nhân | `Config::workers` | — |
| Bộ icon `unicode` mặc định: icon trên tab, tiêu đề panel, hàng repo/nhánh, log, job, toggle và dialog; góc panel bo tròn; tab không đang chọn thu gọn còn icon khi hẹp. Bộ `classic` giữ đúng giao diện cũ và là mặc định của test driver | Giao diện trực quan hơn | `render::icons` (độ rộng 1 ô cho mọi bộ), `driver.rs` (bộ unicode và đổi bộ trong Settings); golden chạy với `classic` | — |
| Settings có thêm dòng **Bộ icon**; gợi ý số worker ghi "mặc định theo CPU (2–4)" | Đi kèm bộ icon và số worker theo CPU | golden `settings` | — |
| Theo dõi thư mục `.git` (notify) | Cập nhật ngay, không tốn tài nguyên khi rảnh | `watch.rs` | — (tắt trong test driver) |
| Bộ icon có trang trí: nhánh đã có trong đích đứng dưới dòng phân cách `── ✓ N nhánh đã có trong dev ──`; số file thay đổi trên dòng repo ẩn khi bằng 0; màn hình trống có gợi ý dùng với AI | Đọc nhanh hơn khi repo có nhiều nhánh đã merge | `driver.rs` (`the_unicode_icon_set_draws_boxes_tabs_and_states`); bộ `classic` không đổi | — |
| Panic trong một tác vụ, frame hoặc phím chỉ dừng việc đó: TUI báo lỗi và vẫn chạy; panic không bắt được thì trả terminal về bình thường; mọi panic ghi vào `crash.log` cạnh log | Ổn định | `crash::tests`, `driver.rs` (`a_task_that_panics_is_reported_and_the_tui_keeps_working`), `tests/agent.rs` (`a_command_that_panics_fails_alone`) | — |
| Lệnh `kapygit ai …` (JSON) và `kapygit mcp` (máy chủ MCP) cho mọi chức năng; log của tiến trình khác hiện trong TUI đang chạy, việc AI làm có icon `✦` trong Activity/Logs và dấu `✦ AI` trên header | Cho AI agent dùng chương trình mà người dùng vẫn thấy rõ nó làm gì | `tests/agent.rs`, `driver.rs` (`what_an_ai_agent_does_shows_up_in_the_running_tui`), `journal::tests` | — |
| Ô chọn của bộ icon có trang trí là `[■]`/`[ ]`/`[−]`, không nền màu (trước là `[✓]` cạnh dấu `✓` của repo sạch) | Không lặp ký hiệu, nhẹ mắt | `render::icons` (dấu trong ô khác dấu repo sạch), `driver.rs`; bộ `classic` không đổi | — |
| Hộp thoại Thêm repo / Quét thư mục duyệt thư mục: mở sẵn thư mục cạnh repo đang chọn, liệt kê thư mục con (đánh dấu repo Git), ↑↓/Tab/→/Enter và chuột; ô nhập là một khung bo góc đổi màu theo focus; đường dẫn sai báo "Không tìm thấy thư mục" / "Không phải repository Git" | Bản TS chỉ có ô nhập trống | `core::folders::tests`, `driver.rs` (`adding_a_repository_browses_folders_with_keys_and_mouse`); golden `dialog` (bộ `classic`) không đổi | — |
| Pull fast-forward chạy ngay, không qua màn hình xác nhận; đã mới nhất thì chỉ báo lại. Nhánh phân kỳ mở menu Rebase / Merge / Hủy (thao tác mới `merge {sha, from}`, có preview + xác nhận) thay vì chỉ báo lỗi. `transfer_plan` của AI trả thêm `ahead`/`behind`; plan phân kỳ không apply được | Bản TS bắt xác nhận cả khi fast-forward, vốn không mất dữ liệu | `git_editing.rs` (`a_diverged_pull_is_reported_and_merges_or_rebases_only_through_an_operation`), `driver.rs` (`pull_fast_forwards_at_once_and_asks_only_when_the_branch_diverged`) | — |
| **Pull all** (`u` ở Workspace cho các repo đã chọn hoặc repo hiện tại, `Y` ở Branch; lệnh AI `pull_all`): fetch mọi remote, fast-forward mọi nhánh chậm hơn upstream, tạo nhánh local cho nhánh chỉ có trên remote. Nhánh không di chuyển được (phân kỳ, ở worktree khác, nhánh đang checkout có thay đổi, có ở nhiều remote) bị bỏ qua kèm lý do thay vì dừng cả lượt; cuối lượt hiện bảng tổng kết. Footer Workspace và cột branch có thêm nút "Pull all" | Bản TS chỉ có Fetch repo, dừng ở nhánh phân kỳ đầu tiên | `git_flows.rs` (`pull_all_skips_what_cannot_move_and_still_updates_and_creates_the_rest`), `actions::tests`, `driver.rs` (`pull_all_reports_updated_created_and_skipped_branches`), `tests/agent.rs`; golden `footerActions` (4 case) ghi lại | — |
| Bảng chi tiết Stash/Tag (bộ icon có trang trí): bố cục thẻ có màu (tên, trường canh cột, LỊCH SỬ HEAD, REMOTE từng remote, FILE đã theo dõi/mới, phím tắt tự xuống dòng); bảng xem trước tô màu diff và dòng commit. Core trả thêm `StashInfo` cho mỗi stash | Bản TS và bản trước chỉ có dòng chữ một màu | `views::inspect::tests`, `driver.rs` (`the_tags_page_shows_versions_head_and_remotes_and_deletes_remote_tags`); golden `inspect` (bộ `classic`) không đổi | — |
| Stash, Tag và Logs có thanh chọn repo như Branch (`[` / `]`, `e`, click; Logs dùng `r` và có vị trí "TẤT CẢ REPO"); đổi repo ở Stash/Tag cũng đổi repo đang chọn ở Workspace | Đổi repo không phải quay về Workspace | `driver.rs` (`stash_tag_and_logs_switch_repositories_like_branch`); golden Branch (`render_repo_switcher`) không đổi | — |
| Lệnh AI/MCP cho các tính năng mới: `pull` (fast-forward một lệnh, phân kỳ thì trả ahead/behind), `commit_suggest`, `commit_push_plan`/`commit_push_apply` (logic Commit & Push nằm trong core `git::commit_push`, TUI dùng chung), `tag_changes` | Mọi tính năng TUI có lệnh cho agent, theo cùng quy tắc plan/apply | `tests/agent.rs` (`pull_fast_forwards_and_reports_a_divergence_without_touching_it`, `commit_suggestions_and_commit_and_push_behind_one_plan`) | — |
| Màn hình Tag: sắp theo phiên bản, loại A/L, ngày, tag nằm trong lịch sử HEAD và tag gần HEAD nhất (`git describe`), tình trạng trên từng remote đọc ở nền (`ls-remote --tags`), dòng tóm tắt; `n` tag mới ở HEAD, `b` branch từ tag, `X` xóa tag trên remote (`--force-with-lease`, xác nhận). Lệnh AI `tag_remote_status`, `tag_delete_remote` | Bản TS chỉ liệt kê tag local | `inspect::tests` (thứ tự phiên bản), `git_editing.rs` (`the_tags_page_knows_head_history_and_the_remotes`), `driver.rs` (`the_tags_page_shows_versions_head_and_remotes_and_deletes_remote_tags`); golden `inspect` (bộ `classic`) không đổi | — |
| Thanh thẻ: `1` Workspace, `2` Branch, `3` **Stash** (mới), `4` **Tag** (mới, trang Tags thành thẻ chính), `5` Logs, `6` Settings. Thẻ Workers bỏ khỏi nhóm thẻ chính vì worker do ứng dụng tự điều phối: Settings hiện thẳng thẻ của từng worker và bảng job (như màn hình Workers cũ) dưới danh sách cài đặt, không có trang con; `w` ở Workspace mở Settings. Thẻ Stash là trang chính (Esc không rời thẻ): danh sách stash ghi message, nhánh lúc lưu và số file; lưu stash có các chế độ tất cả / giữ phần đã stage / chỉ phần đã stage / các file đã chọn, tên gợi ý `WIP nhánh: file…`; apply/pop báo trước file có thể xung đột; `b` tạo branch từ stash | Stash và worker dễ tìm hơn, thẻ chính chỉ còn nội dung người dùng làm việc | golden `header` (12 case) ghi lại; `git_editing.rs` (`stash_modes_suggest_conflicts_and_branch_off`), `driver.rs` (`the_stash_tab_and_workers_in_settings`), `actions::tests` | — |
| Commit thông minh: ô message điền tiền tố từ tên nhánh (ticket hoặc loại), `↑↓` gọi lại message gần đây, đếm độ dài tiêu đề (72); menu Commit / Commit & Push / Amend; chưa stage gì thì "Stage tất cả rồi …" (`git add -A`, preview liệt kê file). Commit & Push dùng một xác nhận, lập lại push cho commit mới và từ chối nếu đích đổi. Amend bị từ chối khi commit cuối đã lên upstream. Thao tác `commit` có thêm `all`, `amend` | Bản TS chỉ có ô nhập message và commit phần staged | `operations::tests` (`commit_prefix`), `git_editing.rs` (`commit_can_stage_everything_first_and_amends_only_what_is_not_pushed`), `driver.rs` (`commit_and_push_runs_behind_one_confirmation`) | — |
| Thông tin stage (bộ icon có trang trí): working tree chia nhóm Xung đột / Đã stage / Một phần đã stage / Chưa stage / File mới, có số dòng `+/−` từng file (`git diff --numstat`, `--cached`) và dòng tóm tắt; danh sách sắp theo nhóm. `RepoStatus.changes` đếm staged / chưa stage / mới / xung đột từ cùng lần đọc `status --porcelain=v2`; Workspace ghi `2 staged · 1 chưa stage · 1 mới`. Inspect AI có thêm `change` cho mỗi file | Bản TS chỉ có mã `XY` và tên file | `inspect::tests`, `git_editing.rs` (`working_items_group_files_and_count_the_lines_of_each_side`), `status::tests`, `driver.rs` (`the_working_tree_groups_files_and_counts_lines_with_icons`); golden `inspect` (bộ `classic`) không đổi | — |
| Branch, Settings và các trang xem (Working tree, Stash, Tags…) mở ngay với dữ liệu lần trước hoặc khung "Đang đọc dữ liệu Git…", rồi điền khi worker xong; việc đọc này không giữ khóa busy nên `2`/`5` và các phím khác không bị bỏ qua. Danh tính Git đọc bằng một lệnh `git config` | Bản TS chờ Git rồi mới đổi màn hình; mỗi tiến trình Git tốn 40–80 ms trên Windows, Settings mất khoảng 1 s. Mục tiêu phản hồi dưới 150 ms, xem [performance.md](performance.md) | `driver.rs` (`keys_open_their_screen_within_the_latency_budget`), `identity::tests` | — |
| Windows: bật `ENABLE_VIRTUAL_TERMINAL_INPUT`, tắt QuickEdit khi chạy, khôi phục khi thoát / mở chương trình ngoài / panic | Không có cờ này console Windows không gửi chuột và phím đặc biệt | Kiểm tra tay trên terminal thật (test driver dùng pipe) | — |
| Phím Branch thống nhất với Workspace: Pull `f` → `p`, Push `I` → `P`, Pull all `Y` → `u`. Các phím bị chiếm được dời: push tag `p` → `K`, mở trang tạo pull request `P` → `B`, đánh dấu ref A `u` → `m`. Bảng tìm lệnh mở bằng Ctrl+P hoặc `.`; `,` và `.` không còn nhận làm phím tùy chỉnh | Cùng một việc dùng cùng một phím ở mọi trang; VS Code, Cursor và Windsurf chiếm Ctrl+P trong terminal tích hợp | golden `footerActions` (6 trường hợp ghi lại), `actions::tests`, `crates/kapygit/tests/driver.rs` | — |
