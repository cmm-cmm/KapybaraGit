# Changelog

## Chưa phát hành

- Tài liệu: thêm `README.en.md` (tiếng Anh, có trong gói cài); 18 ảnh cũ trong `docs/` (Branch, dialog, working tree, Settings…) được chụp lại từ TUI hiện tại bằng `scripts/screenshots.ts`, mỗi ảnh có kịch bản phím riêng và có thể tự chỉnh cấu hình mẫu.
- macOS: `O` qua SSH hoặc với `KAPYGIT_FOLDER_MODE=shell` mở shell tại repo như Linux (trước đây luôn gọi Finder, kể cả khi không có màn hình); CI chạy thêm macOS.
- **Nhóm repo.** `e` thêm bước thứ ba để đặt nhóm (1–40 ký tự, trống = bỏ nhóm); `V` lọc lần lượt theo từng nhóm sau các bộ lọc trạng thái, bộ lọc nhóm được nhớ; `/` và Ctrl+P tìm cả theo nhóm; overview và `i` hiển thị nhóm.
- Mã nguồn: `input()` (696 dòng) tách thành hàm phím theo màn hình; phần thuần (tham số dòng lệnh, repo khi khởi động, bộ lọc/repo cần chú ý/tên hiển thị, preview merge) chuyển sang module riêng có unit test. TypeScript bật `noUnusedLocals`/`noUnusedParameters` và kiểm tra cả `scripts/`.
- Phát hành qua **GitHub Releases**: push tag `v<phiên bản>` (khớp `package.json`) chạy workflow Release — kiểm tra, `package:smoke`, `npm pack` và đăng release kèm ghi chú từ CHANGELOG. Gói `.tgz` không còn được commit vào `release/`.
- CI: không chạy lặp cho pull request từ nhánh của chính repo (push đã kiểm tra cùng commit), tự hủy run cũ khi có push mới, quyền token chỉ đọc, cache bản build Git 2.38.2 và thêm job macOS (Node 24).
- Các worktree liên kết của cùng một repo (chung refs/objects) không còn chạy thao tác Git song song: worker xếp hàng theo thư mục Git chung, lấy miễn phí từ lần đọc status (`--git-common-dir` gộp vào lệnh `rev-parse` sẵn có).
- Merge xong, mỗi repo **quay lại nhánh đang làm** thay vì ở lại nhánh đích (Settings → Về nhánh cũ sau merge, mặc định BẬT; khi xung đột vẫn dừng ở nhánh đích). Preview ghi rõ hành vi đang dùng.
- `B` (Merge tất cả) bỏ qua repo được thêm tự động khi mở trong thư mục Git, cho tới khi repo đó được tích một lần; preview liệt kê repo bị bỏ qua.
- **Sửa mất dữ liệu khi chạy nhiều phiên.** Hai phiên `kapygit` dùng chung một cấu hình từng ghi đè nhau: repo do phiên này thêm bị phiên kia xóa ở lần lưu kế tiếp (đổi bộ lọc, chọn branch…). Nay mỗi lần lưu áp dụng thay đổi lên bản mới nhất trên đĩa (chỉ đọc lại khi file đổi kích thước/thời gian), trạng thái tích chỉ ghi cho repo phiên đó quản lý, và repo phiên khác thêm/xóa xuất hiện/biến mất ở phiên này.
- Mở `kapygit` trong một thư mục Git (kể cả thư mục con) sẽ vào thẳng **2 Branch** của repo đó. Repo chưa có trong Workspace được thêm vào nhưng không được tích cho `b` (Merge các repo đã chọn); repo đã có giữ nguyên trạng thái. `run.bat` truyền thư mục gọi nó qua `KAPYGIT_START_DIR`; thư mục mã nguồn của chính ứng dụng không tính. `--workspace` giữ màn hình Workspace.
- `E` đổi tên hiển thị của repo ở Workspace và Branch (cũng có trong menu `o` và Ctrl+P); để trống trả về tên thư mục. `e` vẫn sửa cả tên và ghi chú.
- `npm run acceptance` kiểm tra thêm hai luồng trên từ gói đã cài (18/18 trên Linux). `npm run check` 231/231, package smoke 56/56.

## 1.0.9 · bản cài thử

