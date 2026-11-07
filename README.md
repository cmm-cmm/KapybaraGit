# Kapybara Git

**Tiếng Việt** · [English](README.en.md)

Ứng dụng TUI viết bằng TypeScript để quản lý nhiều Git repo, tự đồng bộ tất cả remote và merge các nhánh vào `dev`.

![Dashboard Kapybara Git](docs/dashboard.png)

Ảnh từ TUI chạy với các repo mẫu local. Xem thêm: [Log](docs/logs.png) · [Worker](docs/workers.png) · [Git graph](docs/graph.png) · [Commit và diff theo file](docs/commit.png) · [Settings](docs/settings.png) · [Lọc repo](docs/workspace-filter.png) · English: [Dashboard](docs/dashboard-en.png) · [Branch](docs/graph-en.png) · [Command palette](docs/command-palette.png).

Các ảnh trên được tạo lại bằng `node scripts/screenshots.ts` (cần `tmux` và Playwright): script tự dựng workspace mẫu trong thư mục tạm, chạy TUI thật có màu, rồi chụp bằng Chromium. Dùng `--only dashboard,graph` để chụp một phần.

## Chạy ứng dụng

Yêu cầu **Node.js ≥ 22.18**, **Git ≥ 2.38.2**, npm và terminal hỗ trợ ANSI/UTF-8, tối thiểu 74 × 26 ký tự. Nên dùng cửa sổ 110 × 36 trở lên. Phiên bản ứng dụng hiển thị cạnh tên Kapybara Git và dùng chung giá trị với `--version`.

Tên ứng dụng là **Kapybara Git**, lệnh gọi là **`kapygit`**. Đăng ký lệnh từ thư mục dự án:

```powershell
npm link
kapygit --color
kapygit --help
kapygit --version
kapygit "D:\projects\my-repo"
```

`npm link` liên kết lệnh tới mã nguồn hiện tại; sau đó có thể gọi `kapygit` từ thư mục khác. Nếu terminal chưa nhận lệnh, mở lại terminal và kiểm tra thư mục `npm prefix -g` đã nằm trong PATH. Cũng có thể chạy trực tiếp từ mã nguồn:

```bash
cd kapybara-git
npm start -- --color
```

Trên Windows, nhấp đúp `run.bat` để mở chương trình với màu sắc. Script chạy chương trình từ thư mục dự án nhưng ghi nhớ thư mục bạn gọi nó; cũng có thể dùng `.\run.bat "D:\projects\my-repo"` trong terminal để mở kèm repo. Nhấn `q` để thoát.

**Mở trong thư mục Git.** Khi gọi `kapygit` (hoặc `run.bat`) từ bên trong một repo Git, kể cả thư mục con, chương trình mở thẳng màn hình **2 Branch** của repo đó. Nếu repo chưa có trong Workspace, nó được thêm vào nhưng **không được tích** (không nằm trong `b` · Merge các repo đã chọn; nhấn `Space` ở Workspace để tích). Repo đã có sẵn giữ nguyên trạng thái tích. Thư mục mã nguồn của chính Kapybara Git (`npm start`, nhấp đúp `run.bat`) không tính. Dùng `--workspace` để vẫn mở Workspace; truyền đường dẫn repo, `--scan`, `--logs` hoặc `--settings` cũng giữ cách mở cũ.

Ứng dụng không có dependency runtime. Khi chạy mã nguồn, launcher dùng TypeScript trực tiếp bằng Node; gói cài đặt dùng JavaScript đã biên dịch để chạy được trong `node_modules`. Dùng `npm ci` để cài công cụ phát triển, typecheck và kiểm thử.

Để tạo gói cài đặt: chạy `npm pack`, rồi `npm install -g ./kapybara-git-<phiên bản>.tgz`. Bước `prepack` tự kiểm tra kiểu, sinh tài liệu/schema và build. Bản cài thử được đăng ở **GitHub Releases** của repository: tải `kapybara-git-<phiên bản>.tgz`, cài bằng `npm install -g ./kapybara-git-<phiên bản>.tgz` rồi chạy `kapygit --color`. Gỡ lệnh bằng `npm uninstall -g kapybara-git`. Người bảo trì phát hành bằng cách bump `version`, ghi mục `## <phiên bản>` trong CHANGELOG rồi push tag `v<phiên bản>`: workflow Release kiểm tra, đóng gói và đăng release kèm ghi chú lấy từ CHANGELOG (chạy tay với một tag có sẵn để đăng lại bản cũ). Thư mục `release/` không còn được commit; các gói 1.0.0–1.0.9 vẫn có trong lịch sử git. `npm run package:smoke` tự tạo/cài gói vào thư mục tạm và chạy kiểm thử TUI, không thay đổi bản cài global đang dùng. Trên Linux/macOS có tmux, `npm run acceptance` cài gói trong `release/` vào prefix có khoảng trắng, chạy TUI đã cài trong terminal thật và kiểm tra mở shell/editor/difftool/clipboard/trang PR qua các executable giả lập ghi lại lời gọi, đổi ngôn ngữ, mở từ thư mục con của repo (vào Branch, thêm repo chưa tích), đổi tên hiển thị, thoát và gỡ cài đặt.

Giao diện dùng nền navy, điểm nhấn cyan/tím, thẻ tổng quan, vùng đang chọn được tô nền và màu riêng cho trạng thái Git. Logo chữ **Kapybara Git** in đậm trên một dòng: “Kapybara” chuyển sắc cyan → xanh dương → tím → hồng, “Git” nổi bật bằng vàng ấm. Khung dùng viền nét liền, góc vuông; tiêu đề nằm bên trong để không ngắt đường viền. Phần thông tin repo và nhánh dùng chung đường phân cách. Cửa sổ nhỏ tự chuyển sang header gọn. `--color` bật màu ngay cả khi môi trường đặt `NO_COLOR`; `--no-color` chạy đơn sắc. Có thể mở log bằng `npm run logs -- --color`.

![Logo mới ở chế độ đầy đủ và thu gọn](docs/branding.png)

Thêm repo ngay lúc khởi động hoặc quét thư mục dự án:

```bash
npm start -- /home/you/projects/api /home/you/projects/web
npm start -- --scan /home/you/projects
npm start -- --config ./my-workspace.json
npm run logs
npm run logs -- --config ./my-workspace.json
npm run settings -- --color
npm run settings -- --config ./my-workspace.json
npm start -- --help
```

Danh sách repo, tên hiển thị, ghi chú, thời điểm thêm và lần sync/merge thành công gần nhất được lưu giữa các lần chạy. Cấu hình cũ chỉ chứa đường dẫn vẫn được đọc tự động. Mở ứng dụng sẽ kiểm tra kết nối remote qua worker; đồng bộ bắt đầu khi nhấn `f`, `m`, `b` hoặc `B`.

## Ngôn ngữ / Language

Giao diện hỗ trợ **tiếng Việt** và **English**. Chọn trong Settings (`5` → `n`) và ứng dụng ghi nhớ lựa chọn; chỉ cho một lần chạy thì dùng `npm start -- --lang en` hoặc biến `KAPYGIT_LANG=en` (hai cách này được ưu tiên hơn giá trị đã lưu). Log đã ghi trước đó giữ nguyên ngôn ngữ lúc ghi.

The interface is available in **Vietnamese** and **English**. Pick it in Settings (`5` → `n`) to save it, or use `--lang en` / `KAPYGIT_LANG=en` for a single run.

