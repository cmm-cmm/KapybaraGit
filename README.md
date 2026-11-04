# Kapybara Git

Ứng dụng TUI viết bằng TypeScript để quản lý nhiều Git repo, tự đồng bộ tất cả remote và merge các nhánh vào `dev`.

![Dashboard Kapybara Git](docs/dashboard.png)

Ảnh từ TUI chạy với các repo mẫu local. Xem thêm: [Log](docs/logs.png) · [Worker](docs/workers.png) · [Git graph](docs/graph.png) · [Commit và diff theo file](docs/commit.png) · [Settings](docs/settings.png).

## Chạy ứng dụng

Yêu cầu **Node.js ≥ 22.18**, npm, Git và terminal hỗ trợ ANSI/UTF-8, tối thiểu 74 × 26 ký tự. Nên dùng cửa sổ 110 × 36 trở lên. Phiên bản ứng dụng hiển thị cạnh tên Kapybara Git và dùng chung giá trị với `--version`.

```bash
cd kapybara-git
npm start -- --color
```

Trên Windows, nhấp đúp `run.bat` để mở chương trình với màu sắc. Script luôn chạy từ thư mục dự án; cũng có thể dùng `.\run.bat "D:\projects\my-repo"` trong terminal để mở kèm repo. Nhấn `q` để thoát.

Ứng dụng không có dependency runtime, chạy trực tiếp TypeScript bằng Node. Dependencies phát triển đã được cài trong workspace này. Trên máy khác, dùng `npm ci` nếu muốn chạy typecheck và kiểm thử.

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

## Thao tác

| Phím | Chức năng |
| --- | --- |
| `1`, `2`, `3`, `4`, `5` | Chuyển nhanh Workspace / Logs / Graph / Workers / Settings |
| `,` | Mở Settings |
| `Ctrl+P` | Mở menu lệnh chung; dùng ↑↓ và Enter để thực hiện |
| `Enter` | Mở menu thao tác cho repo đang chọn |
| `Tab`, `←`, `→` | Chuyển cột repo / nhánh |
| `↑`, `↓`, `j`, `k` | Di chuyển |
| `Space` | Chọn/bỏ repo cho batch hoặc nhánh nguồn |
| `v` | Chọn/bỏ tất cả trong cột đang mở |
| `a` | Thêm đường dẫn repo; hỗ trợ `~/...` |
| `s` | Quét thư mục, tối đa 2 cấp, không đi theo symlink |
| `f` | Fetch và đồng bộ tất cả nhánh của repo đang chọn |
| `F` | Fetch tất cả remote của mọi repo, giữ nguyên nhánh local và working tree |
| `m` | Tự sync repo hiện tại, sau đó mở preview merge |
| `b` | Tự sync các repo đã tích, sau đó mở preview merge hàng loạt |
| `B` | Tự sync và preview merge **toàn bộ danh sách**, bao gồm repo không được tích |
| `c`, `C` | Kiểm tra kết nối remote của repo hiện tại / toàn bộ danh sách |
| `i` | Chi tiết repo, trạng thái Git, upstream, kết nối và mốc thời gian |
| `e` | Sửa tên hiển thị và ghi chú; `Ctrl+U` xóa ô nhập |
| `g` | Git graph với danh sách branch local/remote; chọn commit để xem file và diff |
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

## Thao tác bằng chuột

Trong terminal hỗ trợ chuột SGR, **chuột trái chọn/thực hiện**, **chuột phải quay lại như Esc**: đóng menu, hủy ô nhập hoặc về màn hình trước. Click tab để chuyển màn hình, click dòng để chọn repo/nhánh. Cả hai danh sách dùng nút **`●` nền xanh** khi đã chọn và **`○` nền xám** khi bỏ qua; click nút hoặc nhấn Space để đổi. Tổng số repo đã chọn nằm cuối danh sách, ví dụ `2/4 repo đã chọn`. Các nhánh vẫn hiển thị dấu `*` cho nhánh hiện tại và số commit ahead/behind hoặc `local`. Nhấp đúp repo đang chọn để mở menu thao tác; nhấp đúp branch/commit trong Graph để mở. Click file trong màn hình commit để xem diff. Cuộn chuột trên từng cột để di chuyển danh sách hoặc cuộn nội dung; các nút ở cuối màn hình cũng click được. Chuột không ghi vào ô nhập liệu. Merge vẫn cần preview và click nút `y xác nhận` hoặc nhấn `y`.