- Branch: `y` trên dòng “Tất cả branch” không còn sao chép chính nhãn đó vào clipboard; báo cần chọn branch. Thông báo sao chép nêu rõ giá trị đã sao chép (tên branch hoặc SHA).
- `npm run acceptance`: nghiệm thu gói đã đóng (cài/gỡ trong prefix có khoảng trắng, TUI trong tmux, công cụ ngoài qua executable giả lập, đổi ngôn ngữ và lưu cấu hình). Bản 1.0.9 đạt 15/15 trên Linux; package smoke 53/53, `npm run check` 228/228.
- Ctrl+P tìm cả repository: gõ tên/đường dẫn/ghi chú, chọn dòng `repo` để nhảy tới repo đó (ở Branch thì chuyển graph sang repo đó). Bộ lọc `V` được nhớ cho lần mở sau (`repoFilter`).
- Các hộp xác nhận còn lại (Pull/Push branch, Git workflow, áp dụng workspace, xóa/push tag trong Inspector) dùng cùng dạng tiêu đề và nút chính rõ nghĩa (`y · Pull`, `y · Cherry-pick`, `y · Áp dụng`…).
- **Giao diện và luồng xử lý đồng nhất.**
  - Mọi thao tác ghi đi qua một dạng xác nhận: tiêu đề hành động (không còn đuôi “· xác nhận”), nút chính nói rõ việc sẽ làm (`y · Tạo`, `y · Xóa`, `y · Push`, `y · Merge`…; nút nguy hiểm màu đỏ), một dòng hướng dẫn chuẩn thay cho 12 câu “Nhấn y…” viết tay; xong việc, dòng trạng thái báo `✓ …`.
  - Một kênh phản hồi: thông báo của Branch/Commit/Settings/Inspector và của Workspace cùng hiện trên dòng trạng thái với mức ✓ thành công / › thông tin / ! lỗi, tự xóa ở phím kế tiếp.
  - Footer là nơi duy nhất liệt kê phím: thêm thao tác cho Logs, Commit (theo cột), Settings → Git identity; bỏ các dòng gợi ý phím lặp trong panel và trong tiêu đề panel (REPO OVERVIEW, COMMIT PREVIEW, ACTIVITY, JOB QUEUE…), trả lại 1–2 dòng nội dung cho mỗi danh sách.
  - Header có breadcrumb: `Workspace › api`, `Branch › web › d393460`, `Logs › tất cả repo`, `Settings › Git identity`.
  - Dấu dòng đang chọn thống nhất là `›` ở mọi danh sách.
