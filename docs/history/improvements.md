# Đánh giá và đề xuất cải thiện (bản Rust 2.0.0-alpha.1)

> **Lưu trữ.** Bản rà soát ngày 08/11/2026 (2.0.0-alpha.1). Đề xuất đã làm hoặc chủ động bỏ (B2, B3), trừ D1 (kiểm thử tay trên terminal thật) và D4 (ký bản macOS) còn mở và được theo dõi trên Notion; xem mục kết quả bên dưới. Giữ lại để tra cứu số đo và lý do. Số đo mới nằm ở [docs/performance.md](../performance.md).

Tài liệu này ghi lại lần rà soát toàn bộ bản Rust về **xử lý**, **hiệu năng** và **giao diện**: cách đo, những gì đã sửa, và các đề xuất còn lại theo thứ tự ưu tiên. Tiến độ chuyển đổi từ bản TypeScript vẫn ở [rust-migration.md](rust-migration.md).

## Cách đo

- **Workspace mẫu:** 40 repo, mỗi repo có bare remote riêng; repo 1 có 500 nhánh, các repo khác 60 nhánh, mỗi nhánh đều có upstream.
- **Máy đo:** 4 nhân, Linux, Git 2.x.
- **Cách chạy:**
  - binary release chạy trong một pseudo-terminal thật, kích thước 140 × 40;
  - một wrapper `git` trong `PATH` ghi lại từng tiến trình được tạo;
  - CPU đọc từ `/proc/<pid>/stat`; số này chỉ tính tiến trình `kapygit`, không tính các tiến trình `git` con.
- **Tìm điểm nóng:** `valgrind --tool=callgrind` trên bản build có ký hiệu.

## Kết quả

| Số đo | Trước | Sau |
| --- | --- | --- |
| Tiến trình `git` mỗi lần làm mới (40 repo) | 160 | 40 |
| Tiến trình `git` lúc khởi động | 242 | 202 |
| CPU khi rảnh trong 46 s (3 lần làm mới tự động) | 1,11 s | 0,49 s |
| CPU mỗi phím di chuyển con trỏ | 5,2 ms | 1,8 ms |
| CPU lúc khởi động (3 s đầu) | 0,52 s | 0,28 s |
| Bộ nhớ đỉnh (RSS) | 18,5 MB | 16,6 MB |
| Thời gian tới khi cả 40 repo hiện đủ | 0,70 s | 0,65 s |

Khi không có gì thay đổi và không có job nào chạy, ứng dụng không vẽ lại và không tốn CPU: vòng lặp chỉ thức dậy để kiểm tra kích thước terminal.

## Đã sửa trong lần rà soát này

1. **Đọc trạng thái định kỳ chỉ còn 1 tiến trình `git` mỗi repo khi không có gì đổi.** Module mới là `crates/kapygit-core/src/git/fingerprint.rs`.
   - Vị trí thư mục Git và các file đánh dấu operation (`MERGE_HEAD`, `rebase-merge`…) chỉ hỏi `git rev-parse` một lần cho mỗi repo.
   - `git remote` được dùng lại khi các file cấu hình Git (repo, worktree, global, system) không đổi.
   - `for-each-ref` (danh sách nhánh, upstream, ahead/behind) được dùng lại khi `refs/`, `packed-refs`, `reftable/` và cấu hình không đổi.
   - `git status` luôn chạy, vì sửa file trong working tree không để lại dấu vết trong `.git`.
   - **Bảo vệ:**
     - file vừa đổi chưa tới 2 s thì không bao giờ được coi là "không đổi";
     - mọi kết quả cache hết hạn sau 2 phút;
     - lần đọc lỗi thì xóa cache của repo đó;
     - các thao tác ghi (sync, merge, push, operation) vẫn dùng `status()` đọc đầy đủ.
   - Test `crates/kapygit-core/tests/status_cache.rs` kiểm tra kết quả đọc có cache luôn bằng kết quả đọc đầy đủ qua nhiều thay đổi: tạo/xóa nhánh, fetch, `pack-refs`, thêm remote, bỏ upstream, file mới, `MERGE_HEAD`, worktree liên kết.
