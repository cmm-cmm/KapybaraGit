# Changelog

Lịch sử bản TypeScript (1.0.0–1.0.9) nằm trong `CHANGELOG.md` của [cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript).

## 2.7.0 · 2026-12-26

- **Một kiểu loading ở mọi nơi:**
  - Dòng trạng thái, hộp thoại đang mở, dòng repo và khung chưa có dữ liệu dùng chung một spinner và một cách nói. Dòng trạng thái ghi việc đang chạy, thanh tiến độ, `2/4` repo đã xong, repo đang chạy và số giây. Thanh chỉ đi tới, không chạy qua lại.
  - Khi thao tác chạy qua nhiều repo, từng dòng repo ghi `đang chờ`, `đang fetch`, `xong` hoặc `lỗi`.
  - Việc xong trong 150 ms không hiện loading, chỉ hiện kết quả, nên màn hình không nháy.
  - Trang đang đọc ghi "Đang đọc…" thay vì "Repo chưa có commit", "Không có mục phù hợp" hay "(chưa thiết lập)". Bấm phím không làm mất dòng này nữa.
  - Hộp thoại đã bấm chạy hiện tiến độ ở chỗ hàng nút, thay vì đứng yên.
- **`Esc` dừng được việc đang chờ mạng:** fetch, đồng bộ, pull all và xem trước merge dừng ngay; merge nhiều nhánh dừng giữa hai lần merge. Phần đã xong được giữ, repo quay về nhánh đang làm, dòng trạng thái ghi `Đã dừng · 2/4 repo đã xong`. Đang push hoặc đang ghi thì không cho dừng giữa chừng.
- **Kết quả và lỗi nói cùng một kiểu:** xong thì dòng xanh, dừng thì dòng vàng, lỗi thì hộp đỏ có tên thao tác và cách xử lý cho các lỗi hay gặp (mất mạng, sai đăng nhập, repo đang bị khóa, remote có commit mới hơn). Pull all không có gì mới chỉ báo một dòng, không mở hộp thoại.
- **Giao diện dễ hiểu hơn** (các bộ icon có trang trí; `classic` giữ bố cục cũ):
  - Khung **REPO ĐANG CHỌN** có dòng gợi ý bước tiếp theo kèm phím: `3 commit mới trên remote · p pull`, `2 nhánh đã chọn có commit mới · m merge vào dev`…
  - Tiêu đề khung bằng tiếng Việt; góc phải ghi `merge vào dev` thay cho `↳ dev ● LOCAL`; số việc đang chạy chỉ hiện khi có việc.
  - Menu ngắn cao vừa số mục. Preview merge chỉ tô đậm dòng `repo → đích`.
  - Settings có dòng giải thích thiết lập đang chọn; thẻ worker và bảng việc ghi bằng lời.
- **Nhanh và ổn định hơn:**
  - Mở chương trình là dùng được ngay, trong lúc trạng thái các repo còn đang đọc; repo đang chọn được đọc trước.
  - Việc chờ mạng chạy riêng, không chiếm worker: fetch 8 repo song song (remote trả lời sau 1 giây) từ 2,2 còn 1,2 giây.
  - Thoát không chờ remote không trả lời: từ 28,8 giây còn dưới 0,1 giây với 8 repo và remote chậm 10 giây.
  - Chuyển repo bằng `[` `]`, mở diff, tải lại không khóa phím; kết quả của lần đọc cũ không đè lên lần đọc mới.
  - Lúc rảnh, chương trình chỉ thức dậy khi có việc.

## 2.6.0 · 2026-12-23

- **Kiểm tra phiên bản và cập nhật ngay trong Kapybara Git:**
  - Khi có bản mới, header hiện `v2.5.1 ↑ 2.6.0` ở mọi trang. Settings · Ứng dụng có dòng **Phiên bản**: `U` hoặc Enter kiểm tra ngay và cập nhật sau khi bạn đồng ý.
  - Lệnh mới `kapygit update` (`--check` chỉ kiểm tra, `--yes` không hỏi); lệnh AI/MCP `update_plan` và `update_apply`.
  - Bản cài bằng npm toàn máy tự chạy `npm install --global`; file tải từ GitHub Releases được tải lại, đối chiếu SHA-256, chạy thử rồi mới thay. npx, pnpm, Yarn, Bun, Volta, Scoop, Homebrew, Cargo và bản tự build thì hiện đúng lệnh cần chạy, có nút sao chép.
  - Tự kiểm tra mỗi ngày một lần khi TUI đang mở, chỉ đọc danh sách tag công khai trên GitHub và không tự cài. Tắt bằng `←` ở dòng Phiên bản hoặc `"checkUpdates": false`.
  - Các bản từ 2.5.1 trở về trước chưa có chức năng này: cập nhật tay một lần lên 2.6.0, ví dụ `npm install --global kapygit@latest`.

## 2.5.1 · 2026-12-21

- **Siết chặt an toàn thao tác Git:**
  - Nguồn merge từ chối symbolic ref (như `origin/HEAD -> origin/main`) để không lách kiểm tra nhánh bảo vệ.
  - `Squash` và `Fixup` từ chối viết lại commit đã có trên upstream; các lệnh tiếp tục workflow (`Continue`, `Skip`, `Abort`, `Bisect*`) kiểm tra khớp loại workflow đang mở.
  - `Unstage`, `Stash` theo file và `Discard` giữ trọn cả hai phía của file đổi tên đã stage (không tách thành xóa + file mới); `Commit & Push` kiểm tra lại loại thao tác và trạng thái `remote_sha`/`tracking` ngay trước khi push.
- **Tối ưu hiệu năng và xử lý đồng thời:**
  - Danh sách Workspace có bộ lọc không còn sao chép danh sách job của worker pool cho từng repo mỗi khung hình (trên 20 repo, lọc `cần chú ý` không còn chậm hơn chế độ `tất cả`); file watcher bỏ qua gọi `canonicalize` lặp lại khi danh sách repo không đổi.
  - Đọc Git graph bỏ qua lần đọc `status` thừa ngay sau cache miss; đọc tag trên remote chạy như tác vụ mạng (`network = true`) để không khóa thao tác cục bộ; linked worktree dùng chung `change_epoch` theo `common_dir`; `Pull all` chạy song song theo từng repo; `Journal::absorb` bỏ qua đọc lại phần do chính phiên hiện tại ghi.
  - Thêm RAII guard cho `metadata_pending` và `background_reading` để không kẹt nếu task lỗi, cùng cơ chế xả hàng đợi metadata khi đóng ứng dụng.
