# Kapybara Git · Hướng dẫn sử dụng

**Tiếng Việt** · [README](../README.md) · [Phím tắt](keybindings.md)

Hướng dẫn cho bản 2.x (Rust). Ảnh trong `screenshots/` được chụp từ TUI thật với các repo mẫu local (`scripts/screenshots/all.sh`); vài ảnh chụp trước đợt đổi giao diện tháng 11 nên có thể khác chi tiết nhỏ. Khác biệt so với bản 1.x nằm ở [differences.md](differences.md).

## Ngôn ngữ / Language

Giao diện hỗ trợ **tiếng Việt** và **English**. Chọn trong Settings (`6` → `n`) và ứng dụng ghi nhớ lựa chọn; chỉ cho một lần chạy thì dùng `kapygit --lang en` hoặc biến `KAPYGIT_LANG=en` (hai cách này được ưu tiên hơn giá trị đã lưu). Log đã ghi trước đó giữ nguyên ngôn ngữ lúc ghi.

The interface is available in **Vietnamese** and **English**. Pick it in Settings (`6` → `n`) to save it, or use `--lang en` / `KAPYGIT_LANG=en` for a single run.

## Thao tác

| Phím | Chức năng |
| --- | --- |
| `1`–`6` | Chuyển nhanh Workspace / Branch / Stash / Tag / Logs / Settings |
| `,` | Mở Settings |
| `/` | Tìm repo trực tiếp: con trỏ nhảy theo từng ký tự (không phân biệt dấu, tìm cả đường dẫn/ghi chú), ↑↓ chuyển kết quả, Enter giữ, Esc quay về repo ban đầu |
| `n`, `N` | Nhảy tới repo cần chú ý kế tiếp / trước đó: có thay đổi, ahead/behind, đang merge/rebase, lỗi đọc hoặc remote offline |
| `V` | Lọc danh sách repo: tất cả → cần chú ý → có thay đổi → lỗi/offline → từng **nhóm** (theo tên); điều hướng chỉ đi trong danh sách đã lọc; bộ lọc được nhớ cho lần mở sau |
| `Ctrl+P` (lần sau) | Tối đa 5 lệnh vừa chạy hiện đầu danh sách với dấu `↺` |
| `Ctrl+P` + gõ tên repo | Dòng `repo` ở cuối danh sách nhảy tới repo đó (Workspace) hoặc chuyển Branch sang repo đó |
| `Ctrl+P` hoặc `.` | Tìm lệnh theo ngữ cảnh; gõ tên, dùng ↑↓ và Enter; hiển thị lý do thao tác bị chặn. Dùng `.` trong terminal tích hợp của VS Code, Cursor hay Windsurf: các IDE này giữ Ctrl+P cho Quick Open |
| `Enter` | Từ danh sách repo sang Repo overview; Enter tiếp xem chi tiết repo. Ở danh sách branch nguồn, mở thông tin branch |
| `o` | Mở menu thao tác cho repo đang chọn |
| `Tab`, `Shift+Tab`, `←`, `→` | Tab lần lượt Repo → Overview → Branch; Shift+Tab ngược lại. ← chọn repo, → chọn branch |
| `↑`, `↓`, `j`, `k` | Di chuyển |
| `Space` | Chọn/bỏ repo cho batch hoặc nhánh nguồn |
| `v` | Chọn/bỏ tất cả trong cột đang mở |
| `a` | Thêm repo: gõ đường dẫn (hỗ trợ `~/...`) hoặc duyệt thư mục ngay trong hộp thoại, xem [Duyệt thư mục](#duyệt-thư-mục) |
| `s` | Quét thư mục, tối đa 2 cấp, không đi theo symlink; chọn thư mục bằng cùng trình duyệt |
| `f` | Fetch và đồng bộ tất cả nhánh của repo đang chọn |
| `p`, `P` | Pull fast-forward / Push một branch: danh sách branch dùng dòng đang chọn; danh sách repo/overview dùng HEAD. Pull fast-forward chạy ngay không cần xác nhận; nhánh phân kỳ mở menu Rebase / Merge / Hủy (mỗi lựa chọn có preview). Push có preview và xác nhận, chọn remote trước |
| `F` | Fetch tất cả remote của mọi repo, giữ nguyên nhánh local và working tree |
| `u` | **Pull all** cho các repo đã chọn (chưa chọn repo nào thì dùng repo hiện tại): fetch mọi remote, fast-forward mọi nhánh local chậm hơn upstream, tạo nhánh local cho nhánh chỉ có trên remote. Nhánh phân kỳ, đang ở worktree khác, nhánh đang checkout có thay đổi hoặc có ở nhiều remote được bỏ qua kèm lý do; các nhánh khác vẫn được cập nhật. Cuối lượt hiện bảng tổng kết. Không cần xác nhận vì chỉ fast-forward và tạo nhánh mới |
| `m` | Chọn nhánh đích, tự sync repo hiện tại, sau đó mở preview merge |
| `b` | Chọn nhánh đích, tự sync các repo đã tích, sau đó mở preview merge hàng loạt |
| `B` | **Merge all**: chọn nhánh đích, tự sync và preview merge **toàn bộ danh sách**, bao gồm repo không được tích — trừ repo được thêm tự động khi mở trong thư mục Git, cho tới khi bạn tích nó một lần (preview ghi rõ repo bị bỏ qua) |
| `c`, `C` | Kiểm tra kết nối remote của repo hiện tại / toàn bộ danh sách |
| `i` | Chi tiết repo, trạng thái Git, upstream, kết nối và mốc thời gian |
| `e` | Sửa tên hiển thị, ghi chú và **nhóm** (bước thứ ba; trống = không nhóm); `Ctrl+U` xóa ô nhập |
| `E` (Shift+E) | Chỉ đổi tên hiển thị của repo (tối đa 120 ký tự; để trống = tên thư mục). Dùng được trong Workspace, Branch, menu `o` và Ctrl+P; không đổi tên thư mục hay remote |
| `g` | Git graph với danh sách branch local/remote; chọn commit để xem file và diff |
| `O` (Shift+O) | Mở thư mục repo đang chọn bằng trình quản lý tệp của hệ điều hành; dùng được trong Workspace và Branch |
| `w` | Mở Settings, nơi có thẻ worker (trạng thái, việc đang chạy) và bảng các việc đang chạy, đã xong |
| `Esc` khi đang chạy | Dừng việc đang chạy, khi dòng trạng thái có `Esc dừng` ([chi tiết](#khi-một-thao-tác-đang-chạy)) |
| `Enter`, `y` | Đồng ý trong hộp xác nhận (nút chính được chọn sẵn); `Esc` hoặc `n` hủy |
| `Esc` | Đóng preview/hộp thoại hoặc hủy nhập |
| `t` | Đổi nhánh đích riêng của repo hiện tại; để trống để kế thừa mặc định `dev` |
| `r` | Đọc lại trạng thái Git |
| `x` | Bỏ repo khỏi cấu hình, giữ nguyên thư mục |
| `A` | Xác nhận chạy `git merge --abort` cho repo đang chọn |
| `l`, `L` | Log đã lưu của tất cả repo / repo hiện tại, gồm các phiên trước |
| `?` | Trợ giúp: gõ chữ để lọc danh sách phím (không cần dấu, `xoa` tìm được `Xóa`), Backspace xóa chữ cuối |
| `q`, `Ctrl+C` | Thoát; chờ tác vụ Git đang chạy hoàn tất |

Trong preview/log/graph/worker, dùng `↑`/`↓` hoặc `PageUp`/`PageDown` để cuộn. Git graph hỗ trợ `←`/`→` để cuộn ngang; giữ nguyên hình nhánh và hiển thị SHA, refs, tác giả và ngày commit. Trong màn hình log: `r` đổi phạm vi repo, `e` lọc lỗi, `/` tìm theo nội dung.

Workspace hỗ trợ `Home`/`End` và `PageUp`/`PageDown` trong danh sách đang chọn. Nhấn lặp ←/→ giữ đúng cột; trong Git identity, ← chọn global, → chọn local và ↑/↓ chọn tên/email. Trong Branch và diff, `Tab` đổi cột, ←/→ cuộn ngang.

**Chọn màn hình chính bằng `1`–`6` hoặc click tab.** `Esc` và chuột phải không chuyển giữa Workspace, Branch, Stash, Tag, Logs và Settings. Trong Branch, quay lại từ Git Graph sẽ đưa con trỏ về danh sách branch; trong commit và working tree, quay lại từ nội dung chi tiết sẽ về danh sách trước. Nhấn lại ở danh sách màn hình con để về màn hình đã mở nó. Dialog, menu và thông báo lỗi đóng về đúng ngữ cảnh trước đó; tab được tô sáng vẫn là màn hình chính đã chọn.

Trong Workspace, **Enter/nhấp đúp repo → Repo overview → Esc/chuột phải về danh sách repo**, giữ repo đang chọn. Click trực tiếp khung overview để đọc; Enter hoặc `i` xem thông tin đầy đủ, Esc đóng dialog về đúng overview. Khi cửa sổ nhỏ, overview dùng toàn bộ cột phải lúc được chọn. Khung có focus được tô viền cyan; ↑↓, Space và `v` ở overview không thay đổi lựa chọn trong danh sách phía sau. Dùng `o` hoặc nút Menu để mở thao tác repo.

[Xem Repo overview đang có focus và nút quay lại danh sách repo](screenshots/workspace-focus.png).

[Xem trước Branch khi con trỏ ở Git Graph và nút Esc về danh sách branch](screenshots/branch-back.png).

Ứng dụng xử lý trọn mã phím ANSI/SS3, CSI-u và Win32/ConPTY, kể cả khi chia nhỏ qua SSH; mã điều khiển không hỗ trợ không được hiểu thành phím chuyển tab. Khi dán từ terminal hỗ trợ bracketed paste, nội dung chỉ đi vào ô nhập/tìm kiếm đang mở; xuống dòng trong nội dung dán không tự xác nhận thao tác.

### Duyệt thư mục

Hộp thoại **Thêm repo** (`a`) và **Quét thư mục** (`s`) mở sẵn thư mục chứa repo đang chọn (hoặc thư mục đang chạy `kapygit`) và liệt kê các thư mục con ngay dưới ô nhập. Thư mục là repository Git có dấu `⎇` và nhãn `repo Git`; thư mục ẩn chỉ hiện khi gõ tên bắt đầu bằng `.`.

| Phím / chuột | Tác dụng |
| --- | --- |
| Gõ chữ | Lọc thư mục con theo tên (không phân biệt hoa thường) |
| `↑`, `↓`, PageUp/PageDown, cuộn chuột | Chọn thư mục trong danh sách; đi lên khỏi dòng đầu để quay về dùng chữ đã gõ |
| `Tab`, `→` (khi con trỏ ở cuối) | Mở thư mục đang chọn; chưa chọn thì Tab hoàn thành tên đang gõ |
| `..` | Lên thư mục cha |
| `Enter`, nút **Enter · Tiếp tục** | Thêm (hoặc quét) thư mục đang chọn; chưa chọn thì dùng đường dẫn đã gõ |
| Click một dòng | Chọn thư mục; click lần nữa hoặc nhấp đúp để mở |
| `Ctrl+U` | Xóa ô nhập |

Đường dẫn không tồn tại hoặc không phải repository Git được báo ngay trong hộp thoại.

## Thao tác bằng chuột

Trong terminal hỗ trợ chuột SGR, **chuột trái chọn/thực hiện**, **chuột phải quay lại như Esc**: đóng menu, hủy ô nhập hoặc về danh sách/màn hình con trước. Click tab để chuyển màn hình, click dòng để chọn repo/nhánh. Cả hai danh sách dùng ô **`[■]` xanh lá** khi đã chọn và **`[ ]`** khi bỏ qua (bộ icon `classic`: `●`/`○`); click nút hoặc nhấn Space để đổi. Tổng số repo đã chọn nằm cuối danh sách, ví dụ `2/4 repo đã chọn`. Các nhánh vẫn hiển thị dấu `*` cho nhánh hiện tại và số commit ahead/behind hoặc `local`. Nhấp đúp tên repo để chuyển sang overview; dùng `o` mở menu. Nhấp đúp branch/commit trong Branch để mở. Click file trong màn hình commit để xem diff. Cuộn chuột trên từng cột để di chuyển danh sách hoặc cuộn nội dung; các nút ở cuối màn hình cũng click được. Chuột không ghi vào ô nhập liệu, nhưng chọn được thư mục trong hộp thoại thêm/quét repo. Merge vẫn cần preview và click nút `Enter / y` hoặc nhấn Enter / `y`.

Trên Windows (Windows Terminal, PowerShell, cmd), Kapybara bật chế độ VT input của console để nhận chuột và phím đặc biệt, đồng thời tắt QuickEdit (chế độ bôi đen bằng chuột trái) trong lúc chạy; chế độ cũ của console được trả lại khi thoát hoặc khi mở shell/editor.

Danh sách repo dùng **chấm màu ngay trước tên**: xanh lá khi sạch/đồng nhất, vàng khi có file thay đổi hoặc ahead/behind, đỏ khi lỗi/đang có Git workflow, xám khi chưa đọc hoặc đang dùng cache. Nút ●/○ trong nền riêng vẫn dùng chọn repo cho batch. Cột bên phải hiển thị **số file thay đổi**, ví dụ `0`, `3`; `—` nếu chưa có dữ liệu. Tính cả staged/unstaged/untracked, mỗi file đổi tên chỉ tính một lần; không tính file ignored. Tên dài được rút gọn để không lấn bộ đếm hay đường viền.

Branch có thay đổi working tree trên HEAD hoặc chưa đồng nhất local/remote dùng tên **đỏ san hô, in đậm**, thống nhất giữa Workspace và màn hình Branch. main/master giữ màu vàng; ký tự L cyan/R tím giữ màu riêng. Thanh chọn repo trong Branch dùng cùng chấm màu và bộ đếm file thay đổi.

[Xem trạng thái repo và số thay đổi](screenshots/repository-status.png) · [Xem branch có thay đổi](screenshots/branch-status.png).

**`main` và `master` luôn là nhánh được bảo vệ (read only)**: chỉ xem và pull fast-forward; không được chọn làm nguồn hoặc đích merge. Vì vậy không có thao tác `main → dev` hay `master → dev`. Hai nhánh vẫn hiển thị bình thường với tên và nút chọn màu vàng, không thêm nhãn `PROTECTED`. Space, click và chọn tất cả đều bỏ qua chúng. Branch/commit/diff vẫn xem bình thường. Push chỉ gửi nhánh không được bảo vệ sau preview và xác nhận; cả nhánh local lẫn đích remote đều được kiểm tra. Cấu hình cũ và preview cũ cũng được kiểm tra lại trước khi merge.

### Icon

Giao diện dùng icon để nhận ra trạng thái nhanh hơn: `⌂ Workspace`, `⎇ Branch`, `≣ Logs`, `▣ Stash`, `◇ Tag`, `☼ Settings` trên tab và tiêu đề panel, `[■]`/`[ ]` cho repo và nhánh được chọn, `[−]` cho nhánh bảo vệ. Trạng thái repo: `✓` sạch, `✎` có thay đổi, `⇅` lệch remote, `⚑` đang có operation, `✗` lỗi, `◌` đang đọc. Nhánh: `◉` đang checkout, `≡` khớp upstream, `↑2 ↓1` lệch, `◌ local` chưa có upstream. Log và job: `✓` thành công, `✗` lỗi, `•` thông tin, `▸` đang chạy, `◷` đang chờ. Panel có góc bo tròn.

Chọn bộ icon ở **Settings → Bộ icon** (←/→ hoặc Enter), trong cấu hình (`"icons"`) hoặc bằng biến `KAPYGIT_ICONS`:

| Bộ | Khi nào dùng |
| --- | --- |
| `unicode` (mặc định) | Mọi terminal có font Unicode thường; mỗi icon đúng 1 ô, không dùng emoji |
| `nerd` | Terminal dùng [Nerd Font](https://www.nerdfonts.com/) (icon thư mục, nhánh Git…) |
| `ascii` | Console không có font Unicode |
| `classic` | Giao diện của bản 1.x (chấm `●`/`○`, góc vuông) |

Khi chưa chọn bộ nào, Kapybara Git dùng `unicode`, trừ khi terminal không dùng UTF-8 (`LANG=C`, locale Latin-1…) hoặc là console Linux (`TERM=linux`): khi đó dùng `ascii`.

Với bộ có trang trí, mỗi dòng menu có icon theo việc nó làm (`⋎` merge, `⇣` pull, `⇡` push, `⇅` fetch, `+` thêm, `⨯` xóa màu đỏ…) và phím tắt canh phải. Dòng trạng thái ở cuối màn hình có đường kẻ ngăn với các dòng phím; dòng cuối của panel để trạng thái bên trái, phím bên phải.

### Theme màu

Chọn theme ở **Settings → Theme màu** (←/→ hoặc Enter, đổi ngay, tự lưu), trong thiết lập nâng cao (`v`) hoặc trong cấu hình (`"theme"`). Dòng Theme màu hiện tên theme và một dải màu nhấn của nó.

| Theme | Khi nào dùng |
| --- | --- |
| `dark` · tối (mặc định) | Nền xanh đen, màu nhấn sáng |
| `light` · sáng | Terminal nền sáng, phòng nhiều ánh sáng |
| `contrast` · tương phản cao | Nền đen tuyệt đối, chữ trắng, chữ mờ đậm hơn để dễ đọc |
| `soft` · dịu | Nền xám ấm, màu nhấn dịu, đỡ chói khi làm lâu |
| `warm` · ấm | Nền giấy màu kem, chữ nâu sẫm |

Footer là nơi duy nhất liệt kê phím của màn hình đang mở (Workspace, Branch, Stash, Tag, Commit, Logs, Settings, Inspector đều lấy từ cùng action registry với Ctrl+P và `?`); panel không lặp lại gợi ý phím. Header hiển thị breadcrumb vị trí, ví dụ `Branch › web › d393460`. Mọi thao tác ghi dùng chung một hộp xác nhận: nút chính ghi rõ hành động (`Enter / y · Tạo`, `Enter / y · Xóa`, `Enter / y · Push`…), Enter hoặc `y` đồng ý, Esc, `n` hoặc chuột phải hủy; xong việc dòng trạng thái báo `✓`. Thông báo của mọi màn hình hiện trên dòng trạng thái và tự xóa ở phím kế tiếp.

Menu phím tắt chạy từ trái sang phải với khoảng cách gọn, tự xuống dòng khi hết chiều rộng và tự bố trí lại khi đổi kích thước cửa sổ. Footer tối đa **2 dòng**: khi không đủ chỗ, các thao tác ít dùng nhất được bỏ khỏi footer và `?` đổi thành **tất cả phím** (mọi phím vẫn có trong `?` và `Ctrl+P`). Nút **Fetch all** (`F`) nằm ngay trong menu. Các tab 1–6 chỉ nằm ở header (click được) nên footer không lặp lại chúng; chiều cao footer giữ nguyên khi đổi cột để bố cục không nhảy. Khung **ACTIVITY** chỉ hiện ở Workspace (5 dòng nội dung khi cửa sổ cao từ 40 dòng, 3 dòng từ 30 dòng); một loạt kết quả "remote online" liên tiếp được gộp thành một dòng `N repo đã kiểm tra: remote online`, còn lỗi và repo local vẫn hiện riêng; Branch, commit, Logs, Workers và Settings dành chỗ đó cho nội dung, còn dòng trạng thái hiện repo · nhánh và bản ghi log mới nhất (click để mở Logs). Thẻ tổng quan chỉ hiện ở Workspace khi cửa sổ từ 90 × 40; các trường hợp khác dùng header gọn hai dòng.

[Xem trước danh sách repo/branch và các nhóm phím tắt gọn ở cuối màn hình](screenshots/workspace-branches.png).

## Dialog nhập liệu và xác nhận

Thêm/sửa dữ liệu, chọn thao tác, preview và xác nhận hiển thị trong dialog giữa màn hình. Nền phía sau được làm mờ; click vào nền và phím chuyển tab không tác động xuống màn hình trước. Dialog co giãn theo cửa sổ và hỗ trợ terminal 74×24 (cỡ mặc định 80×24 dùng được).

Ví dụ trong **Branch**, nhấn `b` mở ô nhập tên branch mới, kèm repo và commit gốc. Nhập tên rồi Enter hoặc click **Tiếp tục** để xem xác nhận trước khi tạo. Lỗi nhập liệu hiển thị ngay trong dialog và giữ nội dung đã nhập.

![Dialog nhập tên branch mới](screenshots/dialog-branch.png)

- `Tab` / `Shift+Tab` chuyển giữa ô nhập và các nút. Trong ô nhập: `←`/`→`, `Home`/`End`, Backspace/Delete để sửa; `Ctrl+U` xóa nội dung.
- Dialog xác nhận có nút chính và **Hủy**, mặc định chọn nút chính, nên mọi hộp thoại đều đồng ý bằng Enter (hoặc `y`) và hủy bằng Esc (hoặc `n`). `←`/`→` hoặc Tab chọn nút, Enter thực hiện nút đang chọn. Trong 300 ms đầu sau khi hộp xác nhận hiện ra, Enter bị bỏ qua để một lần bấm đúp hay giữ phím không vô tình đồng ý. Click nút để thao tác bằng chuột.
- `Esc`, chuột phải, nút **Esc · Hủy** hoặc nút `×` hủy/đóng dialog. `Ctrl+C` thoát ứng dụng và chờ tác vụ Git đang chạy như bình thường.
- Trong menu: click một dòng để chọn, Enter/nút **Chọn** hoặc nhấp đúp để thực hiện. `↑↓`, PageUp/PageDown và cuộn chuột xem nội dung dài.

Danh sách dialog giữ nguyên vị trí cho đến khi lựa chọn chạm mép khung; vùng click cập nhật theo nội dung cuộn. Nền được giữ yên trong lúc nhập/chọn và làm mới khi đóng dialog. Preview dài tái sử dụng kết quả ngắt dòng; phím nhập và đổi focus được ưu tiên so với cập nhật worker/log. [Ảnh menu đang cuộn](screenshots/dialog-menu.png).

Merge repo/các repo đã chọn/tất cả repo đều mở [dialog xác nhận merge](screenshots/dialog-merge.png), hiển thị nhánh nguồn và đích, ví dụ `dev`. Chỉ nút **Merge** hoặc `y` mới thực hiện merge; bước fetch/sync trước preview vẫn hoạt động theo luồng mô tả bên dưới.

## Settings: ứng dụng và danh tính Git

Nhấn **`6`**, **`,`**, chọn Settings trong `Ctrl+P` / `.`, hoặc chạy thẳng:

```bash
kapygit --settings --color
```

### Cấu hình ứng dụng

Settings mặc định mở mục **Ứng dụng** (`o`). Dùng ↑↓ để chọn dòng; ←/→ chỉnh số worker hoặc tắt/bật trạng thái. Enter hoặc nhấp đúp để chỉnh các giá trị khác:

| Thiết lập | Thao tác |
| --- | --- |
| `workers` | ←/→ giảm/tăng từ **1–4**, mặc định theo số nhân CPU (**2–4**); `w` nhập số, `+` / `-` hoặc click các nút |
| `default target` | `t` đổi nhánh merge mặc định, ban đầu là **dev** |
| `repo target` | `b` đổi nhánh đích riêng của repo hiện tại; để trống hoặc `u` để kế thừa mặc định |
| `Git cache` | ← tắt, → bật; Enter hoặc `c` đổi trạng thái; mặc định bật |
| `TUI mouse` | ← tắt, → bật; Enter hoặc `m` đổi trạng thái chuột; mặc định bật và áp dụng ngay |
| `protected branches` | `p` hoặc Enter sửa danh sách nhánh bảo vệ, phân cách bằng dấu phẩy; mặc định `main, master` |
| `ask push merge all` | **Mặc định TẮT**. ← tắt, → bật; Enter hoặc `a` đổi trạng thái. Chỉ hỏi push sau Merge all (`B`) thành công |
| `language` | **Tiếng Việt** (mặc định) hoặc **English**. `n`, Enter hoặc ←/→ đổi ngay toàn bộ giao diện, thông báo và log mới (kể cả của worker), rồi lưu vào cấu hình (`"language": "vi" \| "en"`) |
| `auto-select new` | **Mặc định TẮT** (`autoSelectNewBranches`). ← tắt, → bật; Enter đổi trạng thái. Khi tắt, nhánh mới có upstream remote (thường do sync vừa import) hiện trong danh sách nhưng không được tích; bật để tự chọn như trước. Nhánh tạo local vẫn được tự chọn |
| `import remote` | **Mặc định BẬT** (`importRemoteBranches`). ← tắt, → bật; Enter đổi trạng thái. Khi tắt, sync chỉ fast-forward nhánh local đã có, không tạo nhánh local cho nhánh chỉ có trên remote |

[Xem tùy chọn hỏi push trong Settings](screenshots/merge-push-setting.png).

Khi chuột đã tắt, dùng bàn phím ↑↓ chọn `TUI mouse` rồi → để bật lại, hoặc nhấn `m` trong mục Ứng dụng. Thiết lập chuột được lưu cho lần mở sau.

Nhánh merge đích mặc định và riêng từng repo đều không được là `main` hoặc `master`.

Thiết lập nhánh bảo vệ áp dụng cho tất cả repo và tự lưu cùng cấu hình ứng dụng. Có thể thêm tên khác, ví dụ `release/production`; `main` và `master` luôn được giữ. Nhánh được thêm cũng bị chặn cả nguồn lẫn đích merge. `dev` hoặc `develop` có thể dùng làm nhánh đích nếu không nằm trong danh sách bảo vệ. Khi cửa sổ thấp, dùng ↑↓ hoặc cuộn để tới các mục Settings chưa hiển thị.

Số worker áp dụng ngay. Khi giảm, worker dư hoàn tất job đang chạy rồi dừng; các tác vụ đang chờ vẫn được giữ. Preview merge hàng loạt hiển thị nhánh đích của từng repo.

Cấu hình ứng dụng và ngữ cảnh từng repo tự lưu vào tệp cấu hình: số worker, nhánh đích mặc định/riêng, bật tắt cache và chuột, tên/ghi chú, repo đã tích, các nhánh nguồn đã chọn và repo đang xem. Mở lại chương trình khôi phục những thiết lập này; cấu hình cũ vẫn đọc được.

Cache nằm cạnh cấu hình (`config.json.cache.json`), dùng dữ liệu tối đa 24 giờ để hiển thị nhanh lúc khởi động, sau đó đọc lại Git thực tế. Cache hỏng hoặc hết hạn được bỏ qua. Cache được ghi trên một thread riêng và chỉ khi trạng thái repo đổi; khi thoát, ứng dụng chờ lần ghi cuối (tối đa 5 giây). Cache chỉ phục vụ hiển thị; fetch/preview/merge vẫn đọc và kiểm tra Git mới, gồm working tree và SHA của các nhánh trước khi merge.

Trong Settings ứng dụng: **`x`** xuất workspace, **`I`** nhập sau khi kiểm tra và xác nhận, **`s`** lưu preset có tên, **`l`** tải preset, **`K`** đổi phím theo action ID và kiểm tra trùng. Tệp xuất giữ thiết lập ứng dụng/ngữ cảnh repo, không chứa Git identity, credential hay cache kết nối. Bảng [phím tắt](keybindings.md) ghi phím mặc định; [JSON schema](../schema/config.schema.json) hỗ trợ chỉnh cấu hình bằng editor.

Ngoài lần làm mới định kỳ, ứng dụng theo dõi thư mục `.git` của từng repo (HEAD, index, refs, packed-refs; không theo dõi working tree): commit, checkout, fetch, stage hay tạo nhánh từ terminal khác hiện sau khoảng 0,1 giây. Sửa file trong working tree vẫn được thấy ở lần làm mới định kỳ. Khi cửa sổ terminal chuyển xuống nền (terminal hỗ trợ báo focus, như Windows Terminal, kitty, VS Code), làm mới định kỳ và auto-fetch tạm dừng; khi quay lại cửa sổ, lần làm mới đã lỡ chạy ngay. Terminal không báo focus thì vẫn làm mới như cũ. Đặt `KAPYGIT_NO_WATCH=1` để tắt theo dõi (ví dụ ổ mạng). Dòng trạng thái ghi thời điểm đọc (`đọc lúc 14:05:09`) hoặc `cache` khi đang hiện snapshot lưu từ lần chạy trước.

Nhấn **`v`** mở thiết lập nâng cao: tự refresh **15 giây** mặc định (`0` tắt, hoặc 5–300); auto-fetch mặc định **tắt** (`0`, hoặc 30–3600 giây); theme `dark`/`light`/`contrast`/`soft`/`warm` (cũng đổi được ở Settings → Theme màu); chiều rộng panel 20–45%; wrap diff. Auto-fetch chỉ cập nhật remote refs. Dữ liệu có thời điểm đọc, refresh giữ mục đang chọn và giữ dữ liệu cũ khi lỗi. Worker gộp lượt đọc trùng, ưu tiên repo đang xem và tuần tự hóa thao tác cùng repo.

![Danh sách repo và cấu hình ứng dụng](screenshots/workspace-settings.png)

### Kiểm tra phiên bản và cập nhật

Dòng **Phiên bản** cuối danh sách Settings · Ứng dụng ghi bản đang chạy và có bản mới hay không. Khi có bản mới, header hiện `v2.5.1 ↑ 2.6.0` ở mọi trang; click vào đó cũng mở hộp cập nhật.

- **`U`** (hoặc Enter ở dòng Phiên bản) hỏi GitHub ngay, rồi mở hộp thoại ghi rõ việc sẽ làm. Chỉ khi bạn đồng ý mới cài. Cài xong, phiên đang mở vẫn là bản cũ; thoát và chạy lại `kapygit` để dùng bản mới.
- **`←` / `→`** ở dòng Phiên bản tắt/bật tự kiểm tra (`"checkUpdates": false` trong cấu hình). Mặc định bật: mỗi ngày một lần khi TUI đang mở, đọc danh sách tag công khai của repo Kapybara Git bằng `git ls-remote` (dùng chung cấu hình proxy của Git). Không gửi dữ liệu nào về bạn hay repo của bạn. Không có mạng thì bỏ qua, một giờ sau thử lại. Kết quả lưu ở `update-check.json` cạnh cấu hình.

Ngoài TUI:

```bash
kapygit update          # kiểm tra, hỏi rồi cập nhật
kapygit update --check  # chỉ kiểm tra, không đổi gì
kapygit update --yes    # không hỏi, cho script
```

Cách cập nhật tùy theo cách bạn đã cài (nhận ra từ vị trí file chạy):

| Cách cài | Khi cập nhật |
| --- | --- |
| `npm install --global kapygit` | Tự chạy `npm install --global kapygit@<bản mới>` vào đúng prefix đang dùng |
| File tải từ GitHub Releases | Tự tải gói cho máy này bằng `curl`, đối chiếu SHA-256 với `SHA256SUMS.txt`, chạy thử file mới rồi mới thay. Lỗi ở bước nào thì bản đang dùng vẫn giữ nguyên |
| npm trong một project, `npx`, pnpm, Yarn, Bun, Volta, Scoop, Homebrew, Cargo, build từ mã nguồn | Hiện đúng lệnh cần chạy, có nút sao chép |
| Thư mục cài cần quyền quản trị | Hiện lệnh với `sudo` (Linux) hoặc nhắc mở terminal bằng quyền Administrator (Windows) |

Trên Windows, file cũ đang chạy được đổi tên thành `.kapygit-old-…` và tự xóa ở lần kiểm tra hoặc cập nhật sau.

### Git user.name và user.email

Trong Settings, nhấn **`d`** hoặc click **Git identity** để mở cấu hình danh tính; nhấn `o` để quay lại thiết lập ứng dụng.

![Git identity settings](screenshots/settings.png)

Settings đọc cấu hình Git thực tế và hiển thị phiên bản Git, tên/email ở phạm vi đang chọn, tệp cấu hình nguồn và **danh tính hiệu lực** của repo hiện tại. Giá trị này được Git dùng cho các commit mới; các commit đã có không bị sửa lại.

- **Global** (`g`): `git config --global`, mặc định của tài khoản người dùng hệ điều hành hiện tại. Repo có cấu hình riêng có thể ghi đè.
- **Repo local** (`l`): `git config --local`, chỉ repo đang chọn. Cần repo hợp lệ để dùng phạm vi này.

| Phím trong Settings | Chức năng |
| --- | --- |
| `g`, `l`, `Tab` | Chọn Global / repo local |
| `↑`/`↓`, `j`/`k` | Chọn `user.name` hoặc `user.email` |
| `Enter` | Nhập giá trị mới; Enter tiếp theo kiểm tra và lưu riêng trường đó |
| `n`, `e` | Sửa trực tiếp tên tác giả / email |
| `Ctrl+U` trong ô nhập | Xóa toàn bộ giá trị đang nhập |
| `u` ở local | Xác nhận bỏ các khóa tên/email local để dùng cấu hình kế thừa |
| `r` | Đọc lại cấu hình từ Git |
| `i`, `?` | Xem đầy đủ nguồn Global/Local/Effective và hướng dẫn |
| `Esc` | Hủy nhập/đóng dialog; giữ nguyên màn hình Settings |

Tên và email không được rỗng; email được kiểm tra định dạng và tên hỗ trợ Unicode. Git tự ghi các khóa vào đúng phạm vi qua cơ chế khóa config của Git. Ứng dụng không ghi danh tính Git vào JSON quản lý repo. Những cấu hình Git khác được giữ nguyên. Nếu có `include`/`includeIf` hoặc cấu hình riêng ghi đè, xem mục **Nguồn** và **Effective identity**. Thay đổi cấu hình được ghi log theo tên khóa và phạm vi, không chép giá trị tên/email vào log.

### Khi máy chưa có Git

Ứng dụng kiểm tra `git --version` **trước khi mở worker, đọc repo hoặc ghi cấu hình ứng dụng**. Khi Git không dùng được, TUI không mở mà in lý do và cách sửa cho đúng máy đang chạy, rồi thoát với mã 1. Có bốn trường hợp:

| Trường hợp | Thông báo | Hướng dẫn |
| --- | --- | --- |
| **Chưa cài Git** | Không tìm thấy Git | Lệnh cài của hệ điều hành; trên Linux chọn theo bản phân phối (đọc `/etc/os-release`) |
| **Đã cài nhưng không có trong PATH** | Đã cài Git ở `…` nhưng thư mục này không có trong PATH | Thêm thư mục đó vào PATH. Trên Windows, nếu vừa cài thì chỉ cần mở terminal mới |
| **Git cũ hơn 2.38.2** | `git version 2.30.1`: cần Git >= 2.38.2 | Lệnh **cập nhật**, không phải lệnh cài: PPA `git-core` cho Ubuntu (kho mặc định của Ubuntu 22.04 chỉ có 2.34), backports cho Debian, `winget upgrade` cho Windows |
| **Git lỗi hoặc treo** (quá 5 giây) | Không thể xác nhận Git hoạt động / Git không phản hồi | Kiểm tra PATH và quyền thực thi; cài lại nếu `git --version` cũng lỗi |

Lệnh cài theo từng hệ:

- Windows: `winget install --id Git.Git --exact` (cập nhật: `winget upgrade --id Git.Git --exact`), hoặc tải Git for Windows.
- Ubuntu: `sudo apt install git`; Debian: `sudo apt install git`.
- Fedora/RHEL/Rocky: `sudo dnf install git`.
- Arch/Manjaro: `sudo pacman -S git`.
- openSUSE: `sudo zypper install git`.
- Alpine: `sudo apk add git`.
- Bản phân phối khác: cả ba lệnh phổ biến, kèm https://git-scm.com/downloads/linux.

Nơi tìm Git khi nó không có trong PATH:

- Windows: `Program Files\Git\cmd`, `%LOCALAPPDATA%\Programs\Git\cmd`, Scoop.
- Linux: `/usr/local/bin`, `/usr/bin`, Linuxbrew.

Sau khi cài, kiểm tra bằng `git --version` rồi mở lại ứng dụng. Ứng dụng chỉ hướng dẫn, không tự cài Git. `--help` và `--version` vẫn dùng được khi chưa cài Git.

**Agent và MCP:** máy chủ MCP vẫn khởi động và liệt kê tool khi thiếu Git, để agent đọc được lỗi. Lệnh cần Git trả lỗi `git_unavailable` (MCP đánh dấu `isError`), kèm `data.git`:

- `problem`: `missing`, `notOnPath`, `outdated` hoặc `broken`;
- `found`: dòng `git version` nếu Git có chạy;
- `minimum`: phiên bản tối thiểu;
- `steps`: các lệnh như TUI hiển thị;
- `data.next`: việc cần làm tiếp.

Agent dùng các trường này để hướng dẫn người dùng.

## Branch và chi tiết commit

Thanh **REPO** trên đầu màn hình dùng chung toàn bộ danh sách Workspace, kể cả repo không tích để merge. Click tên repo hoặc **`e chọn repo`** để mở danh sách, gõ tên/đường dẫn để tìm rồi Enter/nút Chọn. Dùng **`[`** / **`]`** hoặc hai nút trước/sau để chuyển nhanh. Chọn repo trong Branch cũng cập nhật repo đang chọn ở Workspace; bộ lọc branch, commit và vị trí của từng repo được giữ khi quay lại. Chuyển repo chỉ đọc Git, không checkout; nếu tải repo mới lỗi, repo hiện tại vẫn được giữ.

![Chuyển repo trong màn hình Branch](screenshots/branch-repos.png)

**Commit, pull và push ngay trong Branch:** ở cả cột branch lẫn Git Graph, click **Commit / Stage HEAD** (`C`) để mở working tree của nhánh đang checkout. Xem diff bằng Enter, chọn file bằng Space, `s` stage, `u` unstage, rồi `c` để commit. Esc quay lại từng cấp về Branch; chọn một branch trong danh sách không đổi nhánh nhận commit.

**Commit thông minh (`c` trong working tree, `K` ở Workspace):**

- **`K` ở Workspace** mở ngay ô nhập message cho repo đang chọn, không cần qua Branch → working tree. Working tree sạch thì dòng trạng thái báo "không có gì để commit".
- **Ô nhập message:**
  - mở ngay, điền sẵn tiền tố lấy từ tên nhánh: mã ticket (`feature/ABC-12-login` → `ABC-12: `) hoặc loại thay đổi (`fix/…` → `fix: `, `feature/…` → `feat: `);
  - **gợi ý cả tiêu đề** từ các file sẽ commit, hiện ở dòng `↑ gợi ý: …`:
    - tiền tố của nhánh, hoặc loại suy ra từ file: `docs:` (chỉ `.md`/`docs/`), `test:`, `ci:` (`.github/`…), `build:` (`Cargo.toml`, `package.json`, lockfile…);
    - động từ theo kiểu thay đổi: `add` (toàn file mới), `remove` (toàn file xóa), `rename`, còn lại `update`;
    - đối tượng: tên file khi chỉ có một file, thư mục chung khi nhiều file (`update net (2 files)`).
  - `↑` lần đầu lấy gợi ý, các lần sau gọi lại message gần đây của HEAD; `↓` quay về nội dung đang gõ;
  - **bảng "SẼ COMMIT"** dưới ô nhập: số file, tổng `+thêm −bớt`, từng file với chữ cái thay đổi (`A` xanh, `M` vàng, `D` đỏ, `R` tím) và số dòng. Chưa stage gì thì bảng ghi **CHƯA STAGE · commit sẽ stage cả N file**. Bảng cũng báo số thay đổi chưa stage sẽ không vào commit, và file đang xung đột cần giải quyết trước;
  - dòng gợi ý đếm độ dài tiêu đề so với mốc 72 ký tự.
- **Enter mở menu:**
  - **Commit phần đã stage**;
  - **Commit & Push**: một màn hình xác nhận ghi cả commit lẫn đích push (upstream, hoặc remote duy nhất / `origin`). Sau khi commit, push được lập lại cho commit mới và phải đi đúng remote, nhánh và URL đã xác nhận. Nếu push lỗi, commit vẫn giữ và màn hình báo cách push lại;
  - **Sửa commit cuối (amend)**.
- **Chưa có gì staged:** hai lựa chọn đầu thành **Stage tất cả rồi commit / rồi Commit & Push**. Preview liệt kê mọi file sẽ được stage (`git add -A`).
- **Amend:** bị từ chối khi commit cuối đã có trên upstream, để không viết lại lịch sử đã chia sẻ.
- **Nhánh bảo vệ:** vẫn không commit được.

**Thông tin stage:** với bộ icon có trang trí, working tree chia file thành các nhóm **Xung đột**, **Đã stage**, **Một phần đã stage** (đã stage rồi sửa tiếp), **Chưa stage** và **File mới**. Mỗi nhóm có tiêu đề kèm số file và tổng số dòng. Mỗi file hiện ký hiệu thay đổi (`M` sửa, `A` thêm, `D` xóa, `R` đổi tên kèm `← tên cũ`, `?` mới, `!` xung đột) và số dòng `+/−` ở bên phải. File một phần đã stage hiện cả hai phía: phía staged trước, phần sửa sau đó mờ hơn. File nhị phân ghi `nhị phân`. Dòng cuối panel tóm tắt cả working tree, ví dụ `3 staged (+40 −12) · 2 chưa stage (+5 −1) · 1 mới`. Bảng chi tiết ghi số dòng từng phía. Trong Workspace, dòng nhánh hiện tại và dòng repo ghi `2 staged · 1 chưa stage · 1 mới` thay cho `3 thay đổi`. Bộ icon `classic` giữ danh sách phẳng của 1.x.

Chọn một dòng local `L` hoặc `L/R`, dùng **Pull branch** (`p`, như ở Workspace) để fetch upstream rồi fast-forward ngay đúng branch đó, không cần xác nhận: fast-forward chỉ đưa branch tới các commit upstream đã có, và Git kiểm tra lại ngay trước khi ghi. Đã mới nhất thì chỉ báo lại. Local ahead được giữ nguyên. Khi local và upstream **phân kỳ**, một menu cho chọn **Rebase commit local lên upstream**, **Merge upstream vào branch** (một merge commit) hoặc **Hủy**; rebase và merge đều có preview và xác nhận riêng, xung đột dừng lại để xử lý bằng Workflow. Rebase/merge chỉ áp dụng cho branch đang checkout và không áp dụng cho nhánh bảo vệ. Working tree bẩn, workflow dang dở hoặc branch ở worktree khác vẫn bị chặn. Pull branch khác không checkout. Dùng **Push branch** (`I`, chữ i hoa), chọn remote, kiểm tra branch đích, URL và SHA rồi `y` xác nhận. Push chỉ gửi branch đã chọn, không force hoặc kèm tag; branch mới chưa có upstream được thiết lập sau push. Đích mặc định là upstream trên remote đã chọn, hoặc branch cùng tên. Remote có nhiều URL push cần tách thành các remote riêng để xác nhận từng đích.

`main`, `master` và các branch được bảo vệ chỉ được pull; commit/push bị chặn. Git hoặc remote thay đổi sau preview sẽ yêu cầu xác nhận lại. Các tác vụ chạy trong worker của phiên TUI, ghi log tại màn hình Logs và tự cập nhật graph sau thành công.

![Commit, pull và push tại Branch](screenshots/branch-transfer.png)

Nhấn **`g` hoặc `2`** từ repo đang chọn. Bên trái là branch local (`L`, cyan), remote (`R`, tím), local/remote đồng nhất (`L/R`), nhánh hiện tại (`HEAD` in đậm màu hồng san hô) và tùy chọn tất cả branch. **Mỗi chữ luôn có màu riêng: L cyan, R tím, kể cả trong dòng gộp L/R**; tên nhánh đồng nhất có màu xanh lá. Màu được giữ cả trên dòng đang chọn. Bên phải là các lane có màu, node commit `●`, merge commit `◆`, SHA, nhãn branch/tag và message. Tag có nhãn **`tag:tên` màu vàng**, tách màu với nhánh. Một commit có nhiều tag sẽ hiển thị đầy đủ các tên trong dữ liệu; tên dài có thể rút gọn theo chiều rộng màn hình.

**Quản lý branch local:** nhấn **`b`** hoặc click **Thêm branch**. Khi focus ở cột branch, branch mới bắt đầu từ tip của branch được chọn; khi focus ở lịch sử, dùng commit đang chọn. Nhập tên, xem SHA gốc rồi nhấn `y` để tạo. Ứng dụng không checkout, không ghi đè nhánh có sẵn và không tự push. Branch mới xuất hiện trong danh sách sau khi tải lại.

Nhấn **`x`** hoặc click **Xóa branch local** để xóa nhánh local đang chọn; tại dòng “Tất cả branch”, một menu cho phép chọn nhánh. Dòng `L/R` chỉ xóa phần local, giữ nguyên nhánh remote; dòng chỉ có `R` không thể xóa bằng nút này. Cần `y` xác nhận. `main`, `master` và các tên bảo vệ trong Settings không thể tạo/xóa; Git cũng chặn xóa nhánh đang checkout, đang dùng ở worktree khác hoặc chưa được merge vào upstream/HEAD. Không có force-delete. Nếu xóa nhánh đang dùng làm bộ lọc Branch, ứng dụng trở về phạm vi tất cả để tiếp tục duyệt.

Khung xem nhanh hiển thị các tag của commit đang chọn. Nhấn **`t`** để xem tên, ref, SHA commit, loại tag (lightweight/annotated), người tạo, thời gian và tóm tắt chú thích nếu có. Tìm commit bằng `/` cũng nhận tên tag. Thao tác này chỉ đọc Git.

Các nút **Tạo tag**, **Xóa tag local**, **Push tag** nằm ở menu cuối Branch và dùng được bằng chuột. Chọn commit rồi nhấn **`c`**, nhập tên tag và chú thích: bỏ trống chú thích để tạo lightweight tag, nhập nội dung để tạo annotated tag không ký. Nhấn **`d`** để chọn tag của commit và xóa ở local; tag trên remote vẫn còn. Nhấn **`K`** để chọn tag rồi chọn remote; màn hình xác nhận hiển thị cả các địa chỉ push. Nếu commit có nhiều tag, danh sách cho phép chọn đúng tag cần thao tác.

**Thẻ Tag (`4`, hoặc `T` ở Workspace và Branch):**

![Thẻ Tag: phiên bản, lịch sử HEAD và tình trạng trên remote](screenshots/tags.png)

- **Thứ tự:** tag mới nhất theo phiên bản đứng đầu (`v1.10.0` trước `v1.9.2`, bản `-rc` sau bản chính thức). Tên không phải phiên bản xếp theo tên.
- **Mỗi dòng (bộ icon có trang trí):**
  - loại `A` (annotated) / `L` (lightweight);
  - tên, in đậm khi tag nằm trong lịch sử HEAD;
  - `← HEAD +N` ở tag gần HEAD nhất;
  - ngày;
  - tình trạng trên remote: `✓ origin` đã push cùng đối tượng, `≠ origin` khác bản local, `chỉ local`.
- **Đọc remote:** tình trạng remote được đọc ở nền (`git ls-remote --tags`), nên trang mở ngay. Kết quả được giữ 1 phút: mở lại trang Tag trong khoảng đó không hỏi lại mạng; `r` luôn đọc lại, và push hay xóa tag trên remote xóa kết quả cũ. Remote không đọc được thì ghi lỗi trong bảng chi tiết.
- **Dòng cuối:** tóm tắt `12 tag · 3 chỉ local`.
- **Phím:**
  - `c` **thay đổi từ tag trước**: các commit từ tag liền trước (theo thứ tự phiên bản) tới tag đang chọn, dạng ghi chú phát hành (`git log <trước>..<tag>`, tối đa 300); tag đầu tiên thì hiện toàn bộ lịch sử tới nó. Tab quay lại danh sách;
  - `n` tạo tag mới ở HEAD;
  - `b` tạo branch từ tag;
  - `p` push;
  - `d` xóa local;
  - `X` xóa trên một remote có tag đó: chỉ khi tag trên remote vẫn đúng đối tượng của tag local (`--force-with-lease`); tag local và mọi branch giữ nguyên.
- **Tải lại:** `r` tải lại cả danh sách lẫn tình trạng remote.

Tạo/xóa/push đều có preview và yêu cầu **`y` xác nhận**; `Esc` hoặc chuột phải để hủy. Sau thao tác, Branch tự tải lại và giữ commit đang chọn nếu còn trong phạm vi. Push chỉ gửi tag đã chọn, không force, không gửi branch hoặc tag khác; tag trùng tên ở remote với nội dung khác sẽ báo lỗi. Tag local đã thay đổi sau khi mở Branch cũng bị từ chối xóa/push cho đến khi tải lại. Repo có thay đổi chưa commit vẫn quản lý tag được vì thao tác không sửa HEAD, branch, index hoặc working tree.

Ở bộ lọc **ALL**, local và upstream remote trỏ tới cùng SHA được gộp thành một dòng **`L/R`**. Remote cùng tên ở nơi khác cũng được gộp khi đã khớp; nếu upstream chưa khớp, các dòng vẫn giữ riêng. Khi local chưa đặt upstream, chỉ ghép remote có đúng tên nhánh và SHA. Vẫn tìm được dòng gộp bằng tên remote, ví dụ `origin/dev`. Bộ lọc Local/Remote giữ riêng từng loại; làm mới giữ đúng nhánh đang chọn khi các dòng gộp hoặc tách.

[Xem trước danh sách Branch với nhánh local/remote đồng nhất](screenshots/graph-branches.png).

Trong Branch, **`R`** đổi tên branch local sau preview, **`i`** xem upstream/worktree, **`T`** mở danh sách tag có tìm kiếm. Branch đang checkout, đang dùng tại worktree khác, tên bảo vệ hoặc tên đích đã tồn tại sẽ bị chặn đổi tên.

Để so sánh: chọn mốc A rồi **`m`** (đánh dấu), chọn mốc thứ hai rồi **`o`** để xem `A → B`, danh sách file và diff. Ref được chốt thành SHA trước khi đọc; hỗ trợ rename, binary và đường dẫn có khoảng trắng. **`F`** lọc lịch sử theo đường dẫn file; để trống để bỏ lọc. Trong trình xem diff, **`v`** bật word diff, **`E`** mở Git difftool đã cấu hình. Các thao tác duyệt không checkout.

Chọn branch rồi Enter để chỉ xem lịch sử nhánh đó. Dùng Tab chuyển sang graph, ↑↓ chọn commit và Enter mở **trình xem commit/file diff**. Duyệt branch/commit/diff chỉ đọc dữ liệu: chọn branch không checkout, không thay đổi HEAD hay working tree, kể cả repo đang có thay đổi chưa commit. Thao tác ghi branch/tag chỉ chạy sau xác nhận riêng. Header được thu gọn khi đọc graph/diff để dành diện tích cho lịch sử và code.

| Phím trong Branch | Chức năng |
| --- | --- |
| `Tab` | Chuyển cột branch / commit |
| `C` | Working tree của HEAD: xem diff, stage/unstage và commit |
| `p` | Pull fast-forward branch local đang chọn theo upstream (chạy ngay; phân kỳ thì chọn Rebase / Merge / Hủy), như ở Workspace |
| `u` | Pull all cho repo đang xem, như ở Workspace |
| `P` | Chọn remote, preview và push branch local đang chọn, như ở Workspace |
| `↑`/`↓`, `j`/`k` | Chọn branch hoặc commit; bỏ qua các dòng chỉ có đường nối |
| `Enter` | Ở branch: nhảy tới commit mới nhất của nhánh trong graph chung của repo (graph không bị lọc; tải tới 1.000 commit nếu cần); ở commit: mở thông tin và các file thay đổi |
| `M` | Ở branch: merge nhánh đang chọn vào branch hiện tại, rebase, checkout, đặt upstream, hoặc **chỉ xem lịch sử của nhánh**; ở commit: cherry-pick, revert, rebase… |
| `a` | Trở về tất cả branch |
| `v` | Lọc danh sách branch: tất cả / local / remote |
| `/` | Tìm tên branch hoặc tìm commit theo SHA, message, tác giả, refs |
| `n`, `N` | Kết quả commit tiếp / trước |
| `←`/`→`, `h`/`l` | Cuộn ngang |
| `PageUp`/`PageDown`, `Home`/`End` | Di chuyển nhanh |
| `+` | Tải thêm lịch sử: ban đầu 200, tối đa 1.000 commit. Cuộn (`↓`, PgDn, End) tới commit cuối cũng tự tải thêm |
| `r` | Tải lại, giữ commit đang chọn khi còn trong phạm vi |
| `t` | Xem thông tin các tag gắn với commit đang chọn |
| `c` | Tạo tag tại commit đang chọn; nhập tên và chú thích tùy chọn |
| `d` | Chọn và xóa tag local của commit đang chọn |
| `K` | Chọn tag và remote để push tag |
| `b` | Tạo branch local từ branch hoặc commit đang chọn theo cột focus |
| `x` | Xóa branch local đang chọn; ở dòng tất cả mở menu chọn nhánh |
| `?` | Trợ giúp riêng cho graph |
| `Esc` | Từ Git Graph về danh sách branch; ở danh sách giữ nguyên màn hình Branch |

### Xem nội dung thay đổi theo file

![Commit và file diff](screenshots/commit.png)

Màn hình commit có danh sách file bên trái và unified diff bên phải. File đầu tiên được mở tự động. Dòng thêm có nền xanh, dòng xóa có nền đỏ; gutter hiển thị số dòng **cũ / mới**. Các trạng thái gồm thêm (`A`), sửa (`M`), xóa (`D`) và đổi tên (`R`). File binary hiển thị thông báo; commit không đổi file có trạng thái riêng.

| Phím trong commit/diff | Chức năng |
| --- | --- |
| `Tab` | Chuyển cột file / diff |
| `↑`/`↓`, `PageUp`/`PageDown`, `Home`/`End` | Chọn file hoặc cuộn nội dung |
| `Enter` tại danh sách file | Mở diff của file đó |
| `←`/`→`, `h`/`l` | Cuộn ngang code, giữ nguyên cột số dòng |
| `i` | Xem message đầy đủ, SHA, tác giả/email, ngày, parents và danh sách file |
| `/` | Tìm file hoặc nội dung diff theo cột đang mở |
| `n`, `N` | Kết quả diff tiếp / trước |
| `0` | Bỏ tìm kiếm |
| `r` | Đọc lại diff đang mở |
| `?` | Trợ giúp riêng cho commit/diff |
| `Esc`, `Backspace` | Từ diff về danh sách file; nhấn lại để về màn hình đã mở commit |

Merge commit được so sánh với **parent đầu tiên**; root commit hiển thị các file mới. Diff đọc từ commit, không từ nội dung working tree hiện tại. Git external diff và textconv bị tắt cho các lệnh đọc. Với nội dung quá lớn, TUI báo lỗi và vẫn cho chọn file khác; không hiển thị diff bị cắt mất một phần mà không báo.

## Ghi log và xem log trong TUI

![Trang Logs: lọc theo repo, mức và phiên](screenshots/logs.png)

Các tác vụ repo, kiểm tra kết nối, fetch/sync, merge, worker và lỗi được tự động ghi xuống đĩa. Nhấn `l` để mở bảng log hoặc `L` để chỉ xem repo đang chọn. **`kapygit --logs`** mở thẳng trình xem log và không tự kiểm tra kết nối remote lúc khởi động. Log từ các lần chạy trước được nạp lại.

Bảng log hiển thị **thời gian, mức, repo, tác vụ, nội dung** và tô màu theo mức `INFO`/`SUCCESS`/`ERROR`. Chọn một dòng rồi nhấn Enter để đọc đầy đủ nội dung, đường dẫn repo, timestamp, session ID và loại tác vụ; Esc quay lại bảng và giữ bộ lọc.

| Phím trong màn hình log | Chức năng |
| --- | --- |
| `↑`/`↓`, `j`/`k` | Chọn bản ghi; tự tạm dừng cập nhật để đọc ổn định |
| `PageUp`/`PageDown`, `Home`/`End` | Di chuyển nhanh trong danh sách |
| `Enter` | Xem chi tiết bản ghi |
| `r` | Lần lượt chọn từng repo hoặc tất cả, gồm repo đã bỏ khỏi quản lý nhưng còn log |
| `v` | Lần lượt lọc tất cả / error / success / info |
| `e` | Bật/tắt lọc lỗi |
| `/` | Tìm nội dung, tác vụ hoặc đường dẫn repo; Enter áp dụng |
| `s` | Lần lượt: tất cả phiên → phiên hiện tại → chỉ các phiên AI (`kapygit ai` / `kapygit mcp`, khi đã có) |
| `f` | Bật/tắt LIVE; bật lại sẽ trở về log mới nhất |
| `0` | Bỏ toàn bộ bộ lọc |
| `p` | Xem đường dẫn tệp log, dung lượng xoay vòng và trạng thái ghi |
| `Esc` | Đóng chi tiết; ở danh sách giữ nguyên màn hình Logs |

Trong lúc tạm dừng hiển thị, ứng dụng vẫn tiếp tục ghi log xuống đĩa. Khi thoát TUI, ứng dụng chờ ghi log hoàn tất. Lỗi ghi log xuất hiện trong TUI và được báo khi thoát.

Nếu một thao tác gặp lỗi nội bộ (panic), ứng dụng hiện hộp thoại "Lỗi nội bộ", ghi lỗi vào log và vẫn tiếp tục chạy. Chi tiết kèm backtrace nằm trong `crash.log` cùng thư mục với log; hãy gửi tệp này khi báo lỗi.

Log mà tiến trình khác ghi vào cùng tệp (một TUI khác, `kapygit ai`, `kapygit mcp`) hiện trong Activity và bảng log sau khoảng 1 giây. Việc AI agent làm có icon `✦` trước tên repo; trong 10 phút sau lần cuối agent làm việc, header hiện `✦ AI · … phút trước`. Bộ icon `classic` không có các dấu này. Cách để AI dùng Kapybara Git nằm ở [docs/ai.md](ai.md).

## Worker và kết nối Git

Ứng dụng mặc định tạo **một worker thread cho mỗi nhân CPU (2–4)** trong phiên TUI, điều chỉnh được **1–4** trong Settings, nhận các job kiểm tra kết nối, fetch/sync, lập kế hoạch merge, merge, abort, graph, tạo/xóa/push tag, commit, file diff và cấu hình danh tính Git. Các job trên cùng một repo chạy tuần tự; các repo khác nhau có thể được kiểm tra đồng thời. Việc chờ mạng (kiểm tra kết nối, fetch, đồng bộ, pull all, push) chạy trên luồng riêng, tối đa 2 × số worker, nên worker luôn rảnh cho thao tác local. Một máy chủ vừa trả lời (trong 2 phút) được coi là online cho các remote khác cùng máy chủ; remote lỗi luôn được kiểm tra riêng. `w` hiển thị từng worker đang rảnh hay chạy việc gì, và bảng các việc với thời gian chạy, bước hiện tại và kết quả (bộ `classic` ghi thread ID, heartbeat và trạng thái kiểu `IDLE`/`QUEUED` như cũ).

**Worker hiện ngay trong Settings** (không còn thẻ Workers vì worker do ứng dụng tự điều phối):

- Dòng "Số worker" ghi `4 worker · 1 đang chạy · 0 chờ`.
- Dưới danh sách cài đặt là hàng thẻ worker như màn hình Workers cũ: mỗi thẻ ghi trạng thái, việc đang chạy và số việc đã xong.
- Dưới hàng thẻ là bảng **VIỆC ĐANG CHẠY VÀ ĐÃ XONG** (`JOB QUEUE` ở bộ `classic`), việc mới nhất trước, dùng hết chiều cao còn lại.
- Cửa sổ quá thấp thì chỉ hiện một dòng tóm tắt cho mỗi worker. `w` ở Workspace mở Settings. `D` vẫn mở bảng chẩn đoán phiên với 30 job gần nhất.

**Chuyển repo trong Stash, Tag và Logs** (giống Branch):

- **Thanh chọn repo:** nằm trên cùng mỗi trang, ghi `REPO 2/5 · ● api` kèm trạng thái.
- **Stash và Tag:**
  - `[` / `]` sang repo trước/sau, `e` hoặc click vào thanh để mở danh sách chọn repo (gõ để lọc);
  - chuyển repo xong, Workspace cũng chọn repo đó, nên các thẻ khác mở đúng repo.
- **Logs:**
  - vị trí đầu tiên là **TẤT CẢ REPO**;
  - `]` từ đó lọc theo repo thứ nhất, `[` ở repo thứ nhất quay về tất cả;
  - `r` mở danh sách, có thêm mục "Tất cả repo" (`e` của Logs vẫn là "Chỉ lỗi").

**Bảng chi tiết của Stash và Tag** (bộ icon có trang trí; `classic` giữ dạng chữ 1.x):

- **Tag:**
  - tên và loại (annotated tím, lightweight mờ), message in đậm;
  - các trường canh cột: commit vàng, đối tượng, ngày `2026-11-09 11:49`, người tạo;
  - mục **LỊCH SỬ HEAD**: `✓` khi HEAD chứa tag, `← HEAD +N` ở tag gần HEAD nhất;
  - mục **REMOTE**: mỗi remote một dòng, `✓` xanh (đã push), `≠` vàng (khác bản local), `·` (chưa có), `✗` đỏ (không đọc được).
- **Stash:**
  - tên, số file, message;
  - nhánh cyan, ngày, tác giả, commit;
  - mục **FILE**: file đã theo dõi `•`, file mới `+ … mới`.
- **Cuối bảng:** các phím của trang, tự xuống dòng theo chiều rộng.
- **Bảng xem trước (diff, `c` của Tag) có màu:** tiêu đề file in đậm, `@@` cyan, dòng thêm/bớt xanh/đỏ. Mỗi commit hiện SHA vàng, ngày mờ, tác giả tím.

**Thẻ Stash (`3`):**

![Thẻ Stash: danh sách stash và mục ÁP DỤNG dự báo xung đột](screenshots/stash.png)

- **Danh sách:** stash của repo đang chọn. Với bộ icon có trang trí, mỗi dòng là message (in đậm khi lưu trên nhánh đang mở), tuổi (`5p trước`) và số file (`2f`); **`⚠`** vàng khi working tree đang sửa file nào đó của stash. `classic` giữ dạng `stash@{0} · message · N file`.
- **Bảng chi tiết:** nhánh lúc lưu, ngày, tác giả và danh sách file, gồm cả file mới. Enter xem diff.
- **Mục ÁP DỤNG** (dự báo trước khi apply):
  - `✓ Lưu trên nhánh đang mở`, hoặc `○ Lưu trên feature/x, đang mở dev`;
  - `✓ An toàn` khi working tree không sửa file nào của stash; ngược lại `⚠ N file đang sửa cũng có trong stash: apply có thể xung đột`, kèm gợi ý commit/stash chúng trước hoặc `b` tạo branch từ stash. Các file đó có `⚠` trong mục FILE.
- **Chưa có stash:** bảng chi tiết giải thích stash dùng làm gì, liệt kê file đang thay đổi và các phím để tạo stash.
- **Stash nhanh (`s` ở đây, `Z` ở Workspace):** lưu mọi thay đổi kèm file mới với tên tự đặt (`WIP dev: a.rs, b.rs +3`), không qua menu và ô nhập tên. Vẫn có preview và xác nhận (`y`); preview ghi tên stash. Working tree sạch thì chỉ báo trên dòng trạng thái.
- **Lưu stash (`n` ở đây, `S` trong working tree):**
  - chọn lưu gì: tất cả (kèm file mới), tất cả nhưng giữ phần đã stage trong working tree (`--keep-index`), chỉ phần đã stage (`--staged`), hoặc chỉ các file đang chọn trong working tree;
  - tên được gợi ý dạng `WIP dev: a.rs, b.rs +3`.
- **Áp dụng:** `a` apply, `p` pop. Preview báo trước những file HEAD đã đổi kể từ lúc lưu stash (có thể xung đột), hoặc xác nhận sẽ áp dụng sạch.
- **Tạo branch:** `b` tạo branch mới tại commit gốc của stash, áp dụng stash lên đó rồi xóa stash (`git stash branch`).
- **Xóa:** `d` drop, vẫn phải xác nhận.
- **Esc** không rời thẻ.

Trong màn hình job (chỉ còn mở từ các luồng nội bộ), ↑↓/j/k hoặc click chọn job; Enter/nhấp đúp mở dialog chi tiết. Esc/chuột phải đóng dialog về đúng dòng đã chọn, không chuyển sang Workspace. Home/End và PageUp/PageDown di chuyển trong danh sách; lựa chọn gắn với job đang đọc khi danh sách có thêm tác vụ.

Kết nối remote được kiểm tra bằng `git ls-remote`, timeout 15 giây cho mỗi remote. Danh sách hiển thị `online`, `offline`, `local`, `đang kiểm tra` hoặc `lỗi repo`; màn hình `i` cho biết thời điểm kiểm tra và lỗi chi tiết. Đây là kiểm tra quyền đọc remote, không xác nhận quyền push. Tác vụ không yêu cầu đăng nhập qua prompt; dùng credential helper/SSH agent đã cấu hình.

Theo chế độ đã chọn, worker **chỉ chạy trong phiên TUI**. Khi nhấn `q`/`Ctrl+C`, ứng dụng dừng các việc dừng được (kiểm tra kết nối, fetch), chờ việc đang ghi hoàn tất, lưu metadata/log rồi dừng worker. Bạn có thể dùng `w`, `l`, `i` và điều hướng trong lúc tác vụ đang chạy. Khi một worker bị lỗi bất ngờ, ứng dụng không tự chạy lại thao tác ghi Git.

## Khi một thao tác đang chạy

Dòng trạng thái ở mọi trang ghi cùng một kiểu:

```text
⣷ Fetch mọi repo  ━━━━━━━━────────  2/4  web, docs  3s                    Esc dừng
```

- **Trái sang phải:** tên việc, thanh tiến độ, số repo đã xong, repo đang chạy, thời gian. Một repo thì không có thanh.
- **Dòng repo ở Workspace:** `đang chờ`, `đang fetch`/`đang pull`/`đang merge`, `xong` hoặc `lỗi`. Hộp thoại đang mở hiện cùng dòng này ở chỗ hàng nút.
- **Trang đang đọc dữ liệu:** khung ghi "Đang đọc …"; bạn vẫn chuyển trang, đổi repo và di chuyển được.
- **`Esc` (hoặc click `Esc dừng`):**
  - fetch, đồng bộ, pull all và xem trước merge dừng ngay, nhánh local giữ nguyên;
  - merge dừng sau nhánh đang merge: phần đã merge được giữ, repo quay về nhánh đang làm;
  - không có `Esc dừng` nghĩa là đang ở bước không nên cắt ngang (push, ghi nhánh), việc sẽ tự chạy xong.
- **Kết quả:** dòng xanh `✓` khi xong, dòng vàng `■` khi đã dừng, hộp đỏ khi lỗi. Hộp lỗi ghi tên việc, cách xử lý với các lỗi hay gặp, rồi tới thông báo của Git.

## Luồng đồng bộ và merge

`m`, `b` và `B` mở bảng **CHỌN NHÁNH ĐÍCH** trước khi làm gì khác. Dòng đầu, **Đích theo cấu hình**, giữ nhánh đích riêng của từng repo (`target` hoặc nhánh đích trong Thông tin repo), nên nhấn `Enter` ngay là chạy như trước. Các dòng sau là nhánh local không protected của các repo đang merge, kèm số repo có nhánh đó khi merge nhiều repo; dòng cuối cho nhập tên nhánh khác. Nhánh chọn ở đây chỉ dùng cho lượt merge này, không đổi cấu hình. Khi chọn một nhánh khác đích theo cấu hình (ví dụ `release` trong khi đích là `dev`), nhánh đích theo cấu hình cũng thành nhánh nguồn nếu nó có commit mà nhánh được chọn chưa có, vì nó chứa những gì các lượt merge trước đã gom về; preview liệt kê nó như mọi nhánh nguồn khác. Repo không có nhánh đó (sau khi sync và tạo nhánh local từ remote) báo lỗi ở bước lập kế hoạch và không repo nào bị merge. `Esc` đóng bảng, chưa sync gì.

1. Kiểm tra tất cả repo được chọn có working tree sạch, không detached HEAD và không có merge/rebase/cherry-pick đang chờ.
2. Chạy **`git fetch --all --prune`**. Remote được cấu hình `skipFetchAll` hoặc clone chỉ fetch một nhánh cũng được fetch bổ sung toàn bộ `refs/heads/*`. Với clone có refspec hẹp, ứng dụng thêm wildcard fetch refspec vào `.git/config` để các nhánh mới có upstream hợp lệ.
3. Đồng bộ mọi nhánh local có upstream remote. Nhánh chưa có upstream được ghép với nhánh remote cùng tên. Chỉ fast-forward; giữ nguyên các commit local đang ahead. Nếu phân kỳ hoặc upstream đã bị xóa, dừng và báo lỗi trước khi cập nhật các local ref của repo đó.
4. Tạo local branch cho nhánh remote còn thiếu và đặt upstream (bỏ qua bước này khi tắt `import remote` / `importRemoteBranches: false`). Nếu nhiều remote có cùng tên nhánh, ưu tiên `origin`; nếu không có `origin`, yêu cầu bạn chọn upstream thủ công. Mỗi local branch chỉ theo dõi một upstream.
5. Dự báo xung đột bằng `git merge-tree` (không đụng vào working tree, index hay ref). Không có xung đột thì đi thẳng tới preview ở bước 6. Có xung đột thì chỉ một hộp **DỰ BÁO XUNG ĐỘT** hiện ra, thay cho preview: từng nhánh sẽ xung đột kèm file của nó, số nhánh merge sạch, và các lựa chọn chạy merge luôn: **Merge tất cả, dừng ở xung đột để xử lý**; **Chỉ merge N nhánh không xung đột** (nhánh xung đột để lại, thông báo cuối ghi tên); khi lượt có từ 2 repo, **Merge tất cả, repo nào xung đột thì abort và bỏ qua repo đó**. Esc hủy, chưa merge gì.
6. Mở preview các nhánh nguồn và số commit chưa có trong nhánh đích. Mặc định chọn các local branch trừ nhánh đích và hai nhánh protected `main`/`master`. Lần đầu đọc một repo, mọi nhánh không protected **có commit chưa có trong nhánh đích** được chọn. Nhánh mà nhánh đích đã chứa (cùng SHA hoặc đã merge) hiện mờ với `✓ đã có trong đích`, xếp cuối danh sách và không bao giờ tự được chọn. Khi nhánh đó có commit mới, nó được xét như nhánh mới. Sau đó, nhánh mới tạo local được tự chọn, còn nhánh mới có upstream remote (như nhánh sync vừa import) **không** được tự chọn để bạn xem lại trước; bật `auto-select new` (`autoSelectNewBranches: true`) để tự chọn như trước. Nhánh protected không bao giờ được chọn.
7. Sau khi nhấn `y`, kiểm tra lại các commit trong preview, chặn cả nguồn/đích protected, chuyển sang nhánh đích của từng repo và merge lần lượt theo tên nhánh. Bỏ qua nhánh đã nằm trong lịch sử nhánh đích. Nhánh đích phải tồn tại local hoặc được tạo từ remote trong bước sync.

Fast-forward các nhánh không đang checkout dùng `git update-ref` kèm kiểm tra SHA cũ; nhánh đang checkout dùng `git merge --ff-only`. Đây là cách cập nhật tương đương phần fast-forward của `git pull --ff-only`, đồng thời không cần lần lượt checkout mọi nhánh. Nhánh cần cập nhật hoặc nhánh đích đang mở ở worktree khác sẽ bị chặn.

**Sync thực sự cập nhật các nhánh local trước khi mở preview.** Đóng preview không hoàn tác bước sync. Batch chạy tuần tự; khi một repo lỗi, các repo đã đồng bộ/merge thành công trước đó được giữ nguyên.

Sau khi merge, repo ở lại nhánh đích. Luồng sync/merge không tự push, stash, rebase hoặc force-reset. Không chạy thao tác Git ghi dữ liệu từ ứng dụng khác vào cùng repo khi tác vụ đang chạy. Git hooks của repo vẫn chạy bình thường. Git dùng credential helper/SSH agent hiện có; terminal prompt bị tắt để tránh treo TUI. Chỉ thêm repo mà bạn tin cậy.

**Về nhánh cũ sau merge** (Settings, `returnAfterMerge`, mặc định BẬT): merge xong, mỗi repo quay lại nhánh bạn đang làm trước khi merge (cây làm việc phải sạch). Nếu merge dừng vì xung đột, repo ở lại nhánh đích để xử lý hoặc `A` để abort. Tắt tùy chọn để giữ cách cũ: ở lại nhánh đích sau merge.

Nếu bật **ask push merge all** (`askPushAfterMergeAll: true`), sau khi toàn bộ Merge all (`B`) thành công, chương trình mở dialog hỏi push **nhánh đích riêng của từng repo vừa merge**, kể cả repo không được tích. Preview ghi rõ repo, branch, SHA, remote, đích và URL push; mặc định chọn Hủy, nhấn `y` hoặc chọn nút Push để chấp nhận. Esc/chuột phải bỏ qua push và giữ merge ở local. Merge đơn (`m`), batch được tích (`b`) hoặc merge lỗi không mở dialog này.

[Xem dialog xác nhận Push nhánh đích sau Merge all](screenshots/merge-push.png).

Ưu tiên remote upstream của nhánh đích; nếu chưa có upstream, dùng remote duy nhất hoặc `origin`. Thiếu remote/phạm vi không rõ thì báo merge đã thành công nhưng chưa push. Trước push, kiểm tra lại tất cả preview; thay đổi phát hiện ở bước kiểm tra chung sẽ dừng trước repo đầu tiên. Từng repo được kiểm tra lại khi gửi. Push tuần tự, không force, không gửi kèm tag và luôn chặn main/master; lỗi ở giữa giữ các repo đã push thành công và báo số repo đã gửi. Có thể dùng `P` trong Workspace để tạo preview mới cho repo còn lại.

## Xử lý xung đột

Trước khi merge, ứng dụng dự báo xung đột cho từng nhánh nguồn (bước 5 ở trên). Dự báo dựa trên `git merge-tree` nên hook, driver merge riêng hoặc thay đổi xảy ra sau lúc đó có thể làm kết quả thật khác dự báo.

Khi merge dừng vì xung đột, hộp **XUNG ĐỘT KHI MERGE** (tiêu đề đỏ) hiện ngay, không phải hộp lỗi chung. Hộp ghi repo, `nhánh nguồn → nhánh đích`, các file xung đột, nhánh đã merge xong (giữ nguyên) và nhánh chưa merge, bản ours là nhánh đích còn bản theirs là nhánh nguồn. Ba lựa chọn:

- **Giải quyết xung đột ngay:** mở danh sách file xung đột của repo đó.
- **Hủy merge này:** `git merge --abort` sau một hộp xác nhận; các merge đã xong trước đó vẫn giữ.
- **Để sau:** repo giữ trạng thái đang merge.

Repo đang merge dở luôn hiện rõ ở Workspace (bộ icon có trang trí): dòng repo ghi `đang merge · 1 xung đột` màu đỏ, overview ghi `⚠ đang merge feature/x · 1 file xung đột  z giải quyết · A hủy`, dòng phím đưa **`z` Giải quyết xung đột** và **`A` Hủy merge** lên đầu. Bộ `classic` vẫn ghi `MERGE_HEAD` như bản 1.x.

Giải quyết trong danh sách xung đột (`z` khi repo đang merge mở thẳng danh sách này):

1. Chọn file. Khung chi tiết cho biết bản ours (HEAD, nhánh đích) và theirs (nhánh nguồn), số khối xung đột và khối đầu tiên với hai phía.
2. **`o`** giữ bản HEAD (ours) hoặc **`t`** giữ bản của nhánh nguồn (theirs) cho cả file rồi stage; hoặc **`e`** sửa tay trong editor rồi **`s`** stage. Dòng phím ghi tên nhánh của từng phía.
3. Khi file xung đột cuối cùng đã stage, ứng dụng tự hỏi **Hoàn tất merge (tạo merge commit)**; hook của repo vẫn chạy. Hoặc **`m`** lúc nào cũng được: menu chỉ có **Hoàn tất merge** và **Hủy merge** khi đang merge (rebase/cherry-pick có thêm bỏ qua commit, bisect có good/bad/skip/reset).
4. Merge commit tạo xong mà lượt merge trước còn nhánh hoặc repo chưa chạy, ứng dụng hỏi **Merge tiếp phần còn lại**: đồng bộ lại rồi mở preview cho phần chưa merge.

`o` và `t` cũng dùng được cho file xung đột trong working tree (`z` khi không đang merge). Có thể xử lý bằng Git bên ngoài và tải lại bằng `r`. Nếu local/remote phân kỳ, xử lý bằng Git theo quy trình của dự án trước khi đồng bộ lại.

## Working tree và workflow nâng cao

Từ Workspace hoặc Branch, dùng **`z`** mở working tree, **`S`** stash, **`G`** reflog, **`W`** worktrees, **`U`** submodules, **`T`** tags. Mỗi danh sách hỗ trợ `/` tìm kiếm, Enter xem chi tiết và Esc/chuột phải trở về đúng màn hình trước.

![Working tree với danh sách file và diff](screenshots/working-tree.png)

| Ngữ cảnh | Thao tác |
| --- | --- |
| Working tree | `Space` chọn nhiều file; `s` stage, `u` unstage file đã chọn hoặc file hiện tại; `v` đổi diff working tree/index |
| Bỏ thay đổi | `d` đưa file đã chọn về bản ở HEAD (file mới chưa theo dõi bị gỡ). Thay đổi không bị xóa mà được cất vào stash `Kapybara Git: discarded changes`, lấy lại được ở trang Stash; từ chối file đang xung đột |
| Ignore | `i` trên file chưa theo dõi (`??`): thêm đúng đường dẫn đó vào `.gitignore` (cần commit) hoặc `.git/info/exclude` (chỉ máy này) |
| Stage từng phần | `h` chọn hunk, xem số dòng rồi stage toàn hunk hoặc dải dòng thay đổi; binary/untracked dùng stage file |
| Commit | `c` nhập message, xem preview rồi `y`; chỉ commit phần staged, giữ Git hooks |
| Stash | Trong working tree dùng `S` lưu stash; trong danh sách: `n` lưu, `a` apply, `p` pop, `d` drop sau xác nhận, `R` đổi tên (stash lên đầu danh sách, nội dung giữ nguyên) |
| Xung đột | `o` giữ bản ours, `t` giữ bản theirs cho file đang chọn rồi stage (cả trong working tree); khi rebase, ours là nhánh đang rebase lên. Stage file xung đột cuối cùng của một merge thì ứng dụng hỏi hoàn tất; hoặc `m` |
| Reflog | Enter xem commit; `b` tạo branch phục hồi từ SHA đã chọn, không reset working tree |
| Worktrees | Enter mở repo tương ứng, `n` tạo, `d` xóa sau kiểm tra; chặn worktree chính/đang mở/khóa/protected hoặc có file thay đổi, kể cả file ignored |
| Submodules | Enter mở như repo; `u` cập nhật submodule đã chọn, không cập nhật đệ quy hoặc ghi đè dữ liệu chưa lưu |

Trong Branch, **`Space`** ở cột BRANCHES checkout branch đang chọn: branch local thì `git switch`, nhánh remote như `origin/x` thì tạo branch local `x` theo dõi nó (đã có `x` thì chuyển sang `x`). Thay đổi chưa commit đi theo; Git từ chối khi chúng bị ghi đè, không dùng force. Checkout chạy được cả khi đang ở nhánh protected hoặc detached HEAD, vì nó không ghi vào nhánh đang đứng.

**`M`** ở cột BRANCHES (nút **Merge / rebase / checkout** ở dòng phím) mở menu của branch: merge branch đó vào branch hiện tại (menu ghi rõ `Merge A vào B`), rebase branch hiện tại lên nó, checkout, đặt hoặc bỏ upstream (chỉ đổi cấu hình theo dõi), hoặc chỉ xem lịch sử của branch đó (`a` trở lại graph chung). Ở cột commit, **`M`** mở cherry-pick, revert, rebase, squash/fixup, bisect và các thao tác sửa lịch sử local:

- **Reword:** nhập tiêu đề mới, phần thân message giữ nguyên. Commit cuối chỉ đổi message (file chưa commit không bị đưa vào); commit cũ hơn được viết lại bằng interactive rebase, hook vẫn chạy.
- **Drop:** bỏ commit khỏi branch; commit bị bỏ vẫn lấy lại được từ reflog.
- **Đưa commit lên / xuống:** đổi chỗ commit với commit mới hơn hoặc cũ hơn liền kề.
- **Reset mềm / reset:** đưa branch về commit đã chọn, thay đổi của các commit bị gỡ nằm lại trong index (`--soft`) hoặc working tree (`--mixed`). Không có `--hard`.

Các thao tác viết lại lịch sử (reword commit cũ, drop, đổi chỗ, squash/fixup, reset) từ chối khi commit liên quan đã có trên upstream: dùng revert thay thế.

Ngoài ra **`M`** ở cột commit mở cherry-pick, revert, rebase, squash/fixup hoặc bisect theo commit được chọn. Preview liệt kê commit/file bị ảnh hưởng, kiểm tra lại HEAD và dữ liệu trước khi thực hiện. Rebase/squash/fixup chỉ nhận lịch sử tuyến tính và từ chối đoạn có merge commit. Trong working tree/xung đột, **`m`** chọn continue/skip/abort hoặc đánh dấu good/bad/skip/reset bisect. Xung đột giữ trạng thái Git để xử lý; pop stash lỗi không tự xóa stash. Không có reset hard, force push hoặc tự retry thao tác ghi.

Các thao tác ghi branch/index/working tree đều chặn `main`, `master` và danh sách bảo vệ bổ sung; riêng checkout sang branch khác vẫn chạy để rời nhánh protected, còn đặt upstream chỉ chặn khi chính branch đó được bảo vệ. Đọc diff hoặc chọn commit không stage/checkout/stash. Preview cũ bị từ chối khi trạng thái Git thay đổi. Reflog không bảo đảm khôi phục mọi nội dung chưa commit hoặc đảo ngược thao tác remote.

## Công cụ tùy chọn và chẩn đoán

- **Mở thư mục repo:** nhấn `O`, click **O Thư mục** ở footer, chọn **Mở thư mục repo** trong menu Enter hoặc tìm trong Ctrl+P. Windows mở File Explorer bằng thao tác mở thư mục mặc định của hệ điều hành và nhận kết quả trước khi báo thành công; Linux có desktop dùng `xdg-open`. Hỗ trợ đường dẫn có khoảng trắng/ký tự đặc biệt; repo đã di chuyển/xóa hoặc lệnh mở thất bại được báo trong dialog.

  **Linux CLI/SSH:** tự mở shell tương tác tại repo bằng `$SHELL` (hoặc `/bin/sh`), không cần desktop hay `xdg-open`. Gõ `exit` hoặc Ctrl+D để về TUI; ứng dụng khôi phục bàn phím/chuột và đọc lại trạng thái Git. Không tự chạy lệnh Git trong shell. Linux có `DISPLAY`/`WAYLAND_DISPLAY` và không qua SSH dùng `xdg-open`. Đặt `KAPYGIT_FOLDER_MODE=shell` để luôn mở shell, hoặc `KAPYGIT_FOLDER_MODE=desktop` để luôn dùng trình quản lý tệp. Ví dụ: `KAPYGIT_FOLDER_MODE=shell kapygit`. Trên Windows, chế độ `shell` dùng PowerShell hoặc executable tuyệt đối trong `SHELL`.

  [Xem menu mở thư mục repo](screenshots/open-folder.png).
- Trong working tree/xung đột, `e` dùng executable từ `KAPYGIT_EDITOR` (đường dẫn chương trình, không kèm đối số), mặc định Notepad trên Windows hoặc vi trên Unix. `E` trong diff dùng `git difftool`; cài/cấu hình công cụ trước khi dùng.
- Trong Branch, `y` sao chép SHA bằng clipboard hệ điều hành; `B` mở trang tạo GitHub PR theo remote/branch, không tự tạo PR hoặc push.
- `:` trong Workspace/Branch mở custom command. Cấu hình `customCommands` nhận `name`, `executable: "git"`, `args` và `contexts`; hỗ trợ `{sha}`, `{branch}`, `{path}`. Chỉ cho phép nhóm lệnh đọc đã kiểm tra như status/log/show/diff/branch listing; không chạy shell hoặc script tùy ý.
- `D` xem chẩn đoán phiên: số lệnh Git, thời gian job/Git, bộ nhớ và trạng thái worker. `kapygit --diagnostics` xuất JSON môi trường không mở TUI. Log che credential trong URL, token và Authorization.

Menu báo khi thiếu công cụ; clipboard/editor/trình duyệt không bắt buộc để dùng Git local. Theme, keybinding hoặc tích hợp không bỏ qua preview và chính sách bảo vệ.

## Cấu hình, log và biến môi trường

Cấu hình mặc định: `$XDG_CONFIG_HOME/kapybara-git/config.json`, hoặc `~/.config/kapybara-git/config.json`. Có thể ghi đè bằng `KAPYBARA_GIT_CONFIG` hoặc `--config`.

Mỗi lần lưu, ứng dụng khóa file `config.json.lock` cạnh cấu hình, đọc lại cấu hình nếu file đã đổi, áp thay đổi rồi ghi qua file tạm. Nhờ vậy nhiều TUI, `kapygit ai` và `kapygit mcp` cùng lưu một lúc vẫn giữ đủ thay đổi của nhau; tiến trình nào chờ khóa quá 5 giây thì báo lỗi và không ghi. Nếu file cấu hình bị sửa bên ngoài và đang lỗi JSON, ứng dụng từ chối lưu và giữ nguyên file cho tới khi bạn sửa xong.

Bản đổi tên tự dùng lại cấu hình cũ trong thư mục `repo-fleet` nếu cấu hình mới chưa tồn tại, để giữ danh sách repo và log. Biến `REPO_FLEET_CONFIG` cũ vẫn được hỗ trợ; `KAPYBARA_GIT_CONFIG` được ưu tiên khi cả hai cùng được đặt.

```json
{
  "version": 1,
  "repos": ["/home/you/projects/api", "/home/you/projects/web"],
  "target": "dev",
  "metadata": {
    "/home/you/projects/api": {
      "name": "API thanh toán",
      "notes": "Backend thanh toán",
      "addedAt": "2026-11-03T10:00:00.000Z"
    }
  }
}
```

Log có cấu trúc **JSONL** nằm cạnh cấu hình: cấu hình `config.json` dùng thư mục `config.logs/`, cấu hình `my-workspace.json` dùng `my-workspace.logs/`. Mỗi bản ghi có timestamp, session ID, repo, mức `info`/`success`/`error`, loại tác vụ và nội dung. Tất cả worker gửi log về tiến trình TUI để ghi tuần tự. Tự xoay vòng ở khoảng **2 MiB/tệp**, giữ tệp hiện tại và 2 tệp cũ, nạp tối đa 2.000 bản ghi gần nhất vào TUI. Lỗi ghi log được hiển thị; đóng ứng dụng bình thường sẽ chờ ghi xong. Bỏ repo khỏi danh sách không xóa lịch sử log.

Esc đơn chờ 35 ms trên terminal local, 200 ms khi phát hiện SSH; mã CSI/SS3 đang ghép vẫn có thời gian chờ 500 ms riêng để tránh tách mã phím thành ký tự số. Có thể đặt `KAPYGIT_ESCAPE_TIMEOUT_MS` (1–2000 ms) cho kết nối SSH chậm hoặc terminal đặc biệt, ví dụ `$env:KAPYGIT_ESCAPE_TIMEOUT_MS = '300'` trong PowerShell hoặc `KAPYGIT_ESCAPE_TIMEOUT_MS=300 kapygit` trên Linux.