Khi sửa văn bản giao diện: bọc chuỗi bằng `t('…')` hoặc `` t`…${giá_trị}…` `` (khóa là câu tiếng Việt) và thêm bản dịch vào `src/i18n-en.ts`; `node scripts/i18n-keys.ts --missing` liệt kê khóa còn thiếu, `test/i18n.test.ts` kiểm tra catalog đủ và placeholder khớp.

## Thao tác

| Phím | Chức năng |
| --- | --- |
| `1`, `2`, `3`, `4`, `5` | Chuyển nhanh Workspace / Branch / Logs / Workers / Settings |
| `,` | Mở Settings |
| `/` | Tìm repo trực tiếp: con trỏ nhảy theo từng ký tự (không phân biệt dấu, tìm cả đường dẫn/ghi chú), ↑↓ chuyển kết quả, Enter giữ, Esc quay về repo ban đầu |
| `n`, `N` | Nhảy tới repo cần chú ý kế tiếp / trước đó: có thay đổi, ahead/behind, đang merge/rebase, lỗi đọc hoặc remote offline |
| `V` | Lọc danh sách repo: tất cả → cần chú ý → có thay đổi → lỗi/offline → từng **nhóm** (theo tên); điều hướng chỉ đi trong danh sách đã lọc; bộ lọc được nhớ cho lần mở sau |
| `Ctrl+P` (lần sau) | Tối đa 5 lệnh vừa chạy hiện đầu danh sách với dấu `↺` |
| `Ctrl+P` + gõ tên repo | Dòng `repo` ở cuối danh sách nhảy tới repo đó (Workspace) hoặc chuyển Branch sang repo đó |
| `Ctrl+P` | Tìm lệnh theo ngữ cảnh; gõ tên, dùng ↑↓ và Enter; hiển thị lý do thao tác bị chặn |
| `Enter` | Từ danh sách repo sang Repo overview; Enter tiếp xem chi tiết repo. Ở danh sách branch nguồn, mở thông tin branch |
| `o` | Mở menu thao tác cho repo đang chọn |
| `Tab`, `Shift+Tab`, `←`, `→` | Tab lần lượt Repo → Overview → Branch; Shift+Tab ngược lại. ← chọn repo, → chọn branch |
| `↑`, `↓`, `j`, `k` | Di chuyển |
| `Space` | Chọn/bỏ repo cho batch hoặc nhánh nguồn |
| `v` | Chọn/bỏ tất cả trong cột đang mở |
| `a` | Thêm đường dẫn repo; hỗ trợ `~/...` |
| `s` | Quét thư mục, tối đa 2 cấp, không đi theo symlink |
| `f` | Fetch và đồng bộ tất cả nhánh của repo đang chọn |
| `p`, `P` | Pull fast-forward / Push một branch: danh sách branch dùng dòng đang chọn; danh sách repo/overview dùng HEAD. Có preview và xác nhận; Push chọn remote trước |
| `F` | Fetch tất cả remote của mọi repo, giữ nguyên nhánh local và working tree |
| `m` | Tự sync repo hiện tại, sau đó mở preview merge |
| `b` | Tự sync các repo đã tích, sau đó mở preview merge hàng loạt |
| `B` | Tự sync và preview merge **toàn bộ danh sách**, bao gồm repo không được tích — trừ repo được thêm tự động khi mở trong thư mục Git, cho tới khi bạn tích nó một lần (preview ghi rõ repo bị bỏ qua) |
| `c`, `C` | Kiểm tra kết nối remote của repo hiện tại / toàn bộ danh sách |
| `i` | Chi tiết repo, trạng thái Git, upstream, kết nối và mốc thời gian |
| `e` | Sửa tên hiển thị, ghi chú và **nhóm** (bước thứ ba; trống = không nhóm); `Ctrl+U` xóa ô nhập |
| `E` (Shift+E) | Chỉ đổi tên hiển thị của repo (tối đa 120 ký tự; để trống = tên thư mục). Dùng được trong Workspace, Branch, menu `o` và Ctrl+P; không đổi tên thư mục hay remote |
| `g` | Git graph với danh sách branch local/remote; chọn commit để xem file và diff |
| `O` (Shift+O) | Mở thư mục repo đang chọn bằng trình quản lý tệp của hệ điều hành; dùng được trong Workspace và Branch |
| `w` | Trạng thái worker, heartbeat, hàng đợi, tiến trình và kết quả từng job |
| `y` | Xác nhận thao tác trong hộp thoại |
| `Esc` | Đóng preview/hộp thoại hoặc hủy nhập |
| `t` | Đổi nhánh đích riêng của repo hiện tại; để trống để kế thừa mặc định `dev` |
| `r` | Đọc lại trạng thái Git |
| `x` | Bỏ repo khỏi cấu hình, giữ nguyên thư mục |
| `A` | Xác nhận chạy `git merge --abort` cho repo đang chọn |
| `l`, `L` | Log đã lưu của tất cả repo / repo hiện tại, gồm các phiên trước |
| `?` | Trợ giúp |
| `q`, `Ctrl+C` | Thoát; chờ tác vụ Git đang chạy hoàn tất |

Trong preview/log/graph/worker, dùng `↑`/`↓` hoặc `PageUp`/`PageDown` để cuộn. Git graph hỗ trợ `←`/`→` để cuộn ngang; giữ nguyên hình nhánh và hiển thị SHA, refs, tác giả và ngày commit. Trong màn hình log: `r` đổi phạm vi repo, `e` lọc lỗi, `/` tìm theo nội dung.

Workspace hỗ trợ `Home`/`End` và `PageUp`/`PageDown` trong danh sách đang chọn. Nhấn lặp ←/→ giữ đúng cột; trong Git identity, ← chọn global, → chọn local và ↑/↓ chọn tên/email. Trong Branch và diff, `Tab` đổi cột, ←/→ cuộn ngang.

**Chọn màn hình chính bằng `1`–`5` hoặc click tab.** `Esc` và chuột phải không chuyển giữa Workspace, Branch, Logs, Workers và Settings. Trong Branch, quay lại từ Git Graph sẽ đưa con trỏ về danh sách branch; trong commit và working tree, quay lại từ nội dung chi tiết sẽ về danh sách trước. Nhấn lại ở danh sách màn hình con để về màn hình đã mở nó. Dialog, menu và thông báo lỗi đóng về đúng ngữ cảnh trước đó; tab được tô sáng vẫn là màn hình chính đã chọn.

Trong Workspace, **Enter/nhấp đúp repo → Repo overview → Esc/chuột phải về danh sách repo**, giữ repo đang chọn. Click trực tiếp khung overview để đọc; Enter hoặc `i` xem thông tin đầy đủ, Esc đóng dialog về đúng overview. Khi cửa sổ nhỏ, overview dùng toàn bộ cột phải lúc được chọn. Khung có focus được tô viền cyan; ↑↓, Space và `v` ở overview không thay đổi lựa chọn trong danh sách phía sau. Dùng `o` hoặc nút Menu để mở thao tác repo.

[Xem Repo overview đang có focus và nút quay lại danh sách repo](docs/workspace-focus.png).

[Xem trước Branch khi con trỏ ở Git Graph và nút Esc về danh sách branch](docs/branch-back.png).

Ứng dụng xử lý trọn mã phím ANSI/SS3, CSI-u và Win32/ConPTY, kể cả khi chia nhỏ qua SSH; mã điều khiển không hỗ trợ không được hiểu thành phím chuyển tab. Khi dán từ terminal hỗ trợ bracketed paste, nội dung chỉ đi vào ô nhập/tìm kiếm đang mở; xuống dòng trong nội dung dán không tự xác nhận thao tác.