Danh sách repo dành cột riêng cho tên và trạng thái: `[OK]` sạch, `[MOD]` có thay đổi, `[ERR]` lỗi hoặc đang có thao tác Git, `[...]` chưa đọc trạng thái, `[CACHE]` dữ liệu lưu từ lần trước đang được kiểm tra lại. Tên dài được rút gọn để không lấn trạng thái hay đường viền.

**`main` và `master` luôn là nhánh được bảo vệ (read only)**: chỉ xem và pull fast-forward; không được chọn làm nguồn hoặc đích merge. Vì vậy không có thao tác `main → dev` hay `master → dev`. Hai nhánh vẫn hiển thị bình thường với tên và nút chọn màu vàng, không thêm nhãn `PROTECTED`. Space, click và chọn tất cả đều bỏ qua chúng. Graph/commit/diff vẫn xem bình thường. Chương trình không push bất kỳ nhánh nào. Cấu hình cũ và preview cũ cũng được kiểm tra lại trước khi merge.

Menu phím tắt chạy từ trái sang phải với khoảng cách gọn, tự xuống dòng khi hết chiều rộng và tự bố trí lại khi đổi kích thước cửa sổ. Nút **Fetch all** (`F`) nằm ngay trong menu. Khung **ACTIVITY** phía trên menu luôn có ít nhất **5 dòng nội dung**.

[Xem trước danh sách repo/branch và các nhóm phím tắt gọn ở cuối màn hình](docs/workspace-branches.png).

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

Khi chuột đã tắt, dùng bàn phím ↑↓ chọn `TUI mouse` rồi → để bật lại, hoặc nhấn `m` trong mục Ứng dụng. Thiết lập chuột được lưu cho lần mở sau.

Nhánh merge đích mặc định và riêng từng repo đều không được là `main` hoặc `master`.

Thiết lập nhánh bảo vệ áp dụng cho tất cả repo và tự lưu cùng cấu hình ứng dụng. Có thể thêm tên khác, ví dụ `release/production`; `main` và `master` luôn được giữ. Nhánh được thêm cũng bị chặn cả nguồn lẫn đích merge. `dev` hoặc `develop` có thể dùng làm nhánh đích nếu không nằm trong danh sách bảo vệ. Khi cửa sổ thấp, dùng ↑↓ hoặc cuộn để tới các mục Settings chưa hiển thị.

Số worker áp dụng ngay. Khi giảm, worker dư hoàn tất job đang chạy rồi dừng; các tác vụ đang chờ vẫn được giữ. Preview merge hàng loạt hiển thị nhánh đích của từng repo.

Cấu hình ứng dụng và ngữ cảnh từng repo tự lưu vào tệp cấu hình: số worker, nhánh đích mặc định/riêng, bật tắt cache và chuột, tên/ghi chú, repo đã tích, các nhánh nguồn đã chọn và repo đang xem. Mở lại chương trình khôi phục những thiết lập này; cấu hình cũ vẫn đọc được.

Cache nằm cạnh cấu hình (`config.json.cache.json`), dùng dữ liệu tối đa 24 giờ để hiển thị nhanh lúc khởi động, sau đó đọc lại Git thực tế. Cache hỏng hoặc hết hạn được bỏ qua. Cache chỉ phục vụ hiển thị; fetch/preview/merge vẫn đọc và kiểm tra Git mới, gồm working tree và SHA của các nhánh trước khi merge.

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
| `Esc` | Hủy nhập hoặc quay lại workspace |

Tên và email không được rỗng; email được kiểm tra định dạng và tên hỗ trợ Unicode. Git tự ghi các khóa vào đúng phạm vi qua cơ chế khóa config của Git. Ứng dụng không ghi danh tính Git vào JSON quản lý repo. Những cấu hình Git khác được giữ nguyên. Nếu có `include`/`includeIf` hoặc cấu hình riêng ghi đè, xem mục **Nguồn** và **Effective identity**. Thay đổi cấu hình được ghi log theo tên khóa và phạm vi, không chép giá trị tên/email vào log.

### Khi máy chưa có Git

Ứng dụng kiểm tra `git --version` **trước khi mở worker, đọc repo hoặc ghi cấu hình ứng dụng**. Nếu không tìm thấy Git trong PATH, terminal sẽ thông báo rõ và hiển thị lệnh cài đặt phù hợp:

- Ubuntu/Debian: `sudo apt install git`.
- Fedora/RHEL: `sudo dnf install git`.
- Arch Linux: `sudo pacman -S git`.
- macOS: `xcode-select --install` hoặc `brew install git`.
- Windows: `winget install --id Git.Git --exact`.