- **Sửa lỗi và hoàn thiện giao diện TUI / thao tác:**
  - Khung **ACTIVITY** và thanh trạng thái khi click mở đúng thẻ **Logs** (`5`); sửa dòng chân **Settings · Ứng dụng** không bị cắt ở cửa sổ thấp (13–18 dòng); giới hạn cuộn preview ở Stash/Tag/Working; bỏ lặp breadcrumb và gợi ý `Esc quay lại` thừa ở thẻ chính Stash/Tag; bộ icon `ascii` vẽ viền hoàn toàn bằng ký tự ASCII.
  - Tạo tag (`n`) và push tag (`p`) từ thẻ **Tag** quay lại đúng thẻ **Tag**; thẻ `2` mở Branch trực tiếp kể cả khi đổi phím `repo.graph`; thao tác chuột dùng phím gốc không bị xung đột keybinding tùy chỉnh; bộ lọc Workspace bảo vệ repo ẩn khỏi thao tác nhầm và `v` chỉ bật/tắt repo đang hiện.
  - Hộp trợ giúp `?` ở Branch và Commit hỗ trợ gõ lọc trực tiếp; `?` và Command Palette (`Ctrl+P`/`.`) tương thích đúng với trang **Danh tính Git**; bảo vệ xác nhận cho cả phím `Space`; chuẩn hóa dán nhiều dòng và sửa hiển thị đường dẫn thư mục dài trên hộp thoại hẹp.
  - Trên Windows: sửa race khi đọc stdin, đo bộ nhớ RSS trong màn hình chẩn đoán `D`, và đồng bộ `schema/config.schema.json` cùng tài liệu/bản dịch.

## 2.5.0 · 2026-12-19

- **Báo xung đột merge rõ ràng:** merge dừng vì xung đột không còn hiện hộp lỗi chung "Đã dừng · xem chi tiết". Hộp **XUNG ĐỘT KHI MERGE** (tiêu đề đỏ) ghi repo, `nguồn → đích`, file xung đột, nhánh đã merge xong và chưa merge, bản ours/theirs là nhánh nào, kèm ba lựa chọn: giải quyết ngay, hủy merge, để sau.
- **Repo đang merge dở luôn thấy rõ ở Workspace:** dòng repo, dòng nhánh và overview ghi `đang merge feature/x · 1 file xung đột` màu đỏ (thay cho `MERGE_HEAD` và dòng `Merge chưa chạy`), dòng phím đưa `z Giải quyết xung đột` và `A Hủy merge` lên đầu. Bộ icon `classic` giữ chữ của 1.x.
- **Luồng merge gọn hơn, không vòng lại:**
  - Có xung đột dự báo thì chỉ còn một hộp (trước: bảng chọn cách xử lý rồi lại một preview). Hộp liệt kê từng nhánh sẽ xung đột với file, và các lựa chọn chạy merge luôn. Lựa chọn mới **Chỉ merge các nhánh không xung đột** để lại nhánh xung đột; lượt 1 repo không còn bị hỏi "chạy tiếp repo khác".
  - `z` khi repo đang merge mở thẳng danh sách xung đột (trước: `z` rồi `f`). `o`/`t` dùng được cho file xung đột ngay trong working tree; khung chi tiết hiện khối xung đột đầu tiên với hai phía.
  - Stage file xung đột cuối cùng thì ứng dụng tự hỏi **Hoàn tất merge**; hoàn tất xong mà lượt merge còn phần chưa chạy thì hỏi **Merge tiếp phần còn lại** (trước: chạy lại từ đầu `m` → chọn đích → preview).
  - Menu `m` (tiếp tục/hủy) chỉ còn bước hợp với thao tác đang chờ: merge có Hoàn tất / Hủy, không còn lẫn bisect hay bỏ qua commit.
- **Ít tiến trình Git hơn khi merge:** chuẩn bị merge không đọc lại toàn bộ status chỉ để lấy upstream và không kiểm tra working tree sạch hai lần; merge một repo dùng lại lần kiểm tra ngay trước đó (không đọc lại status, không chạy `branch --show-current` và `rev-parse --git-common-dir`; nhánh đang checkout khi merge dừng đọc từ file `HEAD`). Merge 1 repo tới chỗ xung đột từ 45 còn 36 tiến trình Git; trên Windows mỗi tiến trình tốn 40–80 ms. Từ `m` tới khi có merge commit sau một xung đột: 12 phím còn 8.

## 2.4.0 · 2026-12-14

- **Website bố cục mới:** phần đầu chia đôi với khung terminal, lưới tính năng, Merge all theo 3 bước, các màn hình chuyển bằng thẻ (không cần JavaScript), thẻ cách cài đặt, Hỏi đáp gọn hơn và dải kêu gọi cài đặt trước chân trang. Mô tả màn hình Tag và Logs khớp phím 2.3.0.
- **Tên hiển thị của repo dùng ở mọi nơi:** thông báo merge, sync, pull, các lý do từ chối và bảng preview merge dùng tên đã đặt trong chương trình thay cho tên thư mục, kể cả khi đổi tên lúc ứng dụng đang chạy.
- **Bỏ chọn repo là loại khỏi Merge all:** bỏ chọn một repo (Space, `v`) giờ được lưu lại và `B` không còn merge repo đó.
- **Merge all nhanh hơn nhiều:** dự báo xung đột chạy một tiến trình `git merge-tree --stdin` cho cả repo và tính merge base từ một lần `rev-list` (Git ≥ 2.45; bản cũ hơn dùng cách cũ). Trên repo thử 700 nhánh nguồn: chuẩn bị Merge all từ 136 s còn 4,4 s, `merge_plan` từ 89 s còn 2,1 s. Lúc merge bỏ các lệnh kiểm tra lặp lại cho từng nhánh (172 s còn 100 s cho 700 nhánh), và các repo không chung kho Git được merge song song (tối đa 4) khi đã dự báo không xung đột hoặc chọn bỏ qua repo xung đột.
- **Merge trong thẻ Branch dễ tìm:** nút **Merge / rebase / checkout** (`M`) có ở dòng phím của cột BRANCHES; menu ghi rõ `Merge A vào B (branch hiện tại)`.
- **Graph Branch luôn là graph chung của repo:** Enter ở một branch nhảy tới commit mới nhất của nhánh đó thay vì lọc graph chỉ còn nhánh đó; muốn xem riêng một nhánh thì `M` › `Chỉ xem lịch sử của …`.
- **Enter đồng ý ở mọi hộp xác nhận:** nút chính được chọn sẵn, Enter hoặc `y` đồng ý, Esc hoặc `n` hủy. Enter bị bỏ qua trong 300 ms đầu để bấm đúp không vô tình đồng ý.
- Trợ giúp `?` của Branch ghi đúng phím mới (`p` pull, `P` push branch, `K` push tag).
- **Website tự deploy khi merge vào `main`, giống Guinea Note:** site chuyển từ Cloudflare Pages sang Cloudflare Worker với static assets (`wrangler.toml`), deploy bằng Cloudflare Workers Builds nối với repo, không cần token Cloudflare trong GitHub. Bỏ job `site` và biến `SITE_DEPLOY` của workflow Release. Cách thiết lập ở `docs/release.md`, phần 4.
- **Workflow Release:** bước kiểm tra cuối tải cả các archive trong `SHA256SUMS.txt` (trước chỉ tải file checksum nên báo lỗi dù release đúng, và job `npm` bị bỏ qua ở 2.3.0); push lên `main` khi tag đã có mà npm còn thiếu phiên bản đó thì hoàn tất phần npm.