## Thao tác bằng chuột

Trong terminal hỗ trợ chuột SGR, **chuột trái chọn/thực hiện**, **chuột phải quay lại như Esc**: đóng menu, hủy ô nhập hoặc về danh sách/màn hình con trước. Click tab để chuyển màn hình, click dòng để chọn repo/nhánh. Cả hai danh sách dùng nút **`●` nền xanh** khi đã chọn và **`○` nền xám** khi bỏ qua; click nút hoặc nhấn Space để đổi. Tổng số repo đã chọn nằm cuối danh sách, ví dụ `2/4 repo đã chọn`. Các nhánh vẫn hiển thị dấu `*` cho nhánh hiện tại và số commit ahead/behind hoặc `local`. Nhấp đúp tên repo để chuyển sang overview; dùng `o` mở menu. Nhấp đúp branch/commit trong Branch để mở. Click file trong màn hình commit để xem diff. Cuộn chuột trên từng cột để di chuyển danh sách hoặc cuộn nội dung; các nút ở cuối màn hình cũng click được. Chuột không ghi vào ô nhập liệu. Merge vẫn cần preview và click nút `y xác nhận` hoặc nhấn `y`.

Danh sách repo dùng **chấm màu ngay trước tên**: xanh lá khi sạch/đồng nhất, vàng khi có file thay đổi hoặc ahead/behind, đỏ khi lỗi/đang có Git workflow, xám khi chưa đọc hoặc đang dùng cache. Nút ●/○ trong nền riêng vẫn dùng chọn repo cho batch. Cột bên phải hiển thị **số file thay đổi**, ví dụ `0`, `3`; `—` nếu chưa có dữ liệu. Tính cả staged/unstaged/untracked, mỗi file đổi tên chỉ tính một lần; không tính file ignored. Tên dài được rút gọn để không lấn bộ đếm hay đường viền.

Branch có thay đổi working tree trên HEAD hoặc chưa đồng nhất local/remote dùng tên **đỏ san hô, in đậm**, thống nhất giữa Workspace và màn hình Branch. main/master giữ màu vàng; ký tự L cyan/R tím giữ màu riêng. Thanh chọn repo trong Branch dùng cùng chấm màu và bộ đếm file thay đổi.

[Xem trạng thái repo và số thay đổi](docs/repository-status.png) · [Xem branch có thay đổi](docs/branch-status.png).

**`main` và `master` luôn là nhánh được bảo vệ (read only)**: chỉ xem và pull fast-forward; không được chọn làm nguồn hoặc đích merge. Vì vậy không có thao tác `main → dev` hay `master → dev`. Hai nhánh vẫn hiển thị bình thường với tên và nút chọn màu vàng, không thêm nhãn `PROTECTED`. Space, click và chọn tất cả đều bỏ qua chúng. Branch/commit/diff vẫn xem bình thường. Push chỉ gửi nhánh không được bảo vệ sau preview và xác nhận; cả nhánh local lẫn đích remote đều được kiểm tra. Cấu hình cũ và preview cũ cũng được kiểm tra lại trước khi merge.

Footer là nơi duy nhất liệt kê phím của màn hình đang mở (Workspace, Branch, Commit, Logs, Workers, Settings, Inspector đều lấy từ cùng action registry với Ctrl+P và `?`); panel không lặp lại gợi ý phím. Header hiển thị breadcrumb vị trí, ví dụ `Branch › web › d393460`. Mọi thao tác ghi dùng chung một hộp xác nhận: nút chính ghi rõ hành động (`y · Tạo`, `y · Xóa`, `y · Push`…), `y` xác nhận, Esc/chuột phải hủy; xong việc dòng trạng thái báo `✓`. Thông báo của mọi màn hình hiện trên dòng trạng thái và tự xóa ở phím kế tiếp.

Menu phím tắt chạy từ trái sang phải với khoảng cách gọn, tự xuống dòng khi hết chiều rộng và tự bố trí lại khi đổi kích thước cửa sổ. Nút **Fetch all** (`F`) nằm ngay trong menu. Các tab 1–5 chỉ nằm ở header (click được) nên footer không lặp lại chúng; chiều cao footer giữ nguyên khi đổi cột để bố cục không nhảy. Khung **ACTIVITY** chỉ hiện ở Workspace (5 dòng nội dung khi cửa sổ cao từ 40 dòng, 3 dòng từ 30 dòng); Branch, commit, Logs, Workers và Settings dành chỗ đó cho nội dung, còn dòng trạng thái hiện repo · nhánh và bản ghi log mới nhất (click để mở Logs). Thẻ tổng quan chỉ hiện ở Workspace khi cửa sổ từ 90 × 40; các trường hợp khác dùng header gọn hai dòng.

[Xem trước danh sách repo/branch và các nhóm phím tắt gọn ở cuối màn hình](docs/workspace-branches.png).

## Dialog nhập liệu và xác nhận

Thêm/sửa dữ liệu, chọn thao tác, preview và xác nhận hiển thị trong dialog giữa màn hình. Nền phía sau được làm mờ; click vào nền và phím chuyển tab không tác động xuống màn hình trước. Dialog co giãn theo cửa sổ và hỗ trợ terminal 74×26.

Ví dụ trong **Branch**, nhấn `b` mở ô nhập tên branch mới, kèm repo và commit gốc. Nhập tên rồi Enter hoặc click **Tiếp tục** để xem xác nhận trước khi tạo. Lỗi nhập liệu hiển thị ngay trong dialog và giữ nội dung đã nhập.

![Dialog nhập tên branch mới](docs/dialog-branch.png)

- `Tab` / `Shift+Tab` chuyển giữa ô nhập và các nút. Trong ô nhập: `←`/`→`, `Home`/`End`, Backspace/Delete để sửa; `Ctrl+U` xóa nội dung.
- Dialog xác nhận có nút chính và **Hủy**, mặc định chọn Hủy. `←`/`→` hoặc Tab chọn nút, Enter thực hiện nút đang chọn; `y` xác nhận trực tiếp. Click nút để thao tác bằng chuột.
- `Esc`, chuột phải hoặc nút `×` hủy/đóng dialog. `Ctrl+C` thoát ứng dụng và chờ tác vụ Git đang chạy như bình thường.
- Trong menu: click một dòng để chọn, Enter/nút **Chọn** hoặc nhấp đúp để thực hiện. `↑↓`, PageUp/PageDown và cuộn chuột xem nội dung dài.

Danh sách dialog giữ nguyên vị trí cho đến khi lựa chọn chạm mép khung; vùng click cập nhật theo nội dung cuộn. Nền được giữ yên trong lúc nhập/chọn và làm mới khi đóng dialog. Preview dài tái sử dụng kết quả ngắt dòng; phím nhập và đổi focus được ưu tiên so với cập nhật worker/log. [Ảnh menu đang cuộn](docs/dialog-menu.png).

Merge repo/các repo đã chọn/tất cả repo đều mở [dialog xác nhận merge](docs/dialog-merge.png), hiển thị nhánh nguồn và đích, ví dụ `dev`. Chỉ nút **Merge** hoặc `y` mới thực hiện merge; bước fetch/sync trước preview vẫn hoạt động theo luồng mô tả bên dưới.

## Settings: ứng dụng và danh tính Git

Nhấn **`5`**, **`,`**, chọn Settings trong `Ctrl+P`, hoặc chạy thẳng:

```bash
npm run settings -- --color
```