- Windows: so sánh đường dẫn worktree qua `samePath` (mở rộng tên 8.3 như `RUNNER~1` bằng `realpath.native`, thống nhất dấu phân cách và hoa/thường). Trước đây sync, merge, pull và xóa worktree báo nhầm "branch đang dùng tại worktree khác" khi thư mục tạm/dự án đi qua tên rút gọn — nguyên nhân chính của CI Windows đỏ.
- `V` lọc danh sách repo: tất cả → cần chú ý → có thay đổi → lỗi/offline. Tiêu đề cột hiện bộ lọc và số repo; ↑↓/Home/End/PgUp/PgDn/chuột chỉ đi trong danh sách đã lọc; tìm repo hoặc `n`/`N` tới repo bị ẩn sẽ tự bỏ lọc.
- Ctrl+P đưa tối đa 5 lệnh vừa chạy lên đầu (đánh dấu `↺`) và ghi nhớ qua các lần mở (`recentCommands` trong cấu hình; ID lạ bị bỏ qua).
- Việt hóa nốt các nhãn Settings (Số worker, Đích merge mặc định, …) và `--help` theo ngôn ngữ (`--lang en` cho bản tiếng Anh).
- Bố cục: đường dẫn repo rút gọn `~/…/tên-repo` thay vì cắt mất tên; tiêu đề/chú giải cột BRANCHES không còn bị cắt; commit bỏ dòng trống thừa (thêm một dòng diff); menu bỏ dòng gợi ý trùng với nút Chọn/Hủy.
- Ảnh tài liệu chụp lại từ TUI thật (`node scripts/screenshots.ts`), thêm bản tiếng Anh, lọc repo và command palette.
- **Hai ngôn ngữ hiển thị: tiếng Việt / English.** Toàn bộ giao diện, dialog, trợ giúp, lỗi Git và log do worker tạo ra dùng `t()` với catalog `src/i18n-en.ts` (~940 khóa). Đổi trực tiếp trong Settings (`n`) và lưu vào cấu hình; `--lang vi|en` hoặc `KAPYGIT_LANG` cho một lần chạy. Ngày/giờ theo locale của ngôn ngữ. Test kiểm tra mọi chuỗi tiếng Việt trong `src/` có bản dịch và placeholder khớp.
- `/` trong Workspace tìm repo trực tiếp theo từng ký tự, không phân biệt dấu, gồm cả đường dẫn và ghi chú; ↑↓ chuyển kết quả, Esc quay về repo ban đầu.
- `n` / `N` nhảy tới repo cần chú ý kế tiếp/trước đó (thay đổi chưa commit, ahead/behind, Git operation, lỗi, remote offline); báo trên dòng trạng thái khi không còn repo nào.
- Sau mỗi thao tác chỉ đọc lại status của repo vừa bị ghi (theo epoch thay đổi của worker), thay cho đọc lại toàn bộ workspace. Mở Branch, commit, diff từng file và Settings không còn quét mọi repo; `r` không còn đọc hai lần; preview merge/push không refresh lặp. Branch đọc status của repo đang xem song song với graph.
- Kiểm tra kết nối remote nhường ưu tiên cho đọc status, nên Workspace hiện trạng thái trước khi các lệnh mạng chậm hoàn tất.
- Merge batch (`b`/`B`): kiểm tra cây sạch cho mọi repo trước khi sync bất kỳ repo nào, rồi sync + lập kế hoạch từng repo trên worker riêng (song song). Lỗi liệt kê đủ các repo hỏng thay vì chỉ repo đầu tiên. Fixture 40 repo × 60 branch: preview Merge all **16,1 s → 3,1 s**, `r` **616 → 348 ms**, mở Branch **353 → 42 ms**.
- Bố cục: Activity chỉ ở Workspace, các màn hình khác dùng dòng trạng thái (repo · nhánh · log mới nhất); header gọn hai dòng; footer bỏ các nút 1–5 trùng với tab header và giữ chiều cao cố định khi đổi cột. Ở 80 × 26, Branch hiện đủ danh sách branch và lịch sử thay vì 1 branch/2 commit.
- Phím bị bỏ qua khi đang bận được báo trên dòng trạng thái. Menu repo (`o`), Ctrl+P và trợ giúp `?` sinh từ cùng action registry: phím căn cột, theo phím tùy chỉnh, kèm lý do bị chặn; lệnh của màn hình hiện tại đứng trước lệnh chung. Bỏ khối trợ giúp Workspace không bao giờ được hiển thị.
- Gộp luồng Pull/Push của Workspace và Branch, helper màn hình/quay lại và đồng bộ Settings thay cho các đoạn lặp.
- `npm test` chạy được trên Node 22.18+ (tự chọn `--experimental-test-isolation`/`--test-isolation`); test mở thư mục không còn phụ thuộc biến DISPLAY.

## 1.0.8 · bản cài thử

- Ghi log theo lô có giới hạn, giữ thứ tự/rotation và chờ flush khi thoát; khởi động chỉ đọc phần lịch sử gần nhất cần hiển thị.
- Gom cập nhật metadata/ngữ cảnh repo, bỏ sao chép và serialize lặp lại khi lựa chọn không đổi.
- Băm file untracked theo lô khi xác nhận thao tác Git, vẫn phát hiện nội dung thay đổi sau preview; hỗ trợ đường dẫn UTF-8 và xử lý symlink riêng.
- Working tree đọc metadata file theo nhóm, preview chỉ lấy thông tin file được chọn; danh sách tag đọc trực tiếp metadata tag.
- Giảm lọc/tách preview lặp trong Inspector, chuẩn hóa truy vấn một lần và giữ danh sách Inspector/Commit ổn định khi di chuyển; xóa preview cũ khi không còn mục phù hợp.
- Thêm `benchmark:storage` và hồi quy lưu ngữ cảnh, log rotation/flush, tên file Unicode, nhiều batch hash và stale preview. Bộ đầy đủ đạt 208/213, 0 lỗi; 5 ca Unix/Linux bỏ qua trên Windows.

## 1.0.7 · bản cài thử

- Workspace, Branch và Logs chỉ cuộn khi con trỏ chạm mép; giữ hàng đứng yên khi di chuyển trong vùng đang thấy và cập nhật vùng click đúng sau cuộn/resize.
- Tái sử dụng nhóm branch L/R khi refs/bộ lọc không đổi, lập chỉ mục nhãn branch/tag theo SHA và lọc Logs theo phiên bản journal. Tính trạng thái menu/footer một lần, bỏ vòng tìm branch và đối chiếu lựa chọn lồng nhau.
- Đọc HEAD và số file thay đổi bằng một lệnh status porcelain v2 không ghi lại index; gom đường dẫn merge/rebase/bisect trong một lệnh. Kiểm tra cây sạch chỉ đọc dữ liệu cần thiết và vẫn kiểm tra mới trước thao tác ghi.
- Đọc graph song song với metadata worktree/merged; hàng đợi worker quét tuyến tính, giữ thứ tự các job cùng repo và ưu tiên job độc lập. Giữ đếm commit theo lô, giới hạn output đầy đủ và bảo vệ main/master.
- Bổ sung benchmark repo 1.001 branch/2.000 log và CLI 1.002 branch, cùng hồi quy HEAD/rename/worktree, cache thay đổi tại chỗ, phím/chuột sau cuộn và thứ tự job đọc/ghi.