## 2.3.0 · 2026-12-14

- **Menu có icon:** mỗi dòng của menu lệnh (`Ctrl+P`), menu repo (`o`), menu branch/commit (`M`), menu stash, tag, pull, settings… có icon theo việc nó làm (`⋎` merge, `⇣` pull, `⇡` push, `⇅` fetch, `+` thêm, `⨯` xóa…); thao tác xóa hoặc hoàn tác có icon màu đỏ. Phím tắt canh phải, đậm; lệnh đang bị khóa mờ đi và ghi lý do màu vàng; lệnh dùng gần đây ghi `gần đây`. Ô tìm có biểu tượng kính lúp và chữ mờ `gõ để lọc`. Bộ `classic` giữ dạng chữ của 1.x.
- **Tự chuyển sang bộ icon `ascii`** khi chưa chọn bộ nào (trong cấu hình hoặc `KAPYGIT_ICONS`) và terminal không dùng UTF-8 (`LANG=C`, locale Latin-1…) hoặc là console Linux (`TERM=linux`), để không hiện ô vuông thay cho icon.
- **Phím tắt tách khỏi dòng trạng thái:** một đường kẻ ngăn dòng trạng thái với các dòng phím ở cuối màn hình; dòng cuối của panel REPOSITORIES, BRANCHES và COMMIT PREVIEW để trạng thái bên trái, phím bên phải (`Space chọn`, `V lọc`, `m merge`, `t chi tiết tag`), màn hình hẹp vẫn giữ đủ phím.
- **Website ghi Kapybara Git là sản phẩm của Konex Forge** như website Guinea Note: chân trang có dòng `Một sản phẩm của Konex Forge` (bản tiếng Anh `A product of Konex Forge`) dẫn tới konexforge.com, thẻ `author`, dữ liệu có cấu trúc ghi Konex Forge là tác giả và đơn vị phát hành, `llms.txt` ghi `Made by Konex Forge`.

## 2.2.0 · 2026-12-14

- **Các chức năng trong một repo mà lazygit có, Kapybara Git chưa có** (bảng so sánh ở `docs/lazygit.md`). Mọi thao tác có preview, xác nhận, kiểm tra lại trạng thái Git trước khi ghi và lệnh AI qua `operation_plan`/`operation_apply`:
  - **Checkout branch:** `Space` ở cột BRANCHES (hoặc `M`). Nhánh remote như `origin/x` thành branch local `x` theo dõi nó. Chạy được cả khi đang ở nhánh protected hoặc detached HEAD; thay đổi chưa commit đi theo, Git từ chối khi chúng bị ghi đè. Thao tác `checkout {branch}`.
  - **Menu branch (`M` ở cột BRANCHES):** merge branch đang chọn vào branch hiện tại, rebase branch hiện tại lên nó, đặt hoặc bỏ upstream (`set_upstream {branch, upstream}`).
  - **Sửa lịch sử local (`M` ở cột commit):** reword (nhập tiêu đề mới, giữ phần thân; `reword {sha, message, keep_body}`), drop (`drop {sha}`), đưa commit lên/xuống (`move_up`, `move_down`), reset soft/mixed về commit (`reset {sha, mode}`; không có hard). Đều từ chối khi commit liên quan đã có trên upstream.
  - **Working tree:** `d` bỏ thay đổi của file đã chọn bằng cách cất vào stash `Kapybara Git: discarded changes`, lấy lại được ở trang Stash (`discard {paths}`); `i` thêm file chưa theo dõi vào `.gitignore` hoặc `.git/info/exclude` với mẫu khớp đúng đường dẫn (`ignore {path, local}`).
  - **Xung đột:** `o` giữ bản ours, `t` giữ bản theirs của cả file rồi stage (`resolve {path, side}`); file mà một phía đã xóa thì xóa theo.
  - **Stash:** `R` đổi tên stash (`stash_rename {id, sha, message}`); stash lên đầu danh sách, nội dung giữ nguyên.
- **Phát hành tự động như Guinea Note:** merge vào `main` một phiên bản chưa có tag thì workflow Release tự chạy Check, build, tạo tag `v<phiên bản>` qua GitHub API và publish release với ghi chú lấy từ CHANGELOG (trước đây cần push tag bằng tay và release là bản nháp). npm publish khi bật `NPM_PUBLISH`; website deploy lên Cloudflare Pages khi bật `SITE_DEPLOY`. Chạy thử bằng `dry_run`. Hướng dẫn ở `docs/release.md`.

## 2.1.1 · 2026-12-13

- **Publish npm tự động từ GitHub Actions:** từ bản này, job `npm` của workflow Release publish 4 gói (`kapygit` và `@cmm_cmm/kapygit-{linux-x64, linux-arm64, win32-x64}`) bằng trusted publishing (OIDC), không cần token hay mã OTP, và npm tự gắn provenance cho biết gói được build từ commit nào của `cmm-cmm/KapybaraGit`.
- **Trang chủ của gói npm** trỏ tới website <https://kapybara.konexforge.com/> thay vì README trên GitHub.
- **Job `npm` publish đúng thư mục gói:** lệnh `npm publish npm-out/<gói>` bị npm hiểu là repo GitHub `npm-out/<gói>`; workflow, `docs/release.md` và gợi ý của `npm-pack.mjs` nay dùng `./npm-out/<gói>`.

## 2.1.0 · 2026-12-13

Bản phát hành chính thức đầu tiên của dòng 2.x: file chạy cho Linux (x86_64, ARM64) và Windows x86_64 trên GitHub Releases và npm (`npm install -g kapygit`). Repo `cmm-cmm/KapybaraGit` công khai từ ngày này; website ở <https://kapybara.konexforge.com/>.