### Cấu hình ứng dụng

Settings mặc định mở mục **Ứng dụng** (`o`). Dùng ↑↓ để chọn dòng; ←/→ chỉnh số worker hoặc tắt/bật trạng thái. Enter hoặc nhấp đúp để chỉnh các giá trị khác:

| Thiết lập | Thao tác |
| --- | --- |
| `workers` | ←/→ giảm/tăng từ **1–4**, mặc định **2**; `w` nhập số, `+` / `-` hoặc click các nút |
| `default target` | `t` đổi nhánh merge mặc định, ban đầu là **dev** |
| `repo target` | `b` đổi nhánh đích riêng của repo hiện tại; để trống hoặc `u` để kế thừa mặc định |
| `Git cache` | ← tắt, → bật; Enter hoặc `c` đổi trạng thái; mặc định bật |
| `TUI mouse` | ← tắt, → bật; Enter hoặc `m` đổi trạng thái chuột; mặc định bật và áp dụng ngay |
| `protected branches` | `p` hoặc Enter sửa danh sách nhánh bảo vệ, phân cách bằng dấu phẩy; mặc định `main, master` |
| `ask push merge all` | **Mặc định TẮT**. ← tắt, → bật; Enter hoặc `a` đổi trạng thái. Chỉ hỏi push sau Merge all (`B`) thành công |
| `language` | **Tiếng Việt** (mặc định) hoặc **English**. `n`, Enter hoặc ←/→ đổi ngay toàn bộ giao diện, thông báo và log mới (kể cả của worker), rồi lưu vào cấu hình (`"language": "vi" \| "en"`) |
| `auto-select new` | **Mặc định TẮT** (`autoSelectNewBranches`). ← tắt, → bật; Enter đổi trạng thái. Khi tắt, nhánh mới có upstream remote (thường do sync vừa import) hiện trong danh sách nhưng không được tích; bật để tự chọn như trước. Nhánh tạo local vẫn được tự chọn |
| `import remote` | **Mặc định BẬT** (`importRemoteBranches`). ← tắt, → bật; Enter đổi trạng thái. Khi tắt, sync chỉ fast-forward nhánh local đã có, không tạo nhánh local cho nhánh chỉ có trên remote |

[Xem tùy chọn hỏi push trong Settings](docs/merge-push-setting.png).

Khi chuột đã tắt, dùng bàn phím ↑↓ chọn `TUI mouse` rồi → để bật lại, hoặc nhấn `m` trong mục Ứng dụng. Thiết lập chuột được lưu cho lần mở sau.

Nhánh merge đích mặc định và riêng từng repo đều không được là `main` hoặc `master`.

Thiết lập nhánh bảo vệ áp dụng cho tất cả repo và tự lưu cùng cấu hình ứng dụng. Có thể thêm tên khác, ví dụ `release/production`; `main` và `master` luôn được giữ. Nhánh được thêm cũng bị chặn cả nguồn lẫn đích merge. `dev` hoặc `develop` có thể dùng làm nhánh đích nếu không nằm trong danh sách bảo vệ. Khi cửa sổ thấp, dùng ↑↓ hoặc cuộn để tới các mục Settings chưa hiển thị.

Số worker áp dụng ngay. Khi giảm, worker dư hoàn tất job đang chạy rồi dừng; các tác vụ đang chờ vẫn được giữ. Preview merge hàng loạt hiển thị nhánh đích của từng repo.

Cấu hình ứng dụng và ngữ cảnh từng repo tự lưu vào tệp cấu hình: số worker, nhánh đích mặc định/riêng, bật tắt cache và chuột, tên/ghi chú, repo đã tích, các nhánh nguồn đã chọn và repo đang xem. Mở lại chương trình khôi phục những thiết lập này; cấu hình cũ vẫn đọc được.

Cache nằm cạnh cấu hình (`config.json.cache.json`), dùng dữ liệu tối đa 24 giờ để hiển thị nhanh lúc khởi động, sau đó đọc lại Git thực tế. Cache hỏng hoặc hết hạn được bỏ qua. Cache chỉ phục vụ hiển thị; fetch/preview/merge vẫn đọc và kiểm tra Git mới, gồm working tree và SHA của các nhánh trước khi merge.

Trong Settings ứng dụng: **`x`** xuất workspace, **`I`** nhập sau khi kiểm tra và xác nhận, **`s`** lưu preset có tên, **`l`** tải preset, **`K`** đổi phím theo action ID và kiểm tra trùng. Tệp xuất giữ thiết lập ứng dụng/ngữ cảnh repo, không chứa Git identity, credential hay cache kết nối. Bảng [phím tắt](docs/keybindings.md) ghi phím mặc định; [JSON schema](schema/config.schema.json) hỗ trợ chỉnh cấu hình bằng editor.

Nhấn **`v`** mở thiết lập nâng cao: tự refresh **15 giây** mặc định (`0` tắt, hoặc 5–300); auto-fetch mặc định **tắt** (`0`, hoặc 30–3600 giây); theme `dark`/`light`/`contrast`; chiều rộng panel 20–45%; wrap diff. Auto-fetch chỉ cập nhật remote refs. Dữ liệu có thời điểm đọc, refresh giữ mục đang chọn và giữ dữ liệu cũ khi lỗi. Worker gộp lượt đọc trùng, ưu tiên repo đang xem và tuần tự hóa thao tác cùng repo.

![Danh sách repo và cấu hình ứng dụng](docs/workspace-settings.png)

### Git user.name và user.email

Trong Settings, nhấn **`d`** hoặc click **Git identity** để mở cấu hình danh tính; nhấn `o` để quay lại thiết lập ứng dụng.

![Git identity settings](docs/settings.png)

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

Ứng dụng kiểm tra `git --version` **trước khi mở worker, đọc repo hoặc ghi cấu hình ứng dụng**. Nếu không tìm thấy Git trong PATH, terminal sẽ thông báo rõ và hiển thị lệnh cài đặt phù hợp:

- Ubuntu/Debian: `sudo apt install git`.
- Fedora/RHEL: `sudo dnf install git`.
- Arch Linux: `sudo pacman -S git`.
- macOS: `xcode-select --install` hoặc `brew install git`.
- Windows: `winget install --id Git.Git --exact`.

Sau khi cài, kiểm tra bằng `git --version` rồi mở lại ứng dụng. Ứng dụng chỉ hướng dẫn, không tự cài Git. Trường hợp Git có nhưng thiếu quyền chạy hoặc không phản hồi được thông báo riêng. `--help` và `--version` vẫn dùng được khi chưa cài Git.

## Branch và chi tiết commit

Thanh **REPO** trên đầu màn hình dùng chung toàn bộ danh sách Workspace, kể cả repo không tích để merge. Click tên repo hoặc **`e chọn repo`** để mở danh sách, gõ tên/đường dẫn để tìm rồi Enter/nút Chọn. Dùng **`[`** / **`]`** hoặc hai nút trước/sau để chuyển nhanh. Chọn repo trong Branch cũng cập nhật repo đang chọn ở Workspace; bộ lọc branch, commit và vị trí của từng repo được giữ khi quay lại. Chuyển repo chỉ đọc Git, không checkout; nếu tải repo mới lỗi, repo hiện tại vẫn được giữ.

![Chuyển repo trong màn hình Branch](docs/branch-repos.png)