Sau khi cài, kiểm tra bằng `git --version` rồi mở lại ứng dụng. Ứng dụng chỉ hướng dẫn, không tự cài Git. Trường hợp Git có nhưng thiếu quyền chạy hoặc không phản hồi được thông báo riêng. `--help` và `--version` vẫn dùng được khi chưa cài Git.

## Git graph, branch và chi tiết commit

Nhấn **`g` hoặc `3`** từ repo đang chọn. Bên trái là branch local (`L`), remote (`R`), nhánh hiện tại (`HEAD`) và tùy chọn tất cả branch. Bên phải là các lane có màu, node commit `●`, merge commit `◆`, SHA, nhãn branch/tag và message. Khi cửa sổ đủ cao, phần xem nhanh phía dưới hiển thị tác giả, ngày, parents và refs của commit đang chọn.

Ở bộ lọc **ALL**, local và upstream remote trỏ tới cùng SHA được gộp thành một dòng **`L/R`**. Remote cùng tên ở nơi khác cũng được gộp khi đã khớp; nếu upstream chưa khớp, các dòng vẫn giữ riêng. Khi local chưa đặt upstream, chỉ ghép remote có đúng tên nhánh và SHA. Vẫn tìm được dòng gộp bằng tên remote, ví dụ `origin/dev`. Bộ lọc Local/Remote giữ riêng từng loại; làm mới giữ đúng nhánh đang chọn khi các dòng gộp hoặc tách.

[Xem trước danh sách Graph với nhánh local/remote đồng nhất](docs/graph-branches.png).

Chọn branch rồi Enter để chỉ xem lịch sử nhánh đó. Dùng Tab chuyển sang graph, ↑↓ chọn commit và Enter mở **trình xem commit/file diff**. Các màn hình này chỉ đọc: chọn branch không checkout, không thay đổi HEAD hay working tree, kể cả repo đang có thay đổi chưa commit. Header được thu gọn khi đọc graph/diff để dành diện tích cho lịch sử và code.

| Phím trong Git graph | Chức năng |
| --- | --- |
| `Tab` | Chuyển cột branch / commit |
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
| `?` | Trợ giúp riêng cho graph |
| `Esc` | Quay lại workspace |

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
| `Esc`, `Backspace` | Quay lại graph, giữ commit và phạm vi branch đang xem |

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
| `Esc` | Quay lại dashboard |

Trong lúc tạm dừng hiển thị, ứng dụng vẫn tiếp tục ghi log xuống đĩa. Khi thoát TUI, ứng dụng chờ ghi log hoàn tất. Lỗi ghi log xuất hiện trong TUI và được báo khi thoát.

## Worker và kết nối Git

Ứng dụng mặc định tạo **2 worker thread trong phiên TUI**, điều chỉnh được **1–4** trong Settings, nhận các job kiểm tra kết nối, fetch/sync, lập kế hoạch merge, merge, abort, graph, commit, file diff và cấu hình danh tính Git. Các job trên cùng một repo chạy tuần tự; các repo khác nhau có thể được kiểm tra đồng thời. `w` hiển thị thread ID, heartbeat, trạng thái `STARTING`/`IDLE`/`BUSY`/`FAILED`, thời gian chạy, bước hiện tại và trạng thái từng job `QUEUED`/`RUNNING`/`SUCCESS`/`FAILED`.

Kết nối remote được kiểm tra bằng `git ls-remote`, timeout 15 giây cho mỗi remote. Danh sách hiển thị `online`, `offline`, `local`, `đang kiểm tra` hoặc `lỗi repo`; màn hình `i` cho biết thời điểm kiểm tra và lỗi chi tiết. Đây là kiểm tra quyền đọc remote, không xác nhận quyền push. Tác vụ không yêu cầu đăng nhập qua prompt; dùng credential helper/SSH agent đã cấu hình.

Theo chế độ đã chọn, worker **chỉ chạy trong phiên TUI**. Khi nhấn `q`/`Ctrl+C`, ứng dụng chờ các job đã nhận hoàn tất, lưu metadata/log rồi dừng worker. Bạn có thể dùng `w`, `l`, `i` và điều hướng trong lúc tác vụ đang chạy. Khi một worker bị lỗi bất ngờ, ứng dụng không tự chạy lại thao tác ghi Git.

## Luồng đồng bộ và merge