- **Bỏ hỗ trợ macOS:** Kapybara Git chỉ hỗ trợ Linux và Windows. CI, bản phát hành, gói npm, website và tài liệu không còn macOS; mã nguồn bỏ các nhánh riêng cho macOS (đường dẫn cấu hình MCP của VS Code và Claude Desktop, hướng dẫn cài Git, mở thư mục bằng Finder, clipboard `pbcopy`, các vị trí Git của Homebrew trên macOS và MacPorts).
- **Gói npm `kapygit`:** launcher `npm/kapygit/bin/kapygit.js` chạy file chạy từ một trong 3 gói `@cmm_cmm/kapygit-{linux-x64, linux-arm64, win32-x64}` (npm chỉ cài gói khớp `os`/`cpu`/`libc`), giữ nguyên tham số, terminal và mã thoát, và báo cách sửa khi thiếu gói hoặc nền tảng chưa có bản build. `scripts/release/npm-pack.mjs` tạo 6 gói từ archive của release; job `npm` trong workflow Release luôn tạo artifact `npm-packages` và chỉ publish (trusted publishing; `latest` cho bản chính thức, `next` cho alpha/beta/rc) khi biến repo `NPM_PUBLISH` là `true`. Quy trình ở `docs/release.md`.
- **README:** thêm badge, link website, mục cài qua npm và danh sách tài liệu trong bản tiếng Anh; ghi đúng lúc workflow Check chạy.

## 2.0.0-alpha.4 · 2026-12-13

- **Website giới thiệu trong `site/`:** trang tĩnh HTML/CSS song ngữ (tiếng Việt, English) cho `kapybara.konexforge.com`, kèm canonical, hreflang, Open Graph, JSON-LD, `sitemap.xml`, `robots.txt`, `llms.txt` và cấu hình Cloudflare Pages (`wrangler.toml`, `site/_headers`). `scripts/check-site.py` kiểm tra link, ảnh và dữ liệu có cấu trúc; `scripts/set-site-domain.py` gắn tên miền.
- **Merge all chọn được nhánh đích:** `m`, `b` và `B` mở bảng chọn nhánh đích trước khi sync. Dòng đầu giữ nhánh đích theo cấu hình (nhấn `Enter` là như trước); các dòng sau là nhánh local không protected của các repo đang merge, kèm số repo có nhánh đó; dòng cuối nhập tên nhánh khác. Lựa chọn chỉ dùng cho lượt merge đó, không đổi cấu hình.
- **Merge all vào nhánh khác gồm cả đích theo cấu hình:** khi chọn `release` trong khi đích là `dev`, `dev` cũng được merge vào `release` nếu có commit mà `release` chưa có. Trước đây cột BRANCHES không cho chọn `dev` nên không merge được nó.
- **Dự báo xung đột trước khi merge:** preview ghi các file `git merge-tree` dự báo sẽ xung đột dưới từng nhánh nguồn. Khi có dự báo, bảng **DỰ BÁO XUNG ĐỘT** hỏi dừng cả lượt ở xung đột đầu tiên (như trước) hay bỏ qua repo bị xung đột: abort merge đó, giữ các merge trước của repo và chạy tiếp repo khác. Lệnh AI `merge_plan` trả `conflicts`, `merge_apply` nhận `on_conflict` (`stop` hoặc `skip_repo`).
- **Thao tác merge không còn nhận nhánh protected làm nguồn (F2 trong `docs/audit-2026-12-04.md`):** thao tác `merge {sha, from}` (menu Merge khi pull bị phân kỳ, và `operation_plan`/`operation_apply` của AI) trước đây chỉ kiểm tra nhánh đang checkout, nên merge được `main` vào `dev`. Nay `from` phải là nhánh local hoặc nhánh remote đã fetch đang trỏ đúng vào `sha`, và nhánh đó (kể cả `origin/main`, `origin/master` và nhánh bảo vệ thêm trong Settings) không được protected. Kiểm tra chạy cả lúc lập preview lẫn ngay trước khi ghi.
- **Màn hình của repo B không còn hiện dữ liệu của repo A (F1 trong `docs/audit-2026-12-04.md`):** worker gộp các lượt đọc giống nhau thành một job, nhưng khóa gộp chỉ có loại job, tham số và epoch. Graph hay Inspect của hai repo cùng tham số nhận chung một job và kết quả của repo đầu. Nay khóa gồm cả danh sách repo; đọc giống nhau trên cùng repo vẫn dùng chung một job.
- **Hai tiến trình cùng lưu cấu hình không còn làm mất thay đổi của nhau (F3 trong `docs/audit-2026-12-04.md`):** mỗi lần lưu giữ khóa `config.json.lock` trong suốt bước đọc lại, sửa và ghi, nên TUI, `kapygit ai` và `kapygit mcp` lưu cùng lúc vẫn giữ đủ thay đổi. Mỗi lần ghi dùng file tạm riêng. Hệ điều hành nhả khóa khi tiến trình kết thúc, kể cả khi bị dừng giữa chừng; chờ khóa quá 5 giây thì báo lỗi, không ghi.
- **File cấu hình đang lỗi không còn bị ghi đè (F5):** khi file bị sửa bên ngoài và không đọc được, việc lưu báo lỗi và giữ nguyên file thay vì ghi bản trong bộ nhớ đè lên.
- **Rust tối thiểu là 1.89** (trước là 1.88) để dùng khóa file của thư viện chuẩn (`File::try_lock`), không thêm phụ thuộc.
- **Timeout của Git dừng cả các tiến trình Git đã mở (F4 trong `docs/audit-2026-12-04.md`):** hook, SSH hay alias `!…` còn giữ output không làm lệnh chờ quá timeout nữa. Trên Linux/macOS mỗi lệnh Git chạy trong nhóm tiến trình riêng và timeout dừng cả nhóm; trên Windows dừng cả cây tiến trình bằng `taskkill /T`. Khi Git đã thoát mà tiến trình nó để lại vẫn giữ output, lệnh chờ tới hết timeout rồi dừng chúng và báo timeout. Sau khi dừng, chỉ chờ thêm tối đa 250 ms để lấy output.
- **Số liệu job tính đủ lệnh Git chạy song song (F8 trong `docs/audit-2026-12-04.md`):** các lượt đọc chạy nhiều lệnh Git cùng lúc (Graph, Inspect, trạng thái, ngữ cảnh commit) giờ cộng số lệnh, số lệnh lỗi và thời gian Git của các thread phụ vào job khi gộp kết quả. Trước đây Graph chạy 7 lệnh nhưng job chỉ ghi 1. Hai job chạy cùng lúc không cộng nhầm lệnh của nhau. Số liệu hiện trong màn hình chẩn đoán `D`.
- **Lưu cấu hình, ngữ cảnh và cache không còn chặn phím (F6 trong `docs/audit-2026-12-04.md`):**
  - **Cấu hình và ngữ cảnh** được đọc lại, gộp và ghi trên một thread riêng; các lần lưu vẫn chạy lần lượt theo thứ tự. Trên đĩa chậm (antivirus Windows, ổ mạng), phím vẫn phản hồi trong lúc lưu.
  - **Ngữ cảnh không đổi thì không lưu:** di chuyển con trỏ qua lại hay refresh không còn sao chép và ghi lại cả cấu hình khi các repo được chọn, nhánh được chọn và repo đang mở vẫn như lần lưu trước.
  - **Cache trạng thái** do một thread ghi riêng đảm nhận: luồng giao diện chỉ gửi các repo có trạng thái mới, thread ghi gộp các yêu cầu đến dồn dập thành một lần ghi bản mới nhất. Khi thoát, ứng dụng chờ lần ghi cuối, tối đa 5 giây.