## 1.0.6 · bản cài thử

- Dialog tái sử dụng nền đã làm mờ và nội dung preview đã ngắt dòng; nhập liệu Unicode dài chỉ tính vùng quanh con trỏ. Nền cập nhật lại khi đóng dialog, đổi kích thước/theme hoặc trạng thái tác vụ.
- Danh sách trong dialog giữ vị trí khi di chuyển, chỉ cuộn lúc chạm mép; vùng click bám đúng mục đang hiển thị, đổi tìm kiếm tự điều chỉnh viewport.
- Terminal cập nhật vùng ký tự thay đổi và khôi phục màu/nền/in đậm; Unicode kết hợp, emoji hoặc kiểu ANSI chưa hỗ trợ dùng cách vẽ nguyên dòng an toàn.
- Gộp cập nhật worker/log theo nhịp 16 ms, ưu tiên phím/chuột/resize; giữ xử lý backpressure và xác nhận/Hủy mặc định. Bổ sung benchmark dialog và kiểm thử cache, màu, Unicode, cuộn chuột, nhập nhanh và xác nhận liên tiếp.

## 1.0.5 · bản cài thử

- Repo dùng chấm màu trước tên và số file thay đổi ở cột phải; bỏ các nhãn OK/MOD/ERR/CACHE. Bộ đếm thống nhất Workspace/Branch, tính rename một lần và từng file untracked.
- Tên branch có thay đổi working tree/ahead/behind hoặc lệch remote in đậm màu san hô; giữ màu vàng main/master và L cyan/R tím. Thanh chọn repo Branch có chấm trạng thái và bộ đếm.
- Giảm độ trễ Esc: tách chờ Esc đơn khỏi mã phím nhiều byte, hỗ trợ điều chỉnh cho SSH. Gộp yêu cầu render, vẽ các dòng thay đổi, xử lý stdout backpressure, bỏ dựng Workspace khi đang ở màn hình khác và tái sử dụng định dạng giờ.
- Thêm benchmark TUI trên năm màn hình và kiểm thử render tăng dần, chuỗi phím nhanh, cách ly chuột trong dialog, màu nhánh và bộ đếm Git.

## 1.0.4 · bản cài thử

- Workspace có Pull (`p`) và Push (`P`) theo branch đang chọn hoặc HEAD, chọn remote và preview/xác nhận; giữ bảo vệ main/master, dirty-tree và stale preview.
- Settings thêm `askPushAfterMergeAll`, mặc định tắt. Khi bật, Merge all thành công mới hỏi push nhánh đích từng repo; hủy giữ local, xác nhận kiểm tra lại tất cả repo trước khi push tuần tự, không force/tag.
- Nút Commit / Stage HEAD (`C`) hiện ở cả hai cột Branch, dùng dialog stage/commit và kiểm tra nhánh bảo vệ.

- Workspace: Enter/nhấp đúp tên repo chuyển focus sang Repo overview, Esc/chuột phải về danh sách repo. Overview dùng cột phải khi cửa sổ nhỏ và không làm thay đổi lựa chọn branch phía sau.
- Tab/Shift+Tab đi qua Repo → Overview → Branch; click chọn từng khung, giữ repo/branch đang chọn khi quay lại. Enter ở overview/branch mở thông tin; menu repo chuyển sang phím `o` và nút Menu.
- Workers: chọn job bằng bàn phím/chuột, Enter/nhấp đúp mở chi tiết; đóng về đúng dòng và giữ job khi danh sách cập nhật. Các màn hình Branch, commit/diff, Logs, Settings và working tree giữ quy tắc quay lại từng cấp.

## 1.0.3 · bản cài thử

- Esc/chuột phải không chuyển giữa 5 màn hình chính; dùng phím 1–5 hoặc click tab để chọn màn hình.
- Quay lại từng cấp: Git Graph về danh sách branch, diff commit về danh sách file, chi tiết working tree về danh sách. Giữ vị trí và dữ liệu đang xem.
- Giữ tab chính của màn hình con, menu và thông báo lỗi; Esc đóng đúng ngữ cảnh trước đó. Enter trong Workers không còn đưa về Workspace.
- Cập nhật trợ giúp/footer và kiểm thử Esc, chuột phải, dialog lồng nhau, lỗi đọc preset, lựa chọn branch và tác vụ đọc đang chạy.