**Commit, pull và push ngay trong Branch:** ở cả cột branch lẫn Git Graph, click **Commit / Stage HEAD** (`C`) để mở working tree của nhánh đang checkout. Xem diff bằng Enter, chọn file bằng Space, `s` stage, `u` unstage, rồi `c` nhập message và xác nhận commit nội dung staged. Esc quay lại từng cấp về Branch; chọn một branch trong danh sách chỉ lọc lịch sử, không đổi nhánh nhận commit.

Chọn một dòng local `L` hoặc `L/R`, dùng **Pull branch** (`f`) để fetch upstream và xem preview trước khi fast-forward đúng branch đó. Local ahead được giữ nguyên; phân kỳ, working tree bẩn, workflow dang dở hoặc branch ở worktree khác sẽ bị chặn. Pull branch khác không checkout. Dùng **Push branch** (`I`, chữ i hoa), chọn remote, kiểm tra branch đích, URL và SHA rồi `y` xác nhận. Push chỉ gửi branch đã chọn, không force hoặc kèm tag; branch mới chưa có upstream được thiết lập sau push. Đích mặc định là upstream trên remote đã chọn, hoặc branch cùng tên. Remote có nhiều URL push cần tách thành các remote riêng để xác nhận từng đích.

`main`, `master` và các branch được bảo vệ chỉ được pull; commit/push bị chặn. Git hoặc remote thay đổi sau preview sẽ yêu cầu xác nhận lại. Các tác vụ chạy trong worker của phiên TUI, ghi log tại màn hình Logs và tự cập nhật graph sau thành công.

![Commit, pull và push tại Branch](docs/branch-transfer.png)

Nhấn **`g` hoặc `2`** từ repo đang chọn. Bên trái là branch local (`L`, cyan), remote (`R`, tím), local/remote đồng nhất (`L/R`), nhánh hiện tại (`HEAD` in đậm màu hồng san hô) và tùy chọn tất cả branch. **Mỗi chữ luôn có màu riêng: L cyan, R tím, kể cả trong dòng gộp L/R**; tên nhánh đồng nhất có màu xanh lá. Màu được giữ cả trên dòng đang chọn. Bên phải là các lane có màu, node commit `●`, merge commit `◆`, SHA, nhãn branch/tag và message. Tag có nhãn **`tag:tên` màu vàng**, tách màu với nhánh. Một commit có nhiều tag sẽ hiển thị đầy đủ các tên trong dữ liệu; tên dài có thể rút gọn theo chiều rộng màn hình.

**Quản lý branch local:** nhấn **`b`** hoặc click **Thêm branch**. Khi focus ở cột branch, branch mới bắt đầu từ tip của branch được chọn; khi focus ở lịch sử, dùng commit đang chọn. Nhập tên, xem SHA gốc rồi nhấn `y` để tạo. Ứng dụng không checkout, không ghi đè nhánh có sẵn và không tự push. Branch mới xuất hiện trong danh sách sau khi tải lại.

Nhấn **`x`** hoặc click **Xóa branch local** để xóa nhánh local đang chọn; tại dòng “Tất cả branch”, một menu cho phép chọn nhánh. Dòng `L/R` chỉ xóa phần local, giữ nguyên nhánh remote; dòng chỉ có `R` không thể xóa bằng nút này. Cần `y` xác nhận. `main`, `master` và các tên bảo vệ trong Settings không thể tạo/xóa; Git cũng chặn xóa nhánh đang checkout, đang dùng ở worktree khác hoặc chưa được merge vào upstream/HEAD. Không có force-delete. Nếu xóa nhánh đang dùng làm bộ lọc Branch, ứng dụng trở về phạm vi tất cả để tiếp tục duyệt.

Khung xem nhanh hiển thị các tag của commit đang chọn. Nhấn **`t`** để xem tên, ref, SHA commit, loại tag (lightweight/annotated), người tạo, thời gian và tóm tắt chú thích nếu có. Tìm commit bằng `/` cũng nhận tên tag. Thao tác này chỉ đọc Git.

Các nút **Tạo tag**, **Xóa tag local**, **Push tag** nằm ở menu cuối Branch và dùng được bằng chuột. Chọn commit rồi nhấn **`c`**, nhập tên tag và chú thích: bỏ trống chú thích để tạo lightweight tag, nhập nội dung để tạo annotated tag không ký. Nhấn **`d`** để chọn tag của commit và xóa ở local; tag trên remote vẫn còn. Nhấn **`p`** để chọn tag rồi chọn remote; màn hình xác nhận hiển thị cả các địa chỉ push. Nếu commit có nhiều tag, danh sách cho phép chọn đúng tag cần thao tác.

Tạo/xóa/push đều có preview và yêu cầu **`y` xác nhận**; `Esc` hoặc chuột phải để hủy. Sau thao tác, Branch tự tải lại và giữ commit đang chọn nếu còn trong phạm vi. Push chỉ gửi tag đã chọn, không force, không gửi branch hoặc tag khác; tag trùng tên ở remote với nội dung khác sẽ báo lỗi. Tag local đã thay đổi sau khi mở Branch cũng bị từ chối xóa/push cho đến khi tải lại. Repo có thay đổi chưa commit vẫn quản lý tag được vì thao tác không sửa HEAD, branch, index hoặc working tree.

Ở bộ lọc **ALL**, local và upstream remote trỏ tới cùng SHA được gộp thành một dòng **`L/R`**. Remote cùng tên ở nơi khác cũng được gộp khi đã khớp; nếu upstream chưa khớp, các dòng vẫn giữ riêng. Khi local chưa đặt upstream, chỉ ghép remote có đúng tên nhánh và SHA. Vẫn tìm được dòng gộp bằng tên remote, ví dụ `origin/dev`. Bộ lọc Local/Remote giữ riêng từng loại; làm mới giữ đúng nhánh đang chọn khi các dòng gộp hoặc tách.

[Xem trước danh sách Branch với nhánh local/remote đồng nhất](docs/graph-branches.png).

Trong Branch, **`R`** đổi tên branch local sau preview, **`i`** xem upstream/worktree, **`T`** mở danh sách tag có tìm kiếm. Branch đang checkout, đang dùng tại worktree khác, tên bảo vệ hoặc tên đích đã tồn tại sẽ bị chặn đổi tên.

Để so sánh: chọn mốc A rồi **`u`**, chọn B rồi **`o`** để xem `A → B`, danh sách file và diff. Ref được chốt thành SHA trước khi đọc; hỗ trợ rename, binary và đường dẫn có khoảng trắng. **`F`** lọc lịch sử theo đường dẫn file; để trống để bỏ lọc. Trong trình xem diff, **`v`** bật word diff, **`E`** mở Git difftool đã cấu hình. Các thao tác duyệt không checkout.

Chọn branch rồi Enter để chỉ xem lịch sử nhánh đó. Dùng Tab chuyển sang graph, ↑↓ chọn commit và Enter mở **trình xem commit/file diff**. Duyệt branch/commit/diff chỉ đọc dữ liệu: chọn branch không checkout, không thay đổi HEAD hay working tree, kể cả repo đang có thay đổi chưa commit. Thao tác ghi branch/tag chỉ chạy sau xác nhận riêng. Header được thu gọn khi đọc graph/diff để dành diện tích cho lịch sử và code.