- **Cuộn diff dài ở Stash, Working tree, Reflog… nhẹ hơn (F7 trong `docs/audit-2026-12-04.md`):** mỗi khung chỉ tách và tô màu các dòng preview đang hiện, không còn xử lý cả diff; danh sách được đọc theo vị trí thay vì sao chép mỗi khung. Đo bản release trên Linux, khung 108 × 24: preview 50.000 dòng từ 13,8 ms còn 0,06 ms; danh sách 5.000 mục từ 0,96 ms còn 0,07 ms.
- **Watcher không còn bỏ qua repo nằm dưới thư mục tên `logs`:** reflog và file lock tạm được nhận ra theo đường dẫn bên trong thư mục `.git` của từng repo, nên repo như `…/logs/api` (hay nhánh tên `logs`) lại được cập nhật ngay khi HEAD hoặc refs đổi. Reflog của worktree phụ (`worktrees/<tên>/logs`) vẫn bị bỏ qua như trước.
- **Phụ thuộc:** cập nhật 24 gói lên bản vá tương thích mới nhất còn chạy với Rust 1.88 (ví dụ `notify` 8.2.2, `serde_json` 1.0.157, `regex` 1.13.2). Ba bản lớn `crossterm` 0.29, `notify` 9 (cần Rust 1.91) và `sha2` 0.11 để sau bản phát hành đầu tiên.
- **CI:** workflow `Check` chạy khi mở pull request vào `main` và khi bấm chạy tay, không chạy mỗi lần push. Workflow vẫn đang tắt trên GitHub; cần bật lại trong Actions để có hiệu lực.
- **Workspace nhẹ hơn khi di con trỏ:** đồ thị và stash của repo chỉ được đọc trước khi con trỏ dừng ở repo đó khoảng 150 ms, và không đọc lại repo vừa đọc trong 30 giây. Trước đây mỗi lần di con trỏ chạy khoảng ba lệnh Git (`status`, `stash list` hai lần, `branch --show-current`). Đo với 40 repo, 400 phím j/k: từ khoảng 880 lệnh Git còn khoảng 4, CPU mỗi phím 4,25 ms còn 1,35 ms.
- **Thanh phím dưới cùng vẽ nhanh hơn:** mỗi phím được vẽ và đo một lần cho mỗi khung hình thay vì ba lần (hai lần thử khoảng cách 2 và 3 ô, một lần vẽ thật). Callgrind khi giữ j/k trên 40 repo: phần thanh phím giảm khoảng 66%, toàn bộ thời gian vẽ giảm khoảng 11%.
- **Thanh thẻ ghi đủ tên khi đủ chỗ:** ở 110–120 cột, các thẻ không đang chọn hiện cả tên (Branch, Stash, Tag, Logs, Settings) thay vì chỉ icon. Số đếm phụ ở cuối dòng (`chọn`, `chạy/chờ`) nhường chỗ trước; thẻ chỉ thu gọn còn icon khi không còn chỗ cho `N repo · N online`.
- **Settings gọn hơn:** gợi ý cách đổi giá trị (`← tắt · → bật · Enter đổi` và các gợi ý khác) chỉ hiện trên dòng đang chọn, không lặp trên mọi dòng bật/tắt. Bộ icon `classic` giữ như cũ.
- **Đồ thị Branch chỉ còn commit thật:** không vẽ các commit nội bộ của stash (`WIP on…`, `index on…`, `untracked files on…`). Stash vẫn ở thẻ Stash như cũ.
- **Thẻ worker không còn cắt chữ:** khi thẻ hẹp (ví dụ bốn worker ở 120 cột), dòng heartbeat rút gọn thành `heartbeat 0s · 3 xong` hoặc `0s · 3 xong`, cùng một dạng cho mọi thẻ, thay vì `3 hoàn t…`.
- **Vẽ màn hình nhẹ hơn:** mã màu (escape SGR) của cả 256 màu chữ và nền được dựng sẵn một lần khi chọn theme, thay vì khóa bảng màu, tra bảng và định dạng lại chuỗi mỗi lần tô màu một đoạn chữ. Đo với 40 repo, 400 phím j/k: CPU mỗi phím từ khoảng 4,0 ms còn khoảng 3,45 ms trên `dev`, và từ khoảng 1,08 ms còn khoảng 0,94 ms khi gộp cùng các PR đợt 2. Kết quả trên màn hình không đổi (các golden test giữ nguyên).
- **Phụ thuộc lớn:** `crossterm` 0.28 → 0.29 và `sha2` 0.10 → 0.11 (kéo theo `rustix` 1.x thay cho 0.38). Vẫn chạy với Rust 1.89: 174 test qua trên stable và 1.89, clippy cho Windows (`x86_64-pc-windows-gnu`) sạch. `notify` 9 chưa nâng vì cần Rust 1.91.
- **Trang Branch nhẹ hơn khi di con trỏ:** danh sách nhánh được dùng chung thay vì sao chép lại cả danh sách ở mỗi phím và mỗi khung hình; nhãn nhánh/tag trên commit và dấu nhánh lệch remote chỉ tính lại khi nhánh hoặc tag đổi; dòng chọn repo phía trên chỉ chép các nhánh đang đi trước/sau. Đo 40 repo, 400 phím j/k ở Branch (Linux, bản release): 3,8–4,4 ms còn khoảng 2 ms mỗi phím; callgrind phần vẽ trang Branch giảm khoảng 70%.
- **Thông tin repo từ worker được lưu gộp:** lần kiểm tra kết nối hay sync của nhiều repo báo thông tin từng repo (kết nối, lần sync cuối); trước đây mỗi repo một lần đọc, gộp và ghi lại cả file cấu hình (40 repo là 40 lần ghi). Giờ các thay đổi đến trong lúc một lần lưu đang chạy được lưu chung trong lần kế tiếp.
- **Cache trạng thái ghi thẳng ra chữ:** file cache được viết trực tiếp từ trạng thái các repo, không dựng cây JSON trung gian trước. Nội dung file không đổi (có test so với cách cũ). Đo 40 repo: bộ nhớ đỉnh khoảng 28 MB còn khoảng 20 MB.
- **Bảng phím tắt ghi TRỢ GIÚP và cao hơn:** `?` mở bảng có nhãn **TRỢ GIÚP** thay vì **THÔNG BÁO**. Bảng thông báo và xác nhận hiện tới 24 dòng (trước 14), menu lệnh hiện tới 16 mục (trước 10), vẫn tự thu nhỏ khi cửa sổ thấp. Ở 36 dòng, bảng phím tắt của trang Logs (19 phím) hiện đủ, không phải cuộn.
- **Chọn theme màu ngay trong Settings:** dòng **Theme màu** cuối danh sách Settings · Ứng dụng đổi theme bằng `←`/`→` hoặc `Enter`, áp dụng ngay và tự lưu; dòng hiện tên theme và một dải màu nhấn. Thêm hai theme: `soft` (dịu, nền xám ấm, màu nhấn dịu) và `warm` (ấm, nền giấy màu kem). Trước đây theme chỉ đổi được trong thiết lập nâng cao (`v`) với `dark`, `light`, `contrast`. Bấm nhanh nhiều lần khi ổ đĩa chậm vẫn dừng đúng ở theme chọn sau cùng. Lệnh AI `settings-set` nhận cả `soft` và `warm`.
- **Đồ thị Branch thẳng cột mã commit (bộ icon có trang trí):** Git đẩy dòng commit merge lùi vào xa hơn các commit quanh nó (`◆   0e3ed68`). Nay mã commit của mọi dòng đang hiện bắt đầu cùng một cột.
- **Trang Tag giải thích chữ `A`/`L`:** dòng cuối danh sách ghi thêm `A có chú thích` và `L tag nhẹ` cho các loại tag đang có.
- **Cột TÁC VỤ ở Logs đọc được (bộ icon có trang trí):** tên nội bộ như `connection`, `app`, `worker.stop`, `sync.complete` hiện thành `kết nối`, `chung`, `dừng worker`, `đồng bộ xong`. Tệp log và bộ lọc vẫn dùng tên gốc; tên chưa có nhãn hiện như cũ.
- **Đổi trang ít lệnh Git hơn:** mở lại Stash, Tag và Settings khi repo không đổi dùng kết quả đã đọc (kiểm tra bằng thời điểm sửa các tệp trong `.git`), danh tính Git cũng vậy. Hai lượt đọc `git status` cùng lúc cho một repo dùng chung một lệnh, và trang Stash lấy danh sách tệp đang sửa từ chính lượt đọc đó. Đo trên 40 repo, 10 vòng qua 6 trang: 180 lệnh Git còn 38, mỗi lần đổi trang 8,5–9,0 ms CPU còn 5,7–7,0 ms.
- **Trang Tag không hỏi lại mạng mỗi lần mở:** tình trạng tag trên remote được giữ 1 phút, các remote được hỏi song song. `r` luôn đọc lại; push hoặc xóa tag trên remote xóa kết quả cũ.
- **Fetch, sync và pull all nhanh hơn:** cấu hình fetch của mọi remote đọc bằng một lệnh `git config` thay vì một lệnh mỗi repo, và trạng thái, nhánh đang mở ở worktree, nhánh remote được đọc song song. Đo trên 40 repo: fetch 0,98 → 0,85 giây, sync 2,84 → 2,27 giây, pull all 1,82 → 1,34 giây; mỗi lượt bớt 40 lệnh Git.
- **Tạm dừng làm mới khi cửa sổ terminal ở nền:** với terminal báo focus (chế độ 1004), làm mới định kỳ và auto-fetch dừng khi cửa sổ ở nền; khi quay lại, lần làm mới đã lỡ chạy ngay.
- **Lọc bảng phím tắt khi gõ:** trong bảng `?` của mọi trang, gõ chữ để chỉ giữ các phím và ghi chú chứa chữ đó; không cần gõ dấu (`xoa` tìm được `Xóa stash`, `them` tìm được `Thêm repo`), Backspace xóa chữ cuối. Bảng trống hiện `Không có phím tắt nào khớp.`. Trước đây bảng Workspace dài 68 dòng và phải cuộn.
- **Đồ thị Branch tự tải thêm commit:** cuộn tới commit cuối (`↓`, PgDn hoặc End) tải thêm lịch sử như phím `+` (200 → 400 → 800 → tối đa 1.000), con trỏ giữ ở commit đang đứng. Trước đây cuộn dừng ở commit thứ 200 cho tới khi bấm `+`.
- **Nhãn Stash bằng tiếng Việt:** chân trang và bảng phím tắt ghi **Áp dụng stash**, **Áp dụng rồi xóa stash**, **Xóa stash** thay cho `Apply stash`, `Pop stash`, `Drop stash`, khớp bảng chi tiết. Giao diện tiếng Anh giữ nhãn cũ.
- **Bảng phím tắt Stash và Tag ghi phím tự đặt:** phím đổi trong Settings → `K` hiện đúng trong bảng `?` của Stash và Tag (trước đây vẫn ghi phím mặc định).
- **Pull một branch nhanh hơn:** khi bấm `p` mà branch chỉ cần fast-forward, Kapybara Git dùng luôn lần fetch vừa làm thay vì hỏi remote thêm hai lần (`ls-remote` rồi fetch lại). Pull một branch giảm từ 57 xuống 22 lệnh Git và từ 3 xuống 1 lần gọi remote. Trạng thái local vẫn được kiểm tra lại trước khi đổi branch.
- **Ít đọc lại sau mỗi thao tác:** thông báo đổi file mà Git tự tạo trong lúc Kapybara Git đang đọc repo không còn gây thêm một lượt đọc trùng. Fetch một repo chờ ngắn hơn khoảng 3 lần.
- **Fetch, sync, merge và pull all dùng ít lệnh hơn:** kiểm tra working tree sạch được gộp vào lần đọc trạng thái đã có, và execute merge không kiểm tra lại repo đầu tiên vừa kiểm tra xong. Fetch all giảm từ 20 xuống 16 lệnh, pull all từ 55 xuống 45 lệnh trên 4 repo.

