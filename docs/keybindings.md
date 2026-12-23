# Kapybara Git · phím tắt

Phím mặc định của từng action, giống bảng `crates/kapygit-core/src/actions/table.rs` (sinh từ bản TypeScript bằng `scripts/rust-oracle/rust-tables.ts`). Đổi phím trong Settings → `K` hoặc mục `keybindings` của cấu hình. Phím trong từng cột có thể khác nhau; Ctrl+P hoặc `.` tìm lệnh theo màn hình hiện tại. Các tab 1–6 (Workspace, Branch, Stash, Tag, Logs, Settings), `,` (Settings), Esc, Ctrl+P, `.`, `?` và q được giữ cố định, không đổi được.

Cùng một việc dùng cùng một phím ở mọi trang: Pull `p`, Push `P`, Pull all `u` ở cả Workspace và Branch. Ứng dụng không dùng phím F, tổ hợp Alt hay Ctrl nào ngoài Ctrl+C (thoát), Ctrl+P (tìm lệnh) và Ctrl+U / Ctrl+W khi nhập chữ, để tránh phím mà terminal hoặc IDE giữ lại (F1, F10, F11, Alt+Enter, Ctrl+Shift+…).

| Action ID | Phím mặc định | Thao tác | Ngữ cảnh |
| --- | --- | --- | --- |
| `page.workspace` | `1` | Workspace | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `page.graph` | `2` | Branch | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `page.stash` | `3` | Stash | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `page.tags` | `4` | Tag | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `page.logs` | `5` | Logs | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `page.settings` | `6` | Settings | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `branch.create` | `b` | Thêm branch local | graph |
| `branch.delete` | `x` | Xóa branch local | graph |
| `branch.rename` | `R` | Đổi tên branch local | graph |
| `branch.info` | `i` | Upstream / worktree | graph |
| `branch.checkout` | `Space` | Checkout branch | graph |
| `branch.commit` | `C` | Commit / Stage HEAD | graph |
| `branch.pull` | `p` | Pull branch | graph |
| `branch.pullAll` | `u` | Pull all | graph |
| `branch.push` | `P` | Push branch | graph |
| `tag.create` | `c` | Tạo tag | graph |
| `tag.delete` | `d` | Xóa tag local | graph |
| `tag.push` | `K` | Push tag | graph |
| `tag.info` | `t` | Chi tiết tag | graph |
| `tags.list` | `T` | Danh sách tag | graph, workspace |
| `compare.mark` | `m` | Đánh dấu ref A | graph |
| `compare.open` | `o` | So sánh A → B | graph |
| `history.path` | `F` | Lịch sử theo file | graph |
| `history.workflow` | `M` | Merge / rebase / checkout | graph |
| `history.copy` | `y` | Sao chép SHA/tên branch | graph |
| `history.pr` | `B` | Mở trang Pull Request | graph |
| `diff.word` | `v` | Word diff / unified diff | commit |
| `diff.external` | `E` | Mở difftool | commit |
| `graph.next` | `n` | Kết quả tìm tiếp theo | graph, commit |
| `graph.previous` | `N` | Kết quả tìm trước | graph, commit |
| `graph.all` | `a` | Tất cả branch | graph |
| `graph.mode` | `v` | Đổi loại L/R/tất cả | graph |
| `graph.search` | `/` | Tìm trong cột | graph |
| `app.diagnostics` | `D` | Chẩn đoán phiên | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `app.custom` | `:` | Custom command (read-only) | workspace, graph |
| `settings.export` | `x` | Xuất workspace | settings |
| `settings.import` | `I` | Nhập workspace | settings |
| `settings.savePreset` | `s` | Lưu preset | settings |
| `settings.loadPreset` | `l` | Mở preset | settings |
| `settings.keys` | `K` | Cấu hình phím | settings |
| `settings.refresh` | `v` | Làm mới / auto-fetch | settings |
| `settings.workers` | `w` | Số worker 1–4 | settings |
| `settings.target` | `t` | Đích merge mặc định | settings |
| `settings.repoTarget` | `b` | Đích merge repo | settings |
| `settings.protected` | `p` | Nhánh được bảo vệ | settings |
| `settings.cache` | `c` | Bật/tắt cache | settings |
| `settings.mouse` | `m` | Bật/tắt chuột TUI | settings |
| `settings.askPush` | `a` | Hỏi push sau Merge all | settings |
| `settings.language` | `n` | Ngôn ngữ / Language | settings |
| `settings.update` | `U` | Kiểm tra bản mới / cập nhật | settings |
| `settings.identity` | `d` | Danh tính Git | settings |
| `tools.diff` | `Enter` | Xem chi tiết / mở repo | working, conflicts, stash, reflog, worktrees, submodules, tags |
| `tools.stage` | `s` | Stage file | working, conflicts |
| `tools.unstage` | `u` | Unstage file | working, conflicts |
| `tools.hunk` | `h` | Chọn hunk/dòng | working |
| `tools.commit` | `c` | Commit / Commit & Push | working |
| `tools.saveStash` | `S` | Lưu stash | working |
| `tools.index` | `v` | Index / worktree | working |
| `tools.conflicts` | `f` | Xung đột | working |
| `tools.editor` | `e` | Mở editor | working, conflicts |
| `tools.workflow` | `m` | Tiếp tục/hủy | working, conflicts |
| `tools.stashApply` | `a` | Áp dụng stash | stash |
| `tools.stashPop` | `p` | Áp dụng rồi xóa stash | stash |
| `tools.stashDrop` | `d` | Xóa stash | stash |
| `tools.stashQuick` | `s` | Stash nhanh | stash |
| `tools.stashNew` | `n` | Lưu stash | stash |
| `tools.stashBranch` | `b` | Tạo branch từ stash | stash |
| `tools.stashRename` | `R` | Đổi tên stash | stash |
| `tools.discard` | `d` | Bỏ thay đổi (cất vào stash) | working |
| `tools.ignore` | `i` | Ignore file chưa theo dõi | working |
| `tools.ours` | `o` | Giữ bản ours | conflicts |
| `tools.theirs` | `t` | Giữ bản theirs | conflicts |
| `tools.recover` | `b` | Tạo branch phục hồi | reflog |
| `tools.worktreeAdd` | `n` | Thêm worktree | worktrees |
| `tools.worktreeRemove` | `d` | Xóa worktree | worktrees |
| `tools.submoduleUpdate` | `u` | Cập nhật submodule | submodules |
| `tools.tagDelete` | `d` | Xóa tag local | tags |
| `tools.tagPush` | `p` | Push tag | tags |
| `tools.tagNew` | `n` | Tag mới ở HEAD | tags |
| `tools.tagChanges` | `c` | Thay đổi từ tag trước | tags |
| `tools.tagBranch` | `b` | Tạo branch từ tag | tags |
| `tools.tagDeleteRemote` | `X` | Xóa tag trên remote | tags |
| `tools.search` | `/` | Tìm trong danh sách | working, conflicts, stash, reflog, worktrees, submodules, tags |
| `tools.select` | `Space` | Chọn/bỏ file | working, conflicts |
| `worktree.open` | `z` | Working tree (đang merge: danh sách xung đột, hết xung đột thì hỏi hoàn tất) | workspace, graph |
| `workspace.commit` | `K` | Commit nhanh | workspace |
| `workspace.stash` | `Z` | Stash nhanh | workspace |
| `stash.open` | `S` | Stash | workspace, graph |
| `reflog.open` | `G` | Reflog / phục hồi | workspace, graph |
| `worktrees.open` | `W` | Worktrees | workspace, graph |
| `submodules.open` | `U` | Submodules | workspace, graph |
| `repo.overview` | `Enter` | Repo overview | workspace |
| `repo.menu` | `o` | Menu repo | workspace |
| `repo.merge` | `m` | Merge repo | workspace |
| `repo.mergeChecked` | `b` | Merge các repo đã chọn | workspace |
| `repo.mergeAll` | `B` | Merge tất cả | workspace |
| `repo.fetchAll` | `F` | Fetch all | workspace |
| `repo.sync` | `f` | Fetch repo | workspace |
| `repo.pullAll` | `u` | Pull all | workspace |
| `repo.pull` | `p` | Pull branch | workspace |
| `repo.push` | `P` | Push branch | workspace |
| `repo.add` | `a` | Thêm repo | workspace |
| `repo.search` | `/` | Tìm repo | workspace |
| `repo.scan` | `s` | Quét thư mục repo | workspace |
| `repo.attention` | `n` | Repo cần chú ý tiếp theo | workspace |
| `repo.attentionPrevious` | `N` | Repo cần chú ý trước đó | workspace |
| `repo.filter` | `V` | Lọc repo theo trạng thái | workspace |
| `repo.info` | `i` | Thông tin repo | workspace |
| `repo.edit` | `e` | Tên, ghi chú và nhóm repo | workspace |
| `repo.rename` | `E` | Đổi tên hiển thị | workspace, graph |
| `repo.target` | `t` | Đích merge repo | workspace |
| `repo.remove` | `x` | Bỏ repo khỏi danh sách | workspace |
| `repo.abort` | `A` | Hủy merge đang chờ | workspace |
| `repo.connection` | `c` | Kiểm tra kết nối repo | workspace |
| `repo.connections` | `C` | Kiểm tra mọi repo | workspace |
| `repo.graph` | `g` | Mở Branch | workspace |
| `repo.openFolder` | `O` | Mở thư mục repo | workspace, graph |
| `repo.choose` | `e` | Chọn repo từ Workspace | graph |
| `repo.previous` | `[` | Repo trước | graph |
| `repo.next` | `]` | Repo sau | graph |
| `repo.logs` | `L` | Log repo hiện tại | workspace |
| `repo.allLogs` | `l` | Tất cả log | workspace |
| `repo.workers` | `w` | Worker và hàng đợi | workspace |
| `worker.details` | `Enter` | Chi tiết tác vụ | workers |
| `logs.details` | `Enter` | Chi tiết log | logs |
| `logs.repo` | `r` | Đổi phạm vi repo | logs |
| `logs.level` | `v` | Đổi mức log | logs |
| `logs.errors` | `e` | Chỉ lỗi / mọi mức | logs |
| `logs.session` | `s` | Phiên hiện tại / tất cả | logs |
| `logs.live` | `f` | Live / tạm dừng | logs |
| `logs.search` | `/` | Tìm log | logs |
| `logs.storage` | `p` | Thông tin lưu log | logs |
| `diff.open` | `Enter` | Mở diff của file | commit |
| `diff.search` | `/` | Tìm file/nội dung diff | commit |
| `diff.info` | `i` | Chi tiết commit | commit |
| `view.refresh` | `r` | Tải lại | workspace, graph, commit, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `app.commands` | `Ctrl+P` hoặc `.` | Tìm lệnh | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `app.help` | `?` | Trợ giúp | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `app.back` | `Esc` | Quay lại trong màn hình | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
| `app.quit` | `q` | Thoát | workspace, graph, commit, settings, logs, workers, tools, working, conflicts, stash, reflog, worktrees, submodules, tags |