| Phím trong Branch | Chức năng |
| --- | --- |
| `Tab` | Chuyển cột branch / commit |
| `C` | Working tree của HEAD: xem diff, stage/unstage và commit |
| `f` | Preview và pull fast-forward branch local đang chọn theo upstream |
| `I` | Chọn remote, preview và push branch local đang chọn |
| `↑`/`↓`, `j`/`k` | Chọn branch hoặc commit; bỏ qua các dòng chỉ có đường nối |
| `Enter` | Ở branch: lọc lịch sử; ở commit: mở thông tin và các file thay đổi |
| `a` | Trở về tất cả branch |
| `v` | Lọc danh sách branch: tất cả / local / remote |
| `/` | Tìm tên branch hoặc tìm commit theo SHA, message, tác giả, refs |
| `n`, `N` | Kết quả commit tiếp / trước |
| `←`/`→`, `h`/`l` | Cuộn ngang |
| `PageUp`/`PageDown`, `Home`/`End` | Di chuyển nhanh |
| `+` | Tải thêm lịch sử: ban đầu 200, tối đa 1.000 commit |
| `r` | Tải lại, giữ commit đang chọn khi còn trong phạm vi |
| `t` | Xem thông tin các tag gắn với commit đang chọn |
| `c` | Tạo tag tại commit đang chọn; nhập tên và chú thích tùy chọn |
| `d` | Chọn và xóa tag local của commit đang chọn |
| `p` | Chọn tag và remote để push tag |
| `b` | Tạo branch local từ branch hoặc commit đang chọn theo cột focus |
| `x` | Xóa branch local đang chọn; ở dòng tất cả mở menu chọn nhánh |
| `?` | Trợ giúp riêng cho graph |
| `Esc` | Từ Git Graph về danh sách branch; ở danh sách giữ nguyên màn hình Branch |

### Xem nội dung thay đổi theo file

![Commit và file diff](docs/commit.png)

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

Các tác vụ repo, kiểm tra kết nối, fetch/sync, merge, worker và lỗi được tự động ghi xuống đĩa. Nhấn `l` để mở bảng log hoặc `L` để chỉ xem repo đang chọn. **`npm run logs`** mở thẳng trình xem log và không tự kiểm tra kết nối remote lúc khởi động. Log từ các lần chạy trước được nạp lại.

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
| `s` | Chuyển giữa phiên hiện tại và tất cả phiên |
| `f` | Bật/tắt LIVE; bật lại sẽ trở về log mới nhất |
| `0` | Bỏ toàn bộ bộ lọc |
| `p` | Xem đường dẫn tệp log, dung lượng xoay vòng và trạng thái ghi |
| `Esc` | Đóng chi tiết; ở danh sách giữ nguyên màn hình Logs |

Trong lúc tạm dừng hiển thị, ứng dụng vẫn tiếp tục ghi log xuống đĩa. Khi thoát TUI, ứng dụng chờ ghi log hoàn tất. Lỗi ghi log xuất hiện trong TUI và được báo khi thoát.

## Worker và kết nối Git

Ứng dụng mặc định tạo **2 worker thread trong phiên TUI**, điều chỉnh được **1–4** trong Settings, nhận các job kiểm tra kết nối, fetch/sync, lập kế hoạch merge, merge, abort, graph, tạo/xóa/push tag, commit, file diff và cấu hình danh tính Git. Các job trên cùng một repo chạy tuần tự; các repo khác nhau có thể được kiểm tra đồng thời. `w` hiển thị thread ID, heartbeat, trạng thái `STARTING`/`IDLE`/`BUSY`/`FAILED`, thời gian chạy, bước hiện tại và trạng thái từng job `QUEUED`/`RUNNING`/`SUCCESS`/`FAILED`.

Trong Workers, ↑↓/j/k hoặc click chọn job; Enter/nhấp đúp mở dialog chi tiết. Esc/chuột phải đóng dialog về đúng dòng đã chọn, không chuyển sang Workspace. Home/End và PageUp/PageDown di chuyển trong danh sách; lựa chọn gắn với job đang đọc khi danh sách có thêm tác vụ.

Kết nối remote được kiểm tra bằng `git ls-remote`, timeout 15 giây cho mỗi remote. Danh sách hiển thị `online`, `offline`, `local`, `đang kiểm tra` hoặc `lỗi repo`; màn hình `i` cho biết thời điểm kiểm tra và lỗi chi tiết. Đây là kiểm tra quyền đọc remote, không xác nhận quyền push. Tác vụ không yêu cầu đăng nhập qua prompt; dùng credential helper/SSH agent đã cấu hình.

Theo chế độ đã chọn, worker **chỉ chạy trong phiên TUI**. Khi nhấn `q`/`Ctrl+C`, ứng dụng chờ các job đã nhận hoàn tất, lưu metadata/log rồi dừng worker. Bạn có thể dùng `w`, `l`, `i` và điều hướng trong lúc tác vụ đang chạy. Khi một worker bị lỗi bất ngờ, ứng dụng không tự chạy lại thao tác ghi Git.

## Luồng đồng bộ và merge

1. Kiểm tra tất cả repo được chọn có working tree sạch, không detached HEAD và không có merge/rebase/cherry-pick đang chờ.
2. Chạy **`git fetch --all --prune`**. Remote được cấu hình `skipFetchAll` hoặc clone chỉ fetch một nhánh cũng được fetch bổ sung toàn bộ `refs/heads/*`. Với clone có refspec hẹp, ứng dụng thêm wildcard fetch refspec vào `.git/config` để các nhánh mới có upstream hợp lệ.
3. Đồng bộ mọi nhánh local có upstream remote. Nhánh chưa có upstream được ghép với nhánh remote cùng tên. Chỉ fast-forward; giữ nguyên các commit local đang ahead. Nếu phân kỳ hoặc upstream đã bị xóa, dừng và báo lỗi trước khi cập nhật các local ref của repo đó.
4. Tạo local branch cho nhánh remote còn thiếu và đặt upstream (bỏ qua bước này khi tắt `import remote` / `importRemoteBranches: false`). Nếu nhiều remote có cùng tên nhánh, ưu tiên `origin`; nếu không có `origin`, yêu cầu bạn chọn upstream thủ công. Mỗi local branch chỉ theo dõi một upstream.
5. Mở preview các nhánh nguồn và số commit chưa có trong nhánh đích. Mặc định chọn các local branch trừ nhánh đích và hai nhánh protected `main`/`master`. Lần đầu đọc một repo, mọi nhánh không protected được chọn. Sau đó, nhánh mới tạo local được tự chọn, còn nhánh mới có upstream remote (như nhánh sync vừa import) **không** được tự chọn để bạn xem lại trước; bật `auto-select new` (`autoSelectNewBranches: true`) để tự chọn như trước. Nhánh protected không bao giờ được chọn.
6. Sau khi nhấn `y`, kiểm tra lại các commit trong preview, chặn cả nguồn/đích protected, chuyển sang nhánh đích của từng repo và merge lần lượt theo tên nhánh. Bỏ qua nhánh đã nằm trong lịch sử nhánh đích. Nhánh đích phải tồn tại local hoặc được tạo từ remote trong bước sync.

Fast-forward các nhánh không đang checkout dùng `git update-ref` kèm kiểm tra SHA cũ; nhánh đang checkout dùng `git merge --ff-only`. Đây là cách cập nhật tương đương phần fast-forward của `git pull --ff-only`, đồng thời không cần lần lượt checkout mọi nhánh. Nhánh cần cập nhật hoặc nhánh đích đang mở ở worktree khác sẽ bị chặn.

**Sync thực sự cập nhật các nhánh local trước khi mở preview.** Đóng preview không hoàn tác bước sync. Batch chạy tuần tự; khi một repo lỗi, các repo đã đồng bộ/merge thành công trước đó được giữ nguyên.