## 2.0.0-alpha.3 · 2026-11-12

- **Tài liệu gọn lại:** bảng "Khác biệt có chủ đích" tách ra `docs/differences.md`; `rust-migration.md` và `improvements.md` chuyển vào `docs/history/`. README bỏ phần đối chiếu với bản TypeScript và các câu "giống hệt bản TypeScript". `docs/architecture.md` liệt kê đủ module hiện có. Ảnh chụp: bỏ 7 ảnh không dùng, chụp lại theo 6 thẻ và thêm ảnh Stash, Tag, Logs (`scripts/screenshots/all.sh`; repo mẫu có thêm hai stash).
- **Thiếu Git: hướng dẫn đúng máy và đúng trường hợp:**
  - **Bốn trường hợp được tách riêng:** chưa cài, đã cài nhưng không có trong PATH, quá cũ, lỗi/treo.
  - **Đã cài nhưng không có trong PATH:** nhận ra Git ở các thư mục cài mặc định (Windows `Program Files\Git\cmd`, Homebrew, `/usr/bin`…) và nhắc thêm vào PATH hoặc mở terminal mới.
  - **Git quá cũ:** hiện lệnh cập nhật, không phải lệnh cài, ví dụ PPA `git-core` cho Ubuntu LTS (kho mặc định chỉ có 2.34) hay `winget upgrade`.
  - **Linux:** chọn lệnh theo bản phân phối trong `/etc/os-release`; thêm openSUSE và Alpine.
  - **Agent/MCP:** lỗi `git_unavailable` kèm `data.git` (`problem`, `found`, `minimum`, `steps`) và `data.next`.