1. Kiểm tra tất cả repo được chọn có working tree sạch, không detached HEAD và không có merge/rebase/cherry-pick đang chờ.
2. Chạy **`git fetch --all --prune`**. Remote được cấu hình `skipFetchAll` hoặc clone chỉ fetch một nhánh cũng được fetch bổ sung toàn bộ `refs/heads/*`. Với clone có refspec hẹp, ứng dụng thêm wildcard fetch refspec vào `.git/config` để các nhánh mới có upstream hợp lệ.
3. Đồng bộ mọi nhánh local có upstream remote. Nhánh chưa có upstream được ghép với nhánh remote cùng tên. Chỉ fast-forward; giữ nguyên các commit local đang ahead. Nếu phân kỳ hoặc upstream đã bị xóa, dừng và báo lỗi trước khi cập nhật các local ref của repo đó.
4. Tạo local branch cho nhánh remote còn thiếu và đặt upstream. Nếu nhiều remote có cùng tên nhánh, ưu tiên `origin`; nếu không có `origin`, yêu cầu bạn chọn upstream thủ công. Mỗi local branch chỉ theo dõi một upstream.
5. Mở preview các nhánh nguồn và số commit chưa có trong nhánh đích. Mặc định chọn các local branch trừ nhánh đích và hai nhánh protected `main`/`master`. Nhánh mới vừa lấy từ remote chỉ tự chọn nếu không thuộc nhóm protected.
6. Sau khi nhấn `y`, kiểm tra lại các commit trong preview, chặn cả nguồn/đích protected, chuyển sang nhánh đích của từng repo và merge lần lượt theo tên nhánh. Bỏ qua nhánh đã nằm trong lịch sử nhánh đích. Nhánh đích phải tồn tại local hoặc được tạo từ remote trong bước sync.

Fast-forward các nhánh không đang checkout dùng `git update-ref` kèm kiểm tra SHA cũ; nhánh đang checkout dùng `git merge --ff-only`. Đây là cách cập nhật tương đương phần fast-forward của `git pull --ff-only`, đồng thời không cần lần lượt checkout mọi nhánh. Nhánh cần cập nhật hoặc nhánh đích đang mở ở worktree khác sẽ bị chặn.

**Sync thực sự cập nhật các nhánh local trước khi mở preview.** Đóng preview không hoàn tác bước sync. Batch chạy tuần tự; khi một repo lỗi, các repo đã đồng bộ/merge thành công trước đó được giữ nguyên.

Sau khi merge, repo ở lại nhánh đích. Ứng dụng không tự push, không stash, không rebase và không force-reset. Không chạy thao tác Git ghi dữ liệu từ ứng dụng khác vào cùng repo khi tác vụ đang chạy. Git hooks của repo vẫn chạy bình thường. Git dùng credential helper/SSH agent hiện có; terminal prompt bị tắt để tránh treo TUI. Chỉ thêm repo mà bạn tin cậy.

## Xử lý xung đột

Ứng dụng dừng ngay khi merge bị xung đột, giữ trạng thái Git và hiển thị các tệp cần xử lý. Toàn bộ batch còn lại sẽ dừng.

- Chọn repo báo `MERGE_HEAD`, nhấn `A`, rồi `y` để hủy merge đang chờ. Các merge thành công trước đó vẫn được giữ.
- Hoặc thoát ứng dụng, chỉnh sửa tệp xung đột, chạy `git add` và `git commit`, rồi mở lại ứng dụng.
- Nếu local/remote phân kỳ, xử lý bằng Git theo quy trình của dự án trước khi đồng bộ lại.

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
```

Kiểm thử tích hợp tạo bare remote, clone, commit và worktree trong thư mục tạm. Bao gồm Git/merge, metadata/log, worker, graph, commit/diff, cấu hình danh tính Global/Local/include, tính kế thừa và trường hợp không có Git hoặc Git không chạy được. Các kiểm thử cấu hình global dùng `GIT_CONFIG_GLOBAL` trỏ tới tệp tạm trong tiến trình riêng, không sửa cấu hình global thật của người chạy. Không cần tài khoản GitHub hoặc kết nối mạng để chạy tests.

Mã nguồn: `src/git.ts` xử lý Git, `src/git-graph.ts` đọc graph/commit/diff, `src/git-identity.ts` quản lý tên/email, `src/git-runtime.ts` kiểm tra Git; `src/store.ts` lưu thông tin repo; `src/journal.ts` lưu log; `src/pool.ts`, `src/worker.ts`, `src/work.ts` điều phối worker; `src/screen.ts`, `src/views.ts` và các tệp `*-view.ts` dựng giao diện; `src/cli.ts` điều khiển TUI.