Sau khi merge, repo ở lại nhánh đích. Luồng sync/merge không tự push, stash, rebase hoặc force-reset. Không chạy thao tác Git ghi dữ liệu từ ứng dụng khác vào cùng repo khi tác vụ đang chạy. Git hooks của repo vẫn chạy bình thường. Git dùng credential helper/SSH agent hiện có; terminal prompt bị tắt để tránh treo TUI. Chỉ thêm repo mà bạn tin cậy.

**Về nhánh cũ sau merge** (Settings, `returnAfterMerge`, mặc định BẬT): merge xong, mỗi repo quay lại nhánh bạn đang làm trước khi merge (cây làm việc phải sạch). Nếu merge dừng vì xung đột, repo ở lại nhánh đích để xử lý hoặc `A` để abort. Tắt tùy chọn để giữ cách cũ: ở lại nhánh đích sau merge.

Nếu bật **ask push merge all** (`askPushAfterMergeAll: true`), sau khi toàn bộ Merge all (`B`) thành công, chương trình mở dialog hỏi push **nhánh đích riêng của từng repo vừa merge**, kể cả repo không được tích. Preview ghi rõ repo, branch, SHA, remote, đích và URL push; mặc định chọn Hủy, nhấn `y` hoặc chọn nút Push để chấp nhận. Esc/chuột phải bỏ qua push và giữ merge ở local. Merge đơn (`m`), batch được tích (`b`) hoặc merge lỗi không mở dialog này.

[Xem dialog xác nhận Push nhánh đích sau Merge all](docs/merge-push.png).

Ưu tiên remote upstream của nhánh đích; nếu chưa có upstream, dùng remote duy nhất hoặc `origin`. Thiếu remote/phạm vi không rõ thì báo merge đã thành công nhưng chưa push. Trước push, kiểm tra lại tất cả preview; thay đổi phát hiện ở bước kiểm tra chung sẽ dừng trước repo đầu tiên. Từng repo được kiểm tra lại khi gửi. Push tuần tự, không force, không gửi kèm tag và luôn chặn main/master; lỗi ở giữa giữ các repo đã push thành công và báo số repo đã gửi. Có thể dùng `P` trong Workspace để tạo preview mới cho repo còn lại.

## Xử lý xung đột

Ứng dụng dừng ngay khi merge bị xung đột, giữ trạng thái Git và hiển thị các tệp cần xử lý. Toàn bộ batch còn lại sẽ dừng.

- Chọn repo báo `MERGE_HEAD`, nhấn `A`, rồi `y` để hủy merge đang chờ. Các merge thành công trước đó vẫn được giữ.
- Hoặc nhấn `z` mở working tree, `f` mở danh sách xung đột, `e` sửa file bằng editor, `s` stage file đã giải quyết, rồi `m` chọn tiếp tục workflow. Có thể xử lý bằng Git bên ngoài và tải lại bằng `r`.
- Nếu local/remote phân kỳ, xử lý bằng Git theo quy trình của dự án trước khi đồng bộ lại.

## Working tree và workflow nâng cao

Từ Workspace hoặc Branch, dùng **`z`** mở working tree, **`S`** stash, **`G`** reflog, **`W`** worktrees, **`U`** submodules, **`T`** tags. Mỗi danh sách hỗ trợ `/` tìm kiếm, Enter xem chi tiết và Esc/chuột phải trở về đúng màn hình trước.

![Working tree với danh sách file và diff](docs/working-tree.png)

| Ngữ cảnh | Thao tác |
| --- | --- |
| Working tree | `Space` chọn nhiều file; `s` stage, `u` unstage file đã chọn hoặc file hiện tại; `v` đổi diff working tree/index |
| Stage từng phần | `h` chọn hunk, xem số dòng rồi stage toàn hunk hoặc dải dòng thay đổi; binary/untracked dùng stage file |
| Commit | `c` nhập message, xem preview rồi `y`; chỉ commit phần staged, giữ Git hooks |
| Stash | Trong working tree dùng `S` lưu stash; trong danh sách: `n` lưu, `a` apply, `p` pop, `d` drop sau xác nhận |
| Reflog | Enter xem commit; `b` tạo branch phục hồi từ SHA đã chọn, không reset working tree |
| Worktrees | Enter mở repo tương ứng, `n` tạo, `d` xóa sau kiểm tra; chặn worktree chính/đang mở/khóa/protected hoặc có file thay đổi, kể cả file ignored |
| Submodules | Enter mở như repo; `u` cập nhật submodule đã chọn, không cập nhật đệ quy hoặc ghi đè dữ liệu chưa lưu |

Trong Branch, **`M`** mở cherry-pick, revert, rebase, squash/fixup hoặc bisect theo commit được chọn. Preview liệt kê commit/file bị ảnh hưởng, kiểm tra lại HEAD và dữ liệu trước khi thực hiện. Rebase/squash/fixup chỉ nhận lịch sử tuyến tính và từ chối đoạn có merge commit. Trong working tree/xung đột, **`m`** chọn continue/skip/abort hoặc đánh dấu good/bad/skip/reset bisect. Xung đột giữ trạng thái Git để xử lý; pop stash lỗi không tự xóa stash. Không có reset hard, force push hoặc tự retry thao tác ghi.

Các thao tác ghi branch/index/working tree đều chặn `main`, `master` và danh sách bảo vệ bổ sung. Đọc diff hoặc chọn commit không stage/checkout/stash. Preview cũ bị từ chối khi trạng thái Git thay đổi. Reflog không bảo đảm khôi phục mọi nội dung chưa commit hoặc đảo ngược thao tác remote.

## Công cụ tùy chọn và chẩn đoán

- **Mở thư mục repo:** nhấn `O`, click **O Thư mục** ở footer, chọn **Mở thư mục repo** trong menu Enter hoặc tìm trong Ctrl+P. Windows mở File Explorer bằng thao tác mở thư mục mặc định của hệ điều hành và nhận kết quả trước khi báo thành công; macOS dùng Finder qua `open`. Hỗ trợ đường dẫn có khoảng trắng/ký tự đặc biệt; repo đã di chuyển/xóa hoặc lệnh mở thất bại được báo trong dialog.

  **Linux CLI/SSH, macOS qua SSH:** tự mở shell tương tác tại repo bằng `$SHELL` (hoặc `/bin/sh`), không cần desktop hay `xdg-open`. Gõ `exit` hoặc Ctrl+D để về TUI; ứng dụng khôi phục bàn phím/chuột và đọc lại trạng thái Git. Không tự chạy lệnh Git trong shell. Linux có `DISPLAY`/`WAYLAND_DISPLAY` và không qua SSH dùng `xdg-open`; macOS tại máy dùng Finder, `KAPYGIT_FOLDER_MODE=shell` để mở shell thay vào đó. Đặt `KAPYGIT_FOLDER_MODE=shell` để luôn mở shell, hoặc `KAPYGIT_FOLDER_MODE=desktop` để luôn dùng trình quản lý tệp. Ví dụ: `KAPYGIT_FOLDER_MODE=shell kapygit`. Trên Windows, chế độ `shell` dùng PowerShell hoặc executable tuyệt đối trong `SHELL`.

  [Xem menu mở thư mục repo](docs/open-folder.png).
