# So sánh chức năng với lazygit

**Tiếng Việt** · [README](../README.md) · [Hướng dẫn](usage.md) · [Phím tắt](keybindings.md)

Bảng dưới so các chức năng trong một repo của Kapybara Git với [lazygit](https://github.com/jesseduffield/lazygit), theo danh sách phím của lazygit trên nhánh `master` (`docs/keybindings/Keybindings_en.md`, đọc ngày 13/12/2026). Kapybara Git làm việc với nhiều repo cùng lúc (Sync, Pull all, Merge all, dự báo xung đột, AI/MCP), nên bảng chỉ so phần lazygit làm mạnh: thao tác trong một repo.

Ký hiệu: ✓ có, **mới** là chức năng thêm ở bản chưa phát hành (xem [CHANGELOG](../CHANGELOG.md)), ✗ không có, ⊘ không làm có chủ đích.

## Đã có từ trước

| Chức năng | lazygit | Kapybara Git |
| --- | --- | --- |
| Stage/unstage file, chọn nhiều file | ✓ | ✓ `Space`, `s`, `u` |
| Stage từng hunk, từng dải dòng | ✓ | ✓ `h` |
| Commit, amend, commit rồi push | ✓ | ✓ `c` (amend bị từ chối khi commit đã lên upstream) |
| Stash: lưu (tất cả / giữ index / chỉ staged / file chọn), apply, pop, drop, tạo branch từ stash | ✓ | ✓ |
| Cherry-pick, revert, rebase lên commit, squash, fixup | ✓ | ✓ `M` (chỉ lịch sử tuyến tính) |
| Tiếp tục / bỏ qua / hủy rebase, cherry-pick, revert, merge | ✓ | ✓ `m` |
| Bisect | ✓ | ✓ |
| Tạo/xóa/đổi tên branch, tạo branch từ commit, tag hoặc reflog | ✓ | ✓ |
| Tag: tạo, xóa, push, xóa trên remote | ✓ | ✓ |
| Reflog và phục hồi | ✓ | ✓ `G` |
| Worktree thêm/xóa, submodule cập nhật | ✓ | ✓ |
| So sánh hai ref, lịch sử theo file, word diff, difftool | ✓ | ✓ |
| Sao chép SHA, mở trang tạo pull request | ✓ | ✓ `y`, `B` |
| Custom command | ✓ (chạy lệnh bất kỳ) | ✓ chỉ lệnh đọc đã kiểm tra |

## Thêm trong đợt này

| Chức năng | lazygit | Kapybara Git |
| --- | --- | --- |
| Checkout branch local hoặc nhánh remote (tạo branch theo dõi) | `Space` | **mới** `Space` ở cột BRANCHES, hoặc `M` |
| Merge branch đang chọn vào branch hiện tại | `M` | **mới** `M` ở cột BRANCHES |
| Rebase branch hiện tại lên branch đang chọn | `r` | **mới** `M` ở cột BRANCHES |
| Đặt / bỏ upstream | `u` | **mới** `M` ở cột BRANCHES |
| Reword commit (giữ phần thân message) | `r` | **mới** `M` ở cột commit |
| Drop commit | `d` | **mới** `M` ở cột commit |
| Đổi chỗ commit lên/xuống | `Ctrl+K` / `Ctrl+J` | **mới** `M` ở cột commit |
| Reset soft / mixed về commit | `g` | **mới** `M` ở cột commit (không có hard) |
| Bỏ thay đổi của file | `d` | **mới** `d`, thay đổi được cất vào stash nên lấy lại được |
| Ignore file / exclude file | `i` | **mới** `i` |
| Giải xung đột bằng bản ours/theirs cả file | trong panel merge | **mới** `o` / `t` ở danh sách xung đột |
| Đổi tên stash | `r` | **mới** `R` ở trang Stash |

Mọi thao tác mới có preview và xác nhận, kiểm tra lại trạng thái Git ngay trước khi ghi, và có lệnh AI tương ứng qua `operation_plan`/`operation_apply` (`checkout`, `set_upstream`, `reword`, `drop`, `move_up`, `move_down`, `reset`, `discard`, `ignore`, `resolve`, `stash_rename`). Các thao tác viết lại lịch sử từ chối commit đã có trên upstream.

## Chưa có hoặc không làm

| Chức năng của lazygit | Kapybara Git | Lý do |
| --- | --- | --- |
| Undo/redo toàn cục `z`/`Z` dựa trên reflog | ✗ | Reflog (`G`) và stash của thao tác bỏ thay đổi đã cho cách lấy lại; undo tự động dễ đảo nhầm thao tác khác |
| Reset hard, nuke working tree, force push | ⊘ | Mô hình an toàn: không xóa dữ liệu chưa lưu, không force |
| Commit bỏ qua hook (`w`) | ⊘ | Hook của dự án luôn chạy |
| Custom patch (chọn dòng từ commit cũ để tách/đưa sang commit khác) | ✗ | Cần màn hình riêng; dự kiến sau |
| Sửa hunk bằng editor, chọn "cả hai" khi giải xung đột | ✗ | Dùng `e` mở editor cho file |
| Rebase tương tác nhiều commit một lúc, lịch sử có merge commit | ✗ | Các thao tác hiện tại chỉ nhận lịch sử tuyến tính |
| Fixup commit + autosquash, sửa tác giả commit, tạo commit rỗng | ✗ | Chưa ưu tiên |
| Thêm/xóa remote, xóa branch trên remote | ✗ | Chưa ưu tiên |
| Checkout commit thành detached HEAD | ⊘ | Detached HEAD là chế độ chỉ đọc trong Kapybara Git |
| Git flow, chế độ màn hình, đổi giao diện panel | ✗ | Ngoài phạm vi |