2. **Mỗi frame không còn sao chép cấu hình và snapshot.**
   - `Config` và `RepoStatus` giờ là `Rc`, chia sẻ copy-on-write.
   - Trước đây mỗi frame sao chép toàn bộ metadata 40 repo và danh sách 500 nhánh nhiều lần; việc đó chiếm khoảng 40% CPU khi vẽ.
3. **Đo độ rộng và bỏ mã ANSI không còn dùng regex.**
   - Thay bằng bộ quét byte không cấp phát bộ nhớ, tương đương 100% với mẫu cũ.
   - Test so sánh hai cách trên hơn 150 nghìn chuỗi.
4. **Workflow phát hành** `.github/workflows/release.yml`.
   - Đẩy tag `v*` thì CI build và test bản release cho Linux x86_64, macOS (Apple Silicon và Intel) và Windows x86_64.
   - Sau đó nó đóng gói `.tar.gz`/`.zip` kèm `SHA256SUMS.txt` và tạo một **bản nháp** release (tag có `-` được đánh dấu pre-release). Bản nháp chỉ công bố khi bạn bấm tay.

## Đề xuất

Mỗi mục ghi: vấn đề, đề xuất, lợi ích, rủi ro và công sức (S nhỏ · M vừa · L lớn).

### A. Xử lý (an toàn và độ chính xác)

| # | Vấn đề | Đề xuất | Lợi ích | Rủi ro / công sức |
| --- | --- | --- | --- | --- |
| A1 | Lần đầu thấy một repo, **mọi nhánh đều được chọn** (repo mẫu: 500/500), nên chỉ một phím `m` là lên kế hoạch merge 500 nhánh vào `dev`. | Lần đầu chỉ chọn những nhánh **có commit chưa có trong nhánh đích**; nhánh đã merge hoặc trùng SHA thì để không chọn và hiện "đã có trong dev". | Preview ngắn, ít nhầm, merge nhanh hơn. | Đổi hành vi so với bản TS, phải sửa test E2E. Công sức S–M. |
| A2 | Mỗi lần khởi động, `ls-remote` chạy cho **từng remote của từng repo**, có thể chờ tới 15 s mỗi remote, và chiếm worker. Với 40 repo trên GitHub, một nửa worker bận khoảng 10 s. | Gộp theo máy chủ: kiểm tra một remote đại diện cho mỗi host. Các remote khác cùng host lấy kết quả "host online". Lỗi xác thực theo từng repo vẫn hiện khi fetch hoặc sync. Lưu kết quả trong phiên, kèm thời gian. | Khởi động trên mạng thật nhanh hơn nhiều; worker rảnh cho thao tác của người dùng. | Ý nghĩa của "online" đổi từ "repo này" sang "máy chủ này". Công sức M. |
| A3 | Check kết nối và thao tác ghi dùng chung 2 worker. | Thêm một "làn mạng" riêng, tối đa 2 job mạng song song, không chiếm worker đọc/ghi local. | Phím `p`/`m` không phải chờ sau `ls-remote` chậm. | Sửa `jobs/pool.rs`. Công sức M. |
| A4 | Số worker mặc định là 2, kể cả trên máy 8–16 nhân. | Mặc định `min(số nhân, 4)` cho đọc; ghi vẫn tuần tự theo repo như hiện tại. | Khởi động và làm mới nhanh hơn trên máy nhiều nhân. | Hiển thị Workers và Settings đổi. Công sức S. |
| A5 | Cache trạng thái chỉ vô hiệu theo thời gian (2 phút) nếu file `include.path` đổi. | Đọc `include.path`/`includeIf` trong cấu hình repo và thêm các file đó vào chữ ký. | Không bao giờ hiện remote cũ. | Công sức S. |
| A6 | Graph và Inspect làm mới định kỳ đọc lại toàn bộ log, kể cả khi không có gì đổi (khoảng 7 tiến trình mỗi 15 s). | Dùng chữ ký ref như phần trạng thái: chỉ đọc lại graph khi ref hoặc HEAD đổi. | Ít tiến trình hơn khi để Branch mở lâu. | Công sức S. |

### B. Hiệu năng