Bản alpha.2 chưa từng được phát hành (không có tag); ai dùng bản đó từ mã nguồn nhận mọi thay đổi dưới đây cộng với mục 2.0.0-alpha.2.

- **Mã nguồn mở theo giấy phép MIT:** thêm `LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1), `SECURITY.md`, `SUPPORT.md`, mẫu báo lỗi, đề xuất và pull request. `Cargo.toml` ghi `MIT` kèm repository; manifest Homebrew và Scoop ghi `MIT`.
- **Logo mới:** bộ nhận diện trong `icon/kapybara-git-brand-kit`; README mở đầu bằng logo, tự đổi bản chữ sáng trên nền tối.
- **Commit thông minh và nhanh hơn:**
  - **`K` ở Workspace** mở thẳng ô nhập message commit cho repo đang chọn.
  - **Gợi ý cả tiêu đề** từ các file sẽ commit (`docs: update README.md`, `fix: update net (2 files)`, `test: add tests (2 files)`): tiền tố của nhánh hoặc loại suy từ file, động từ theo kiểu thay đổi, tên file hay thư mục chung. `↑` lấy gợi ý trước, rồi tới các message gần đây.
  - **Bảng SẼ COMMIT** dưới ô nhập: số file, `+thêm −bớt`, từng file với chữ cái thay đổi và số dòng; báo thay đổi chưa stage bị bỏ ngoài và file đang xung đột.
  - Lệnh AI `commit_suggest` trả thêm `suggestion`, `files` (kèm số dòng), `added`/`removed`, `leftOut`, `conflicts`.
  - Commit từ menu mở trực tiếp trên trang (như `K`) giờ quay về trang sau khi xong, không kẹt lại ở menu.
- **Stash thông minh, dễ dùng:**
  - **Stash nhanh:** `s` trong thẻ Stash, `Z` ở Workspace; lưu mọi thay đổi kèm file mới với tên tự đặt, vẫn có preview (ghi tên stash) và xác nhận.
  - **Dự báo khi áp dụng:** mục ÁP DỤNG ghi stash lưu trên nhánh nào so với nhánh đang mở, và cảnh báo `⚠` khi working tree đang sửa file của stash (apply có thể xung đột); danh sách cũng có `⚠`.
  - **Danh sách gọn:** message (đậm nếu cùng nhánh), tuổi (`5p trước`) và số file.
  - **Chưa có stash:** bảng chi tiết giải thích và liệt kê file đang thay đổi cùng phím tạo stash.
  - Dữ liệu Stash (`InspectData.working`, `StashInfo.overlap`) có cho AI qua lệnh đọc stash.
- **Giao diện thoáng hơn, không còn chữ dính nhau** (bộ icon unicode/nerd/ascii; bộ classic giữ nguyên bố cục 1.x):
  - **Settings:** cột tên rộng theo tên dài nhất, "Về nhánh cũ sau merge" không còn dính vào "◉ BẬT".
  - **Logs:** thêm một ô trống giữa các cột khi đủ chỗ; giờ chuyển sang màu nhạt để mức và nội dung nổi lên.
  - **Thanh trạng thái:** hoạt động mới nhất tách khỏi phần repo bằng vạch và khoảng trắng, chia thành giờ, repo (đậm) và nội dung.
  - **Footer:** các phím cách nhau ba ô khi không phải thêm dòng.
  - **Hộp thoại:** văn bản xuống dòng giữa hai từ, dòng sau không còn bắt đầu bằng khoảng trắng.
  - **Stash/Tag:** tiêu đề khung có icon; hàng tag chừa một ô trước viền; thanh chọn repo ghi "✓ sạch" hoặc "✎ N thay đổi" thay cho con số trơn.
- **Phím tắt thống nhất và tránh xung đột với terminal** (đổi phím mặc định):
  - Branch dùng cùng phím với Workspace: Pull `f` → `p`, Push `I` → `P`, Pull all `Y` → `u`.
  - Phím bị chiếm ở Branch được dời: push tag `p` → `K`, mở trang tạo pull request `P` → `B`, đánh dấu ref A để so sánh `u` → `m`.
  - `.` mở bảng tìm lệnh như Ctrl+P. VS Code, Cursor và Windsurf giữ Ctrl+P cho Quick Open trong terminal tích hợp, nên trước đây không mở được bảng này ở đó.
  - `,` (Settings) và `.` không còn nhận làm phím tùy chỉnh, vì cả hai dùng ở mọi trang. Trước đây gán `,` cho một action làm mất phím mở Settings.
  - Ai quen phím cũ đặt lại được trong Settings → `K`.
- **Skill Codex cài đúng chỗ:** `kapygit ai skill install codex` ghi vào `~/.agents/skills/kapybara-git/SKILL.md`, thư mục mà Codex đọc skill người dùng. Trước đây skill nằm ở `$CODEX_HOME/skills` (mặc định `~/.codex/skills`), nơi Codex không đọc. Bản cài cũ: xóa `~/.codex/skills/kapybara-git` rồi cài lại.
- **TUI tự nạp lại cấu hình do agent hoặc TUI khác lưu:**
  - repo mà `kapygit ai` / `kapygit mcp` thêm hoặc gỡ có hiệu lực trong TUI đang chạy sau khoảng 1 giây, không cần mở lại;
  - số worker, bộ icon, theme, ngôn ngữ, chuột và trang Settings áp dụng ngay;
  - tệp cấu hình sai cú pháp không làm mất cấu hình đang dùng, chỉ ghi một dòng lỗi vào log.
- **Test chạy được trên máy không có danh tính Git global:** test driver Commit & Push tự đặt `user.name`/`user.email` cho repo test. Trước đây test này đỏ trên Ubuntu, Windows và Git 2.38.2 của CI.
- **Pull không cần xác nhận:** `p` ở Workspace và `f` ở Branch fetch rồi fast-forward ngay, báo "Đã pull … · thêm N commit" hoặc "đã mới nhất". Chỉ khi local và upstream phân kỳ mới mở menu **Rebase commit local lên upstream / Merge upstream vào branch / Hủy**; rebase và merge đều có preview và xác nhận. Trước đây nhánh phân kỳ chỉ bị từ chối. AI agent: `transfer_plan` trả thêm `ahead`/`behind` và `operation_plan` có thao tác `merge {sha, from}`.
- **Chi tiết Stash và Tag trực quan hơn:**
  - **Bảng chi tiết** có bố cục thẻ nhiều màu: tên nổi bật, các trường canh cột, mục LỊCH SỬ HEAD và REMOTE với biểu tượng theo tình trạng, danh sách file phân biệt file mới, các phím tắt ở cuối.
  - **Bảng xem trước** tô màu diff và các dòng commit (SHA, ngày, tác giả).
  - **Ngày** hiện gọn dạng `2026-11-09 11:49` thay vì chuỗi ISO.
  - **Danh sách tag** bỏ cột ngày khi chật để giữ tên và tình trạng remote.
- **Test độ trễ chạy một mình**, không đo lúc máy đang bận với các test driver khác.
- **Đổi repo ngay trong Stash, Tag và Logs:** ba trang có thanh chọn repo giống Branch: `[` / `]`, `e` hoặc click để mở danh sách chọn. Logs bắt đầu ở "TẤT CẢ REPO" và dùng `r` để mở danh sách. Đổi repo ở Stash hoặc Tag cũng đổi repo đang chọn ở Workspace.
- **Lệnh AI/MCP cho các tính năng mới:**
  - `pull`: pull fast-forward một nhánh bằng một lệnh. Nếu nhánh phân kỳ thì không đụng gì, trả số commit ahead/behind và SHA của remote để rebase/merge qua `operation_plan`.
  - `commit_suggest`: tiền tố gợi ý từ tên nhánh và các message gần đây.
  - `commit_push_plan` / `commit_push_apply`: Commit & Push với một lần duyệt.
  - `tag_changes`: commit giữa hai tag.
  - Logic Commit & Push chuyển vào core (`git::commit_push`), TUI và agent dùng chung.
- **Thẻ Tag và worker trực quan trong Settings:**
  - **Thanh thẻ** giờ là `1` Workspace, `2` Branch, `3` Stash, `4` **Tag**, `5` Logs, `6` Settings.
  - **Thẻ Tag** là trang Tags được nâng thành thẻ chính.
  - **Phím `c`** hiện các commit từ tag liền trước tới tag đang chọn, dạng ghi chú phát hành. Lệnh AI tương ứng là `tag_changes`.
  - **Settings** hiện lại hàng thẻ worker và bảng JOB QUEUE như màn hình Workers cũ, ngay dưới danh sách cài đặt.
  - **Header:** khi hàng thẻ không đủ chỗ cho thống kê, các mục ít quan trọng được bỏ trước để thống kê vẫn nằm chung hàng, ở mọi bộ icon.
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
- **Hiệu năng** (đo trên 40 repo, xem `docs/history/improvements.md`):
  - làm mới định kỳ chỉ còn 1 tiến trình `git` mỗi repo khi không có gì đổi (160 → 40 mỗi lần);
  - CPU khi rảnh giảm hơn một nửa;
  - mỗi phím tốn 1,8 ms thay vì 5,2 ms vì frame không còn sao chép cấu hình và snapshot;
  - khởi động bớt 2 tiến trình `git` mỗi repo (202 → 162 với 40 repo): vị trí thư mục Git đọc thẳng từ `.git`, còn nhánh đã có trong đích lấy cùng lệnh đọc danh sách nhánh (`%(ahead-behind)`, Git 2.41+).
- **Chạy được ở terminal 80 × 24** (cỡ mặc định của phần lớn terminal): tối thiểu giảm từ 74 × 26 xuống 74 × 24; ở cửa sổ hẹp, số liệu trên header bỏ bớt mục ít quan trọng để nằm cùng dòng tab thay vì chiếm thêm một dòng.
- **Windows:** khi thoát, ứng dụng không hỏi lại stdin có phải terminal hay không (lần hỏi đó có thể treo khi stdin là pipe và đang có lệnh đọc chờ); kết quả hỏi lúc khởi động được dùng lại. Chưa kiểm chứng trên Windows.
- **Workflow phát hành** `release.yml`: tag `v*` build, test và đóng gói cho Linux, macOS và Windows, kèm `SHA256SUMS.txt`, vào một release nháp.
- **Đánh giá và đề xuất** cải thiện xử lý, hiệu năng và giao diện trong `docs/history/improvements.md`; các đề xuất đã được thực hiện (trạng thái từng mục ghi trong tài liệu đó):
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
  - Còn lại ghi ở `docs/history/rust-migration.md`.
- **Tách repo.**
  - Bản TypeScript chuyển sang `cmm-cmm/Kapybara-Git-Type-Stript` cùng toàn bộ lịch sử; repo này chỉ còn mã Rust.
  - README được viết lại.
  - Hướng dẫn sử dụng chuyển sang `docs/usage.md`, ảnh chụp sang `docs/screenshots/`.
  - CI chạy `fmt`, `clippy` và `test` trên Linux/Windows/macOS, kèm một job với Git 2.38.2.