## 1.0.2 · bản cài thử

- Sửa so khớp phím tùy chỉnh chưa khai báo khiến mũi tên, Tab, Home/End và Backspace bị hiểu nhầm thành lệnh về Workspace.
- Ghép mã phím terminal trước khi xử lý; hỗ trợ ANSI/SS3, CSI-u, ConPTY, phím lặp/nhả và dữ liệu chia nhỏ. Chặn mã điều khiển không hỗ trợ và nội dung paste kích hoạt nhầm phím tắt.
- Ổn định hướng chọn cột trong Workspace/Git identity; giữ lượt đổi worker khi nhấn nhanh, thêm điều hướng nhanh trong danh sách/menu và Home/End theo cột trong màn hình chi tiết.
- Sửa menu repo khi đổi phím tắt; kiểm tra kết quả bất đồng bộ để thao tác cũ không kéo người dùng về màn hình trước.

## 1.0.1 · bản cài thử

- Sửa mở thư mục Workspace: Windows dùng thao tác mở thư mục mặc định, chờ xác nhận từ lệnh mở và hiển thị lỗi thay vì báo thành công ngay khi spawn.
- Tối ưu Linux CLI/SSH: mở shell tại repo khi không có desktop, `exit` quay lại TUI và làm mới Git; hỗ trợ chọn `shell`/`desktop` qua `KAPYGIT_FOLDER_MODE`.
- Thêm thanh REPO trong Branch, danh sách tìm kiếm lấy từ Workspace và nút trước/sau; giữ ngữ cảnh từng repo, đồng bộ repo đang chọn và giữ repo cũ khi tải lỗi.

- Thêm mở thư mục repo bằng `O` trong Workspace/Branch, menu repo, Ctrl+P và footer; dùng trình quản lý tệp hệ điều hành, giữ TUI hoạt động và không thay đổi trạng thái Git.

- Thêm dialog giữa màn hình cho nhập liệu, menu, thông báo và xác nhận; nền mờ, chặn click/phím xuống nền, hỗ trợ Tab/chuột, chỉnh con trỏ và giữ dữ liệu khi nhập lỗi. Dialog merge hiển thị repo/đích và chỉ thực hiện sau xác nhận.

- Đổi tên màn hình Graph thành Branch trên tab 2, menu và trợ giúp; nhãn HEAD trong danh sách branch in đậm màu hồng san hô.

- Thống nhất action theo ngữ cảnh, tìm lệnh Ctrl+P, phím tùy chỉnh và thao tác chuột; bổ sung điều hướng giữ trạng thái, busy/idle và chống kết quả đọc cũ.
- Thêm so sánh ref, lịch sử theo file, đổi tên branch local, upstream/worktree và danh sách tag. Giữ L cyan/R tím, tên branch bảo vệ màu vàng.
- Thêm preset workspace, xuất/nhập cấu hình, schema, theme, chiều rộng panel, wrap diff và refresh có kiểm soát; giữ tương thích cấu hình phiên bản 1.
- Thêm working tree, stage/unstage file, stage hunk/dòng, commit, stash, xung đột, reflog và phục hồi bằng branch; quản lý worktree/submodule.
- Thêm workflow local cherry-pick/revert, rebase/squash/fixup tuyến tính và bisect; preview và kiểm tra lại trạng thái trước khi ghi, giữ bảo vệ main/master.
- Thêm word diff, tích hợp editor/difftool/clipboard/GitHub PR tùy chọn, custom command Git chỉ đọc, chẩn đoán và che credential trong log.
- Yêu cầu Git 2.38.2 trở lên. Gói cài dùng JavaScript đã build; mã nguồn vẫn chạy TypeScript trực tiếp bằng Node 22.18 trở lên.
- Thêm CI Windows/Linux, E2E TUI, benchmark và kiểm tra gói `.tgz` cài đặt thật. Xem [checklist và giới hạn nghiệm thu](docs/de-xuat-cai-tien-lazygit.md).

## 1.0.0

- Dashboard TypeScript quản lý nhiều repo, worker 1–4, đồng bộ fast-forward, preview merge, Graph/diff, branch/tag, Settings và journal.
- Tên sản phẩm Kapybara Git; lệnh gọi `kapygit`.