| # | Đề xuất | Lợi ích dự kiến | Rủi ro / công sức |
| --- | --- | --- | --- |
| B1 | **Theo dõi file** (crate `notify`) trên `HEAD`, `index`, `refs/`, `packed-refs` của từng repo. Chỉ đọc lại repo vừa đổi, gộp sự kiện trong khoảng 100 ms. Giữ lần làm mới thưa (ví dụ 60 s) làm dự phòng cho ổ mạng. | Workspace cập nhật gần như tức thì sau `git commit` ở terminal khác; khi rảnh gần như không còn tiến trình `git`. | Thêm dependency; mỗi hệ điều hành một backend. Công sức M–L. |
| B2 | Đọc Git trong tiến trình bằng `gix` cho các lệnh chỉ đọc (danh sách ref, ahead/behind, log cho graph), sau một cờ bật/tắt. Test so khớp với `git` trước khi bật mặc định. | Làm mới một repo dưới 2 ms; không còn tốn chi phí tạo tiến trình (khoảng 2,4 ms mỗi lần). | Khác biệt nhỏ với `git` ở các trường hợp lạ. Công sức L. |
| B3 | Vẽ lại theo từng vùng: chỉ dựng lại panel có dữ liệu đổi; header và footer được cache. | Phím di chuyển dưới 1 ms. | Công sức M. Lợi ích nhỏ vì hiện đã 1,8 ms. |
| B4 | `app.branches()` sao chép danh sách nhánh mỗi lần gọi; nên trả về lát cắt có lọc thay cho `Vec` mới. | Ít cấp phát khi repo có hàng nghìn nhánh. | Công sức S. |
| B5 | Thêm benchmark cố định (script tạo workspace 40 repo và đo như trên) vào `scripts/bench/` để so sánh giữa các phiên bản. | Biết ngay khi có thay đổi làm chậm. | Công sức S. |

### C. Giao diện

Ghi chú dựa trên các frame đã chụp ở 100 × 30 và 140 × 40.

| # | Vấn đề | Đề xuất | Công sức |
| --- | --- | --- | --- |
| C1 | Danh sách nhánh xếp theo chữ cái: `b1, b10, b100, b101…`. | Xếp tự nhiên (`b1, b2, … b10`); nhánh có commit chưa merge lên đầu, nhánh đã merge xuống cuối và làm mờ. | S |
| C2 | Mỗi repo chiếm 2 dòng trong Workspace, nên ở 30 dòng chỉ thấy 6 repo. | Tự chuyển sang chế độ 1 dòng (tên · nhánh · trạng thái) khi danh sách dài hơn chỗ hiển thị, hoặc dùng phím bật/tắt. | S–M |
| C3 | Khung ACTIVITY bị lấp bởi 40 dòng `origin: online (7ms)` sau khi khởi động. | Gộp thành một dòng tóm tắt, ví dụ `Kết nối: 40/40 online · chậm nhất 120 ms`; chỉ ghi riêng repo lỗi hoặc offline. | S |
| C4 | Footer có 3 dòng phím tắt và lặp lại nhiều phím đã có trong `?`. | Chỉ giữ 5–6 thao tác chính theo ngữ cảnh, cộng `? tất cả phím`; các phím còn lại vẫn có trong Help và `Ctrl+P`. | S |
| C5 | Graph ghi ngày tuyệt đối (`2026-11-08`). | Dùng thời gian tương đối cho commit gần (`5 phút`, `hôm qua`); ngày đầy đủ vẫn có trong Commit preview. | S |
| C6 | Dòng "500/500 nhánh được chọn" không cho biết bao nhiêu nhánh thật sự có gì để merge. | Hiện thêm `· 12 có commit mới`, đi kèm A1. | S |
| C7 | Thanh trạng thái không cho thấy lần làm mới gần nhất. | Thêm `làm mới 3 s trước`; khi cache trạng thái từ đĩa đang hiện thì ghi `(cache)`. | S |
| C8 | ~~Chưa có giao diện sáng và độ tương phản cao.~~ Đã có sẵn (theme `light`/`contrast`), xem trạng thái bên dưới. | — | — |

### D. Phát hành và vận hành