- Trong working tree/xung đột, `e` dùng executable từ `KAPYGIT_EDITOR` (đường dẫn chương trình, không kèm đối số), mặc định Notepad trên Windows hoặc vi trên Unix. `E` trong diff dùng `git difftool`; cài/cấu hình công cụ trước khi dùng.
- Trong Branch, `y` sao chép SHA bằng clipboard hệ điều hành; `P` mở trang tạo GitHub PR theo remote/branch, không tự tạo PR hoặc push.
- `:` trong Workspace/Branch mở custom command. Cấu hình `customCommands` nhận `name`, `executable: "git"`, `args` và `contexts`; hỗ trợ `{sha}`, `{branch}`, `{path}`. Chỉ cho phép nhóm lệnh đọc đã kiểm tra như status/log/show/diff/branch listing; không chạy shell hoặc script tùy ý.
- `D` xem chẩn đoán phiên: số lệnh Git, thời gian job/Git, bộ nhớ và trạng thái worker. `kapygit --diagnostics` xuất JSON môi trường không mở TUI. Log che credential trong URL, token và Authorization.

Menu báo khi thiếu công cụ; clipboard/editor/trình duyệt không bắt buộc để dùng Git local. Theme, keybinding hoặc tích hợp không bỏ qua preview và chính sách bảo vệ.

## Cấu hình và kiểm thử

Cấu hình mặc định: `$XDG_CONFIG_HOME/kapybara-git/config.json`, hoặc `~/.config/kapybara-git/config.json`. Có thể ghi đè bằng `KAPYBARA_GIT_CONFIG` hoặc `--config`.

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

```bash
npm ci
npm run check
npm run package:smoke
```

`npm run generate` sinh lại schema và cheatsheet từ định nghĩa ứng dụng. `npm run build` tạo JavaScript phân phối; không cần build khi chạy mã nguồn. `npm run benchmark -- --out docs/benchmark.md` đo Branch/render/worker trên repo tổng hợp; xem [số đo và môi trường](docs/benchmark.md). Có thể dùng `node --cpu-prof src/cli.ts --color` để profile phiên riêng.

`npm run benchmark:tui` đo Esc trên cả năm màn hình, từ lúc gửi phím tới frame TUI nhận được. [Kết quả đo](docs/tui-performance.md): trung vị giảm từ khoảng 512 ms xuống 45 ms trên máy Windows thử nghiệm. Giao diện gộp thông báo vẽ trùng, chỉ ghi các dòng thay đổi và chờ terminal nhận tiếp dữ liệu khi bộ đệm đầy. Không đọc Git khi chỉ đổi focus/quay lại.

Thêm `-- --dialogs` để đo nhập liệu/menu/preview và số byte ANSI. Bản 1.0.6 cập nhật vùng ký tự thay đổi, gộp thông báo nền theo nhịp 16 ms và ưu tiên thao tác người dùng. Trên máy thử, gõ trong dialog giảm khoảng 75% thời gian tới frame; một phím thêm ký tự gửi 163 thay cho 579 byte có màu. Xem phương pháp và giới hạn trong [báo cáo hiệu năng](docs/tui-performance.md).

Bản 1.0.7 giữ danh sách Workspace/Branch/Logs đứng yên khi con trỏ còn trong vùng nhìn thấy; chỉ cuộn ở mép, giữ đúng lựa chọn khi click. Tái sử dụng dữ liệu đã nhóm/lọc cho TUI; đọc HEAD và số file trong một lệnh status, gom kiểm tra đường dẫn operation và ưu tiên job độc lập. `npm run benchmark:processing` đo Git và dựng màn hình trên repo 1.001 branch; `npm run benchmark:tui -- --navigation --branches 1000` đo phím và menu qua CLI thật. Xem [số đo trước/sau và cách lặp lại](docs/processing-performance.md), [ảnh cuộn Branch](docs/branch-scroll.png).

Bản 1.0.8 bổ sung ghi/đọc log theo lô, lưu ngữ cảnh repo ít sao chép hơn và băm untracked theo lô khi kiểm tra preview. Inspector/Commit chỉ cuộn ở mép; Inspector bỏ xử lý tìm kiếm thừa khi truy vấn rỗng và tái sử dụng các dòng preview. `npm run benchmark:storage -- --out .git/storage.json` đo trên fixture riêng gồm 1.000 repo cấu hình, 600 file và 2.000 mục Inspector; cần chạy `npm run build` trước.

Bản 1.0.9 thêm giao diện song ngữ tiếng Việt/English (đổi trực tiếp trong Settings, `--lang` hoặc `KAPYGIT_LANG`), thống nhất xác nhận/thông báo/footer giữa các màn hình, tìm repo trực tiếp (`/`, Ctrl+P), nhảy tới repo cần chú ý (`n`/`N`) và lọc repo (`V`). Sau mỗi thao tác chỉ đọc lại repo vừa bị ghi; preview Merge all trên fixture 40 repo × 60 branch giảm từ 16,1 s xuống 3,1 s. Sửa so sánh đường dẫn worktree trên Windows (tên rút gọn 8.3).

Esc đơn chờ 35 ms trên terminal local, 200 ms khi phát hiện SSH; mã CSI/SS3 đang ghép vẫn có thời gian chờ 500 ms riêng để tránh tách mã phím thành ký tự số. Có thể đặt `KAPYGIT_ESCAPE_TIMEOUT_MS` (1–2000 ms) cho kết nối SSH chậm hoặc terminal đặc biệt, ví dụ `$env:KAPYGIT_ESCAPE_TIMEOUT_MS = '300'` trong PowerShell hoặc `KAPYGIT_ESCAPE_TIMEOUT_MS=300 kapygit` trên Linux.

CI cấu hình Windows/Linux với Node 22.18/24 và job Git 2.38.2; workflow đóng gói chỉ tạo artifact sau kiểm tra, không tự publish. E2E gửi phím/chuột vào tiến trình CLI, chờ busy/idle rồi kiểm tra cả màn hình và trạng thái Git, gồm hủy xác nhận và chuyển tab khi job đang chạy.

Kiểm thử tích hợp tạo bare remote, clone, commit và worktree trong thư mục tạm. Bao gồm Git/merge, metadata/log, worker, graph, commit/diff, cấu hình danh tính Global/Local/include, tính kế thừa và trường hợp không có Git hoặc Git không chạy được. Các kiểm thử cấu hình global dùng `GIT_CONFIG_GLOBAL` trỏ tới tệp tạm trong tiến trình riêng, không sửa cấu hình global thật của người chạy. Không cần tài khoản GitHub hoặc kết nối mạng để chạy tests.

Mã nguồn: `src/git.ts` xử lý Git, `src/git-graph.ts` đọc graph/commit/diff, `src/git-identity.ts` quản lý tên/email, `src/git-runtime.ts` kiểm tra Git; `src/store.ts` lưu thông tin repo; `src/journal.ts` lưu log; `src/pool.ts`, `src/worker.ts`, `src/work.ts` điều phối worker; `src/screen.ts`, `src/views.ts` và các tệp `*-view.ts` dựng giao diện; `src/cli.ts` điều khiển TUI (phím của từng màn hình nằm trong `promptKeys`, `workspaceKeys`, `graphKeys`, `commitKeys`, `settingsKeys`); `src/cli-args.ts` đọc tham số dòng lệnh, `src/startup.ts` tìm repo khi mở trong thư mục Git, `src/repo-state.ts` quyết định bộ lọc/repo cần chú ý/tên hiển thị, `src/merge-preview.ts` dựng preview merge.

Xem [changelog](CHANGELOG.md), [phím tắt](docs/keybindings.md) và [đề xuất cải tiến tham khảo LazyGit](docs/de-xuat-cai-tien-lazygit.md), gồm checklist triển khai P0–P2, bằng chứng kiểm tra và các bước nghiệm thu còn mở.