| # | Đề xuất | Công sức |
| --- | --- | --- |
| D1 | Kiểm tra thủ công trên Windows Terminal, PowerShell và macOS Terminal/iTerm2 trước khi bỏ nhãn alpha; ghi kết quả vào `rust-migration.md`. | M |
| D2 | Thêm Linux ARM64 (`aarch64-unknown-linux-gnu`) vào workflow phát hành khi runner ARM dùng được cho repo này. | S |
| D3 | Thêm cách cài bằng `cargo install --git` và, sau bản ổn định, Homebrew tap và Scoop manifest. | S–M |
| D4 | Ký hoặc notarize binary macOS để Gatekeeper không chặn. | M |

## Trạng thái thực hiện (11/2026)

Sau khi được yêu cầu "thực hiện tất cả", các đề xuất trên được làm như sau. Khác biệt giao diện và hành vi so với bản TypeScript được ghi ở [rust-migration.md](rust-migration.md#khác-biệt-có-chủ-đích).

| # | Trạng thái | Ghi chú |
| --- | --- | --- |
| A1 | ✅ | Lần đọc Workspace đánh dấu nhánh đã có trong đích (`for-each-ref --merged`, cache theo chữ ký ref). Quy tắc chọn nằm trong `workspace::update_branch_picks`; Merge all áp cùng quy tắc. |
| A2 | ✅ | Một máy chủ vừa trả lời trong 2 phút thì được coi là online cho các remote khác cùng máy chủ; lỗi luôn kiểm tra riêng. URL lấy từ `git remote -v` đã cache. |
| A3 | ✅ | Job mạng không giữ khóa repo, chạy tối đa *số worker − 1* job cùng lúc. Có test `network_jobs_leave_a_worker_free…`. |
| A4 | ✅ | `Config::workers()`: một worker mỗi nhân, trong khoảng 2–4. |
| A5 | ✅ | Chữ ký cache gồm cả file `include.path` / `includeIf.*.path` (sâu một cấp). |
| A6 | ✅ | Git graph dùng lại kết quả khi ref, cấu hình, HEAD và worktree không đổi; trạng thái working tree vẫn đọc mỗi lần. |
| B1 | ✅ | `crates/kapygit/src/watch.rs` (crate `notify`) theo dõi `.git`; commit/checkout/fetch từ nơi khác hiện sau khoảng 0,1 s. Không theo dõi working tree (tốn một watch cho mỗi thư mục), nên lần làm mới định kỳ vẫn cần cho file sửa trong working tree. |
| B2 | ⏸ không làm | Sau A6/B1, làm mới chỉ còn 1 tiến trình `git status` mỗi repo. `gix` chỉ tiết kiệm khoảng 2,4 ms × 40 repo mỗi 15 s, nhưng phải thêm một thư viện Git thứ hai và rủi ro khác biệt với `git`. Chỉ đáng làm khi workspace có hàng trăm repo. |
| B3 | ⏸ không làm | Mỗi phím khoảng 2 ms; vẽ theo vùng không đáng độ phức tạp. Thay vào đó, danh sách nhánh được sắp xếp một lần mỗi lần đọc và cache theo snapshot, còn Activity chỉ quét các bản ghi mới nhất. |
| B4 | ✅ | `App::branches()` trả về `Rc<Vec<Branch>>`, cache theo snapshot và nhánh đích. |
| B5 | ✅ | `scripts/bench/make-workspace.sh` và `scripts/bench/measure.py`. |
| C1 | ✅ | Xếp tự nhiên ở Workspace và Branch; nhánh có commit mới lên đầu. |
| C2 | ✅ | Một dòng mỗi repo khi danh sách dài hơn khung; tên repo không bị cắt vì phần chi tiết. |
| C3 | ✅ | Gộp các dòng "remote online" liên tiếp; lỗi và repo local vẫn hiện riêng. |
| C4 | ✅ | Footer tối đa 2 dòng; `?` → "tất cả phím" khi đã bỏ bớt thao tác. |
| C5 | ✅ | Thời gian tương đối trong 7 ngày; test golden dùng đồng hồ cố định (`time::set_fixed_now`). |
| C6 | ✅ | `0/500 nhánh được chọn · 0 có commit mới`. |
| C7 | ✅ | `đọc lúc HH:MM:SS` hoặc `cache`. Dùng giờ cụ thể thay cho "3 s trước" để chữ trên màn hình không bị cũ. |
| C8 | ✅ đã có sẵn | Theme `light` và `contrast` đã có trong Settings (`v` → Theme). Đề xuất ban đầu đánh giá sai mục này. |
| D1 | 🔶 một phần | `crates/kapygit/tests/driver.rs` chạy binary thật ở chế độ test driver trên Linux, macOS và Windows trong CI. Thử bằng tay trên Windows Terminal và iTerm2 vẫn cần người làm. |
| D2 | ✅ | `aarch64-unknown-linux-gnu` được build chéo trên `ubuntu-latest`; đã thử build chéo thành công trên Linux. |
| D3 | ✅ | Release tạo `kapygit.rb` (Homebrew) và `kapygit.json` (Scoop) từ `scripts/release/manifests.py`; README có `cargo install --git`. Tap và bucket chỉ dùng được khi file release tải được công khai (repo hiện là private). |
| D4 | ✅ có điều kiện | Bước ký và notarize macOS chỉ chạy khi có secret `MACOS_CERTIFICATE`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD`. Bước này chưa chạy thật vì chưa có chứng chỉ. |

**Số đo sau tất cả thay đổi** (cùng workspace mẫu, `scripts/bench/measure.py`):

- khởi động: 242 tiến trình `git`, vì có thêm một lần đọc `--merged` mỗi repo, và CPU khoảng 0,3 s;
- rảnh 46 s: 120 tiến trình `git` (40 `git status` mỗi lần làm mới) và CPU khoảng 0,46 s;
- mỗi phím: khoảng 2,1 ms;
- bộ nhớ: khoảng 18 MB;
- commit từ terminal khác hiện sau 0,1 s.

## Vòng tiếp theo (11/2026)

| # | Thay đổi | Kết quả |
| --- | --- | --- |
| E1 | Vị trí thư mục Git (`git_dir`, `common_dir`, file đánh dấu merge/rebase…) đọc thẳng từ `.git` và file `commondir`, không chạy `git rev-parse`. Trường hợp lạ (`GIT_DIR`, đường dẫn tương đối, không có `HEAD`) vẫn hỏi Git. Test so khớp với `rev-parse` cho repo thường, linked worktree và `.git` kiểu submodule. | −40 tiến trình lúc khởi động. |
| E2 | Với Git 2.41+ và nhánh đích có thật (loose ref hoặc `packed-refs`), danh sách nhánh đọc kèm `%(ahead-behind:refs/heads/<đích>)`: nhánh có `ahead = 0` là đã có trong đích. Git cũ hơn và reftable vẫn dùng `--merged`. Test chạy cả hai cách. | −40 tiến trình lúc khởi động và mỗi lần ref đổi. |
| E3 | Kích thước tối thiểu 74 × 26 → 74 × 24, nên terminal mặc định 80 × 24 dùng được. Mọi trang, xác nhận merge, Help và `Ctrl+P` đều vừa (dialog cuộn). Test driver chạy binary ở 80 × 24. | Trước đây 80 × 24 chỉ hiện "terminal quá nhỏ". |
| E4 | Header hẹp: bộ icon có trang trí bỏ bớt số job (khi rảnh), rồi số repo đã chọn, để số liệu nằm cùng dòng tab. Bộ `classic` giữ nguyên. | Header 2 dòng thay vì 3 ở 80 cột. |
| E5 | `measure.py` in số tiến trình `git` theo từng lệnh. | Dễ thấy lệnh nào tốn. |

Số đo (40 repo): khởi động 202 → 162 tiến trình `git` (mỗi repo: `status`, `for-each-ref`, `remote -v`, `ls-remote`), CPU khởi động 0,38 → 0,27 s; rảnh và mỗi phím không đổi (40 `git status` mỗi lần làm mới, khoảng 2,2 ms mỗi phím).

Còn có thể làm:

- Gom các nhánh đã có trong đích thành một dòng gập được (repo mẫu có 500 nhánh đều đã merge). Việc này đổi cách con trỏ và đếm nhánh, nên cần thống nhất trước.
- `git remote -v` có thể thay bằng đọc cấu hình, nhưng phải tự xử lý `include`, `insteadOf` và `pushurl`; lợi 40 tiến trình lúc khởi động, rủi ro sai URL. Chưa làm.
