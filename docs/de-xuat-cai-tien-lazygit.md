# Đề xuất cải tiến Kapybara Git tham khảo LazyGit

## Theo dõi triển khai P0–P2

`[x]` = đã triển khai và có kiểm tra; `[ ]` = chưa hoàn tất. Không đánh dấu hoàn thành cả nhóm khi mới xong một phần.

- [x] L cyan/R tím kể cả L/R, chọn dòng và đơn sắc; branch/tag local có xác nhận; lệnh `kapygit`.
- [x] Đổi tên màn hình Graph thành **Branch** (tab 2, menu, trợ giúp); nhãn **HEAD** trong danh sách branch in đậm màu hồng san hô.
- [x] Dialog nhập liệu/menu/xác nhận ở giữa màn hình, có nền mờ và nút chọn/Hủy; thêm branch và merge có kiểm thử bàn phím/chuột, chặn click xuống nền và giữ dữ liệu khi nhập lỗi.
- [x] Điều hướng quay lại từng cấp trong Branch, diff commit và màn hình chi tiết; Esc/chuột phải giữ 5 màn hình chính, màn hình con và thông báo lỗi giữ đúng tab/ngữ cảnh đã mở chúng. Có E2E cho bàn phím, chuột và dialog lồng nhau.
- [x] Workspace có focus riêng Repo overview; Enter/nhấp đúp từ repo, Esc về danh sách, Tab/Shift+Tab và chuột chọn khung, hỗ trợ cửa sổ nhỏ. Workers có chọn job và dialog chi tiết, đóng về đúng dòng. Có E2E tại 74×26, 90×28, 110×36 và kiểm tra hit area của hàng đợi cuộn.
- [x] Pull/Push một branch ở Workspace với preview, Commit / Stage HEAD ở cả hai cột Branch. Tùy chọn hỏi push sau Merge all mặc định tắt, xác nhận riêng các nhánh đích từng repo; hủy, merge lỗi, stale remote và bảo vệ main/master có kiểm thử Git thật bằng remote local.
- [x] Chấm trạng thái repo/bộ đếm file và màu tên branch đồng nhất; tối ưu Esc, gộp render và cập nhật dòng thay đổi trên toàn TUI. Có [benchmark trước/sau](tui-performance.md) và kiểm thử Git, Unicode, mã phím chia nhỏ, dialog/chuột và render tăng dần.
- [x] Tối ưu tiếp dialog: tái sử dụng nền/preview, viewport menu ổn định, nhập dài quanh con trỏ; ưu tiên input so với cập nhật nền và chỉ gửi vùng ký tự thay đổi, giữ màu/Unicode an toàn. Có [số đo 1.0.5 → 1.0.6](tui-performance.md), kiểm thử đối chiếu terminal có màu và [ảnh menu cuộn](dialog-menu.png).
- [x] Tối ưu Workspace/Branch/Logs với danh sách cuộn ở mép, cache nhóm/lọc và nhãn theo SHA; gom đọc trạng thái/operation Git, quét hàng đợi worker tuyến tính nhưng giữ thứ tự cùng repo. Có hồi quy worktree/HEAD/rename, nhấp sau cuộn, cache refs thay đổi tại chỗ và ưu tiên đọc/ghi; xem [benchmark 1.0.7](processing-performance.md) và [ảnh Branch](branch-scroll.png).
- [x] Rà soát tiếp lưu trữ/Inspector/preview Git: ghi log theo lô, chỉ đọc cửa sổ lịch sử cần thiết, cập nhật ngữ cảnh theo lô, giảm chuẩn hóa/tách dòng lặp, băm untracked theo lô nhưng vẫn đọc mới khi xác nhận. Bổ sung `benchmark:storage` và kiểm thử thứ tự log/flush/rotation, Unicode, nhiều batch, stale preview, con trỏ và click sau cuộn. Bản **1.0.8** đạt **208/213**, 0 lỗi; 5 ca Unix/Linux bỏ qua trên Windows.

Bản **1.0.7**: `npm run check` đạt **200/204**, 0 lỗi, bốn ca Unix/Linux bỏ qua trên Windows; bộ UI/input/render/lưu trữ với entry CLI JavaScript từ `.tgz` đạt **102/103**, một ca Linux bỏ qua. So với build 1.0.6, trên fixture đã mô tả: trạng thái repo **240.586 → 125.600 ms** (10 → 4 lệnh Git), kiểm tra cây sạch **226.461 → 39.396 ms** (10 → 2 lệnh). Phím mũi tên ở Branch 1.002 branch đạt **4.70 → 1.23 ms** trung vị; menu Ctrl+P **10.27 → 1.29 ms**. Giữ phần đếm commit theo lô và đọc đầy đủ stdout; xem [phương pháp và giới hạn số đo](processing-performance.md).

Bản **1.0.6**: `npm run check` đạt **191/194**, 3 bài Unix/Linux bỏ qua trên Windows; bộ dialog/input/render/chuột/lưu trữ/TUI với entry JavaScript từ `.tgz` đạt **80/81**, 1 bài Linux bỏ qua. Có **38/38** ca unit cuối, gồm fixture ANSI tường minh cho môi trường `NO_COLOR`. Thử cùng fixture so với 1.0.5: trung vị gõ dialog **1.67 → 0.42 ms**, phím ↓ trong menu **1.19 → 0.41 ms**, dựng lại preview 1.000 dòng **3.684 → 0.075 ms**, dữ liệu ANSI mỗi ký tự **579 → 163 byte**. Mở/đóng dialog có ít mẫu và biến động; Esc đơn giữ khoảng 45 ms. Xem phương pháp/giới hạn tại [báo cáo](tui-performance.md).

Bản **1.0.5**: `npm run check` đạt **181/184**, 3 bài Unix/Linux bỏ qua trên Windows. Bộ input/render/chuột/lưu trữ/TUI chạy với CLI JavaScript từ `.tgz` đạt **75/76**, 1 bài Linux bỏ qua; gồm thử terminal chậm phát `drain`, chuỗi phím dồn, click không lọt nền dialog và số file nhất quán giữa hai màn hình. Benchmark 15 lần Esc trên năm màn hình: p50 **511.77 → 45.45 ms**, p95 **521.67 → 52.64 ms**. Xem [repo](repository-status.png), [branch](branch-status.png) và [cách đo](tui-performance.md).

Kiểm tra cuối phát hiện và sửa hai byte Esc liên tiếp bị giữ như tiền tố mã phím: cả hai thao tác quay lại nay thực hiện ngay theo thời gian chờ Esc. Sau sửa, **29 bài unit input/render/chuột và 4 E2E từ gói cuối đều đạt**, gồm Esc liên tiếp từ diff về danh sách file rồi về Branch.

Bản **1.0.4**: lượt `npm run check` độc lập cuối đạt **162/165**, 3 bài Unix/Linux bỏ qua trên Windows. Bộ input/chuột/lưu trữ/TUI với CLI JavaScript trong `.tgz` đạt **62/63**, 1 bài Linux bỏ qua; sau sửa luồng hủy/chọn lại remote, kiểm lại 3 luồng Branch Push, Workspace Pull/Push và push các nhánh đích riêng từng repo, đều đạt. Có kiểm tra `dev`/`release/api`, repo không tích, hủy push, merge lỗi và remote đổi sau preview. Xem [Settings](merge-push-setting.png), [dialog push](merge-push.png), [Workspace focus](workspace-focus.png).

Bản **1.0.3**: `npm run check` đạt **147/150**, 3 bài Unix/Linux bỏ qua trên Windows; kiểm thử input/chuột/TUI với CLI JavaScript trong `.tgz` đạt **41/42**, 1 bài `/bin/sh` bỏ qua. Các ca hồi quy kiểm tra cả 5 màn hình chính, Branch → Git Graph → danh sách branch, diff → danh sách file, working tree, commit mở từ reflog, thông báo lỗi và tab chính được giữ nguyên. Xem [ảnh minh họa quay lại trong Branch](branch-back.png).
- [x] Sửa phím chưa được gán bị so khớp nhầm về Workspace; rà soát mũi tên/Tab/Home/End/Backspace, xử lý mã phím chia nhỏ và giao thức mở rộng, nhấn lặp, paste, phím tùy chỉnh trong menu và kết quả điều hướng cũ. Có kiểm thử byte-split và E2E trên các màn hình/dialog; xem [bộ giải mã](../src/terminal-keys.ts), [test input](../test/terminal-input.test.ts) và [test TUI](../test/tui.test.ts).

Bản sửa **1.0.2**: `npm run check` đạt **141/144**, 3 bài Unix/Linux bỏ qua trên Windows. Sau các bổ sung hồi quy cuối, bộ kiểm thử input/chuột/TUI với CLI JavaScript trong `.tgz` đạt **37/38**, 1 bài `/bin/sh` bỏ qua; gồm nhập chậm, mã phím bị chia nhỏ, mọi màn hình chính, dialog, cấu hình phím một phần và chuyển sang Logs khi tác vụ chưa xong. `kapygit --version` trong gói trả `1.0.2`.
- [x] Mở thư mục Workspace bằng thao tác bản địa có nhận lỗi; Linux CLI/SSH mở shell tại repo và khôi phục/làm mới TUI khi thoát. Branch có thanh chọn repo, tìm kiếm theo danh sách Workspace, giữ ngữ cảnh từng repo và xử lý lỗi tải.

Bổ sung trong gói thử **1.0.1**: lượt kiểm tra đầy đủ đạt **130/133**, 3 bài dành cho Unix/Linux bỏ qua trên Windows; kiểm tra trực tiếp nội dung `.tgz` tại đường dẫn `node_modules` đạt **22/23**, 1 bài `/bin/sh` cần Linux. Đã xác nhận click nút thư mục của Workspace mở đúng Explorer và kiểm thử shell tương tác trả quyền điều khiển về TUI. Test Linux `/bin/sh` đã có trong [E2E](../test/tui.test.ts), chưa chạy trên Linux thật trong phiên này. Xem [ảnh bộ chọn repo](branch-repos.png) và [mã mở thư mục/shell](../src/external-tools.ts).
- [x] P0: action registry dùng chung phím/menu/chuột/help, tìm lệnh và lý do bị chặn.
- [x] P0: context/điều hướng và vòng đời busy/idle; chống double-submit và kết quả cũ.
- [x] P0: sửa fixture Windows/Linux, cấu hình CI đa nền tảng và E2E điều khiển input, chờ idle thật.
- [x] P1: so sánh hai ref, diff file/binary/rename và lọc lịch sử theo file.
- [x] P1: đổi tên branch local; upstream và worktree; danh sách tag riêng.
- [x] P1: schema, kế thừa cấu hình, preset và xuất/nhập; tùy chỉnh phím có kiểm tra.
- [x] P1: refresh có tuổi dữ liệu, gộp job trùng và phát hiện thay đổi ngoài app.
- [x] P1: chẩn đoán có số đo, redaction, cheatsheet và kiểm tra gói cài đặt thật.
- [x] P2: working tree, chọn nhiều file, stage/unstage file, stage hunk/dải dòng và commit có preview.
- [x] P2: xem/apply/pop/drop stash; danh sách xung đột, mở editor, stage và tiếp tục/skip/hủy workflow.
- [x] P2: xem reflog và tạo branch phục hồi; liệt kê/tạo/mở/xóa worktree an toàn; mở/cập nhật submodule đã chọn.
- [x] P2: cherry-pick/revert, rebase/squash/fixup/bisect có bảo vệ và vòng đời riêng.
- [x] P2: word diff và tích hợp tùy chọn editor/difftool/clipboard/GitHub PR; custom command Git chỉ đọc.

### Bằng chứng và giới hạn nghiệm thu

| Nhóm | Mã nguồn và kiểm tra |
| --- | --- |
| P0 | [Action registry](../src/actions.ts), [điều hướng/tác vụ](../src/navigation.ts), [controller](../src/inspect-controller.ts), [dialog](../src/dialog-view.ts), [kiểm thử dialog](../test/dialog.test.ts), [unit](../test/p0-p1.test.ts), [render/chuột](../test/rendering.test.ts), [E2E TUI](../test/tui.test.ts), [CI](../.github/workflows/ci.yml). |
| P1 | [Đọc/so sánh Git](../src/git-inspect.ts), [preset](../src/profiles.ts), [schema](../schema/config.schema.json), [cheatsheet sinh tự động](keybindings.md), [benchmark](benchmark.md), [kiểm tra gói cài](../scripts/package-smoke.ts). |
| P2 | [Workflow Git và preview](../src/git-operations.ts), [working tree/danh sách](../src/inspect-view.ts), [công cụ ngoài](../src/external-tools.ts), [custom command](../src/custom-commands.ts), [kiểm thử workflow](../test/workflow.test.ts). |

Đã kiểm tra tại Windows với Node 26.8.1/Git 2.56.0. `npm run check` đạt: **117 bài, 115 qua, 0 lỗi, 2 bỏ qua do chỉ áp dụng Unix**; typecheck đạt. Gói `.tgz` được cài vào thư mục riêng có khoảng trắng và chạy E2E qua JavaScript đã biên dịch, gồm worker. Bộ E2E của gói cài đạt **7/7**, gồm dialog thêm branch, xác nhận merge, giữ giá trị nhập lỗi và khôi phục input sau lỗi editor bằng executable giả lập. Đã thử điều hướng Branch/Tags/Working tree/Settings trong terminal thật và chạy `run.bat --version`. Xem [changelog](../CHANGELOG.md), [ảnh Branch](graph-branches.png), [ảnh working tree](working-tree.png), [dialog thêm branch](dialog-branch.png) và [dialog merge](dialog-merge.png). Không phát hành package hoặc push thay đổi lên remote trong đợt này.

- [x] Chạy matrix GitHub Actions thực tế trên Windows/Linux, Node 22.18/24 và Git tối thiểu 2.38.2: [run #17](https://github.com/cmm-cmm/kapybara-git/actions/runs/42360294578) xanh cả 5 job, gồm `package:smoke` trên Linux và Windows.
- [ ] Kiểm tra thủ công editor/difftool/clipboard/trình duyệt trên từng hệ điều hành. Linux (bản 1.0.9): `npm run acceptance` chạy gói đã cài trong terminal thật và xác nhận shell tại repo, `KAPYGIT_EDITOR`, `git difftool`, `xclip` và `xdg-open` được gọi đúng đối số/dữ liệu rồi TUI nhận lại phím. Đây là executable giả lập; chưa mở ứng dụng thật trên Windows/macOS hoặc desktop Linux.
- [ ] Bộ giải quyết xung đột chọn ours/theirs theo từng hunk, undo/redo tổng quát, custom script tùy ý và tích hợp hosting ngoài GitHub là phần mở rộng, chưa triển khai.

Rebase/squash/fixup chỉ nhận đoạn lịch sử tuyến tính, từ chối đoạn có merge commit. Giải quyết xung đột hiện dùng editor rồi stage rõ ràng; không tự đánh dấu đã giải quyết. Custom command chỉ nhận executable `git` và nhóm lệnh đọc đã kiểm tra, truyền mảng đối số không qua shell. Preset không chứa Git identity, credential hoặc cache kết nối. `main/master` và các nhánh bảo vệ bổ sung vẫn bị kiểm tra lại trước mọi thao tác ghi lên branch/index/working tree; không có push branch, force-delete hay reset hard.

## Phạm vi và nguồn tham khảo

Ngày đối chiếu: **04/11/2026**. Tên sản phẩm: **Kapybara Git**; lệnh gọi: **`kapygit`**.

Đã xem README, cấu hình, phím tắt, controller branch/tag, hướng dẫn kiến trúc, kiểm thử tích hợp, busy/idle, profiling, diff renderer và workflow CI/phát hành của [LazyGit tại commit `0002c035`](https://github.com/jesseduffield/lazygit/tree/0002c0354770ff8ec6abe4d5ab4d025ea40e1619). Đối chiếu với mã nguồn Kapybara Git trong workspace hiện tại, bao gồm các thay đổi branch/tag của đợt này. Đây là đánh giá tài liệu và các phần mã nguồn liên quan; chưa chạy hoặc đo hiệu năng LazyGit, chưa audit toàn bộ dự án.

**Định hướng:** tiếp thu cách tổ chức thao tác của LazyGit, giữ thế mạnh quản lý nhiều repo, merge có preview và worker của Kapybara Git. Không cần chuyển sang Go hoặc thêm thư viện giao diện để thực hiện các ưu tiên dưới đây.

## Đối chiếu ban đầu với Kapybara Git

Bảng và các tiêu chí đề xuất phía dưới ghi lại trạng thái trước khi triển khai P0–P2. Trạng thái hoàn thành hiện tại được cập nhật ở checklist đầu tài liệu; các mô tả “chưa có” trong bảng là cơ sở của đề xuất ban đầu.

| Hạng mục | Điều đã kiểm tra ở LazyGit | Kapybara Git hiện tại | Khoảng trống nên xử lý |
| --- | --- | --- | --- |
| Thao tác theo ngữ cảnh | Phím và thao tác tách theo panel; controller có lý do vô hiệu hóa. [Phím tắt](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/keybindings/Keybindings_en.md), [branch controller](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/pkg/gui/controllers/branches_controller.go). | Có Ctrl+P, footer click được và trợ giúp riêng; điều phối chủ yếu ở `src/cli.ts`. | Menu/footers cần phản ánh đối tượng và cột đang chọn; báo trước lý do không thể thực hiện. |
| Branch và tag | Có tạo, xóa, đổi tên branch, upstream; tag có chọn remote để push. [Phím tắt](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/keybindings/Keybindings_en.md). | Đã bổ sung tạo/xóa branch local, tạo/xóa local/push tag và xác nhận. | Bổ sung đổi tên branch local, xem upstream/worktree; quản lý tag thành danh sách riêng khi repo có nhiều tag. |
| Duyệt và so sánh lịch sử | Có tìm kiếm, đánh dấu mốc và so sánh hai commit/ref. [Tính năng](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/README.md#compare-two-commits), [tìm kiếm](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Searching.md). | Có Graph, tìm branch/commit/tag, duyệt file diff; diff commit hiện so với parent đầu tiên. | Chưa có so sánh tùy chọn giữa hai ref hoặc lọc lịch sử theo đường dẫn file. |
| Bố cục và màu | Có cấu hình panel, màu dòng chọn, chuột và chế độ kích thước cửa sổ. [Cấu hình](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Config.md). | Đã có footer xuống dòng, ACTIVITY 5 dòng, chuột và màu L/R. | Cần tập trung menu theo tác vụ, kiểm tra mọi kích thước và giữ màu từng ký tự khi chọn dòng. |
| Cập nhật dữ liệu | Có auto-fetch, auto-refresh và phát hiện thay đổi ref từ bên ngoài. [Cấu hình](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Config.md). | Có cache status, tải lại thủ công và worker 1–4; job cùng repo được xếp tuần tự. | Dữ liệu có thể cũ khi Git được dùng ngoài ứng dụng; cần hiển thị tuổi dữ liệu và cập nhật có kiểm soát. |
| Phục hồi | Có undo/redo dựa trên reflog với giới hạn rõ ràng. [Undo/Redo](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Undoing.md). | Có journal và hủy merge; chưa có trình duyệt reflog. | Ưu tiên xem reflog và tạo nhánh phục hồi; không hứa hoàn tác mọi thao tác. |

Mã nguồn liên quan: [CLI](../src/cli.ts), [Graph](../src/graph-view.ts), [Git graph/diff](../src/git-graph.ts), [branch](../src/git-branches.ts), [tag](../src/git-tags.ts), [worker](../src/pool.ts), [cấu hình](../src/store.ts).

## Ma trận học hỏi toàn diện

Các điểm dưới đây bổ sung cho phần đối chiếu phía trên. Mục tiêu là học cả cách phát triển một TUI trưởng thành, không chỉ sao chép danh sách tính năng. **P0** là nền tảng cần ưu tiên, **P1** là nâng cấp sử dụng hằng ngày, **P2** là mở rộng sau khi nền tảng ổn định.

| Nhóm | Điểm đáng học | Áp dụng vào Kapybara Git | Ưu tiên |
| --- | --- | --- | --- |
| Khám phá thao tác | Binding, mô tả và điều kiện thực hiện gắn với context | Một action registry sinh menu, phím, trợ giúp và vùng click; hiển thị lý do bị chặn | P0 |
| Focus và quay lại | Context quản lý state và điều hướng | Lưu stack màn hình thay cho nhiều cờ `backTo…`; trở lại đúng repo, ref, commit và vị trí cuộn | P0 |
| Hiển thị | Theme, panel và dòng chọn có cấu hình | Giữ L/R riêng màu; màu không phải tín hiệu duy nhất; mặc định không đòi Nerd Font; test Unicode/resize/đơn sắc | P0 |
| Thao tác chuột | Các panel và menu là đối tượng tương tác thực | Dùng chung action với bàn phím, giữ trái chọn/phải back; không để click xuyên modal hoặc thành ký tự ô nhập | P0 |
| Busy/idle | Theo dõi tác vụ đang xử lý đến khi UI nhận kết quả | Có tín hiệu idle thật cho kiểm thử; chặn double-submit; kết quả của repo cũ không ghi đè màn hình mới | P0 |
| Nhiều lựa chọn | Thao tác trên danh sách đối tượng đã chọn | Mở rộng có chọn lọc từ batch repo hiện có; preview liệt kê từng ref và kết quả từng repo, không ghi mơ hồ “thành công” toàn bộ | P1 |
| Working tree | Stage theo file/hunk/dòng và tạo commit | Thêm màn hình thay đổi chưa commit, bắt đầu bằng stage file và commit; không tự stage mọi thứ khi người dùng chưa chọn | P2 |
| Stash | Danh sách stash và thao tác trong cùng TUI | Xem diff stash trước; apply/pop/drop có xác nhận và xử lý xung đột; không tự stash khi chỉ duyệt Graph | P2 |
| Diff | Renderer thay thế, xem file và lọc lịch sử | Giữ renderer tích hợp; bổ sung so sánh hai ref, word diff và mở difftool tùy chọn sau đó | P1–P2 |
| Chất lượng lịch sử | Cherry-pick, revert, rebase, squash/fixup, bisect | Lập gói workflow nâng cao riêng; mỗi thao tác có preview, trạng thái tiếp tục/hủy và kiểm tra branch bảo vệ | P2 |
| Xung đột | Panel giải quyết từng phần và menu tiếp tục/hủy | Trước hết liệt kê file xung đột và mở editor; sau đó mới hỗ trợ chọn hunk, không tự đánh dấu đã giải quyết | P1–P2 |
| Worktree | Liệt kê, tạo và chuyển nơi làm việc | Hiện đường dẫn worktree của branch; mở repo tương ứng trước, thêm tạo worktree sau; không xóa thư mục có dữ liệu chưa lưu | P1–P2 |
| Submodule | Theo dõi submodule trong panel riêng | Hiện SHA, dirty và trạng thái lệch; mở submodule như repo; mọi cập nhật đệ quy phải được chọn rõ | P2 |
| Reflog | Phục hồi dựa trên lịch sử ref với giới hạn rõ | Xem reflog và tạo branch cứu hộ; không coi đây là cơ chế đảo ngược mọi thay đổi | P1–P2 |
| Repo và cấu hình | Repo gần đây, config toàn cục/repo, schema | Giữ context/cache đã có; thêm tìm repo, cấu hình có nguồn kế thừa, preset có tên và xuất/nhập được kiểm tra | P1 |
| Tùy biến | Keybinding, command và prompt theo context | Tùy chỉnh phím qua action ID, kiểm tra trùng phím; custom command là tính năng tùy chọn tách riêng | P1–P2 |
| Công cụ ngoài | Editor, diff tool, clipboard và PR/hosting | Phát hiện công cụ trước khi gọi; có fallback; tích hợp hosting tùy chọn, không buộc đăng nhập để dùng Git local | P2 |
| Quan sát vận hành | Command log, debug và profiling | Journal có duration, repo, action, exit code; che token trong URL; đo CPU/heap/render và thời gian Git | P0–P1 |
| Chất lượng sản phẩm | E2E trên phiên thật, fixture và CI nhiều phiên bản Git | Kiểm thử chuỗi phím/chuột đến trạng thái Git cuối cùng; lưu fixture khi lỗi; xác định Git tối thiểu trước khi lập matrix | P0 |
| Tài liệu và phát hành | Cheatsheet sinh tự động, demo, bản phát hành có kiểm tra | Sinh docs từ registry; hướng dẫn `kapygit`, changelog và kiểm tra gói trên máy sạch; giữ runtime không có dependency JS bên thứ ba | P1 |

Nguồn cho ma trận: [kiến trúc](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/dev/Codebase_Guide.md), [phím/context](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/keybindings/Keybindings_en.md), [cấu hình](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Config.md), [busy/idle](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/dev/Busy.md), [tính năng](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/README.md#features). Mức ưu tiên và cách áp dụng là đề xuất cho Kapybara Git, không phải tuyên bố của LazyGit.

## Các cải tiến ưu tiên

### P0 — Thao tác rõ đối tượng, thống nhất chuột và bàn phím

Tạo danh mục action dùng chung cho handler phím, footer, Ctrl+P và trợ giúp. Mỗi action có tên, phạm vi, đối tượng, điều kiện thực hiện, lý do bị chặn và bước xác nhận. Học cách LazyGit khai báo binding/controller, triển khai bằng TypeScript hiện có. [Branch controller](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/pkg/gui/controllers/branches_controller.go).

- Cột branch ưu tiên thêm/xóa branch; cột commit ưu tiên tag và xem diff. Ctrl+P tìm được action theo tên.
- Ghi rõ “local” và remote đích; dòng L/R không khiến người dùng hiểu rằng xóa local sẽ xóa cả remote.
- Hiển thị lý do bị chặn, ví dụ nhánh đang checkout/worktree, chưa merge hoặc được bảo vệ. Core Git vẫn kiểm tra lại khi thực thi.
- Giữ **L cyan, R tím ngay trong L/R**, giữ ký tự khi chạy đơn sắc. Chuột trái chọn/thực hiện; chuột phải quay lại.

**Nghiệm thu:** một action cho kết quả giống nhau khi gọi bằng phím, footer hoặc menu; Esc/chuột phải hủy mà không ghi Git; resize không làm lệch vùng click. Giữ các tab 1 Workspace, 2 Graph, 3 Logs, 4 Workers, 5 Settings và ACTIVITY tối thiểu 5 dòng.

### P0 — Tách kiến trúc theo context và vòng đời tác vụ

LazyGit phân chia command Git, model, context, controller, presentation và task; hướng dẫn kiến trúc cũng thừa nhận quá trình tách logic khỏi cấu trúc GUI trung tâm còn tiếp diễn. Bài học là tách theo trách nhiệm khi cần, không sao chép nguyên số lượng lớp của dự án Go. [Codebase Guide](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/dev/Codebase_Guide.md).

Với Kapybara Git, giữ `git-*.ts` làm lớp thao tác Git, `*-view.ts` làm renderer. Chuyển dần handler Graph, Settings và Workspace khỏi `cli.ts`; bổ sung registry action và stack điều hướng có kiểu dữ liệu. Job có `requestId`, repo và phiên bản context để bỏ qua kết quả UI đã lỗi thời, trong khi vẫn ghi log kết quả Git thực tế.

Tín hiệu busy phải bao phủ cả Git lẫn việc áp dụng kết quả lên UI. Kiểm thử không chỉ chờ một khoảng thời gian rồi đoán màn hình đã xong. Lịch refresh đang chờ tới hạn không được khiến app luôn busy; job thực sự được chạy mới tính busy. [Thiết kế busy/idle của LazyGit](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/dev/Busy.md).

**Nghiệm thu:** chuyển repo/màn hình khi job đọc đang chạy không đổi dữ liệu nhầm; mutation không chạy hai lần khi giữ phím/click nhanh; lỗi và cancel quay đúng context. Không dừng cưỡng bức một lệnh Git đang ghi chỉ để làm UI có vẻ rảnh.

### P0 — Kiểm thử đáng tin trên Windows và Linux

Đưa các lỗi nền hiện có về CRLF, tên file không hợp lệ trên Windows và đường dẫn Git include vào danh sách sửa riêng. Tách fixture theo hệ điều hành; đặt `core.autocrlf` trong repo tạm thay vì dựa vào cấu hình thật. Chạy `npm run check` trên cả hai nền tảng.

**Nghiệm thu:** không phát sinh lỗi mới; sau khi sửa nhóm lỗi nền, toàn bộ kiểm thử tương thích nền tảng đạt. Có kiểm thử thao tác branch/tag với bare remote, worktree, cấu hình bảo vệ bổ sung, dòng L/R đang chọn và terminal 74×26. Các kiểm thử không sửa global config thật.

Học thêm cơ chế E2E của LazyGit: tạo repo mẫu, chạy phiên thật, gửi input, chờ idle rồi kiểm tra cả UI và Git. Fixture lỗi có thể giữ lại để tái hiện thay vì chỉ giữ ảnh màn hình. CI của LazyGit kiểm thử unit trên Windows/Linux và integration với nhiều phiên bản Git; Kapybara Git nên xây matrix riêng phù hợp Node và Git thực tế của mình. [E2E](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/pkg/integration/README.md), [CI](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/.github/workflows/ci.yml).

### P1 — So sánh hai ref và tìm lịch sử theo file

Cho phép đánh dấu ref A, chọn B rồi xem `A → B`: danh sách file, số dòng thay đổi và diff. Thêm lọc lịch sử theo đường dẫn file; giữ tìm kiếm commit theo dạng di chuyển giữa kết quả để không mất cấu trúc graph. [So sánh của LazyGit](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/README.md#compare-two-commits), [tìm kiếm](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Searching.md).

**Nghiệm thu:** chỉ đọc Git, không checkout; xử lý file đổi tên, binary, ref trùng tên branch/tag và đường dẫn có khoảng trắng. Giữ giới hạn tải và đưa việc đọc diff vào worker.

### P1 — Hoàn thiện branch, tag và cấu hình theo repo

- Thêm đổi tên branch local không được bảo vệ; xem upstream, ahead/behind và nơi branch đang được dùng làm worktree.
- Thêm danh sách tag riêng có lọc tên, loại, commit và ngày; hiện tại thao tác tag dựa vào commit đang chọn.
- Hiển thị rõ giá trị kế thừa từ ứng dụng và giá trị ghi đè theo repo. Cho phép xuất/nhập cấu hình đã kiểm tra, không gộp credential vào file xuất.

LazyGit có nhóm branch/remotes/tags và cấu hình theo repo; Kapybara Git đã có metadata/context theo repo nên cần mở rộng phần hiển thị, không xây lại cơ chế lưu. [Phím tắt](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/keybindings/Keybindings_en.md), [cấu hình](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Config.md).

**Nghiệm thu:** thay đổi metadata được lưu qua lần mở sau; đổi tên không ghi đè nhánh khác; mọi lệnh ghi vẫn tuân thủ bảo vệ. Không bật xóa remote hoặc push branch trong gói cải tiến này.

### P1 — Làm mới có trạng thái và ít công việc lặp

Hiển thị thời điểm đọc Git gần nhất, trạng thái cache và lỗi tải mới. Khi quay lại Graph hoặc phát hiện ref thay đổi, xếp một job tải lại cho repo đó; gộp job trùng, ưu tiên repo đang xem. Auto-fetch có thể là thiết lập riêng; chỉ fetch refs, không tự checkout, merge hoặc fast-forward. Ý tưởng tham khảo các chế độ refresh của [LazyGit](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Config.md).

**Nghiệm thu:** worker không vượt 1–4; cùng repo không có hai job Git chạy đồng thời; mất mạng không khóa TUI; giữ cursor theo ref/SHA khi danh sách thay đổi. Số đo repo mẫu và cách lặp lại nằm trong [benchmark](benchmark.md), không phải cam kết hiệu năng cho mọi repo.

### P1 — Cấu hình, chẩn đoán và phát hành có thể kiểm chứng

Sinh JSON schema và bảng phím tắt từ định nghĩa ứng dụng; thêm migration có phiên bản, kiểm tra giá trị và thông báo giá trị lấy từ đâu. Giữ cấu hình app/repo hiện có; preset có tên là lớp bổ sung, không thay thế context đang lưu. Tách chuỗi giao diện thành catalog tiếng Việt để chỉnh thuật ngữ nhất quán, có thể bổ sung ngôn ngữ sau. Đây là cách áp dụng các hướng schema, i18n và cheatsheet của [kiến trúc LazyGit](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/dev/Codebase_Guide.md).

Thêm chế độ chẩn đoán tùy chọn với thời gian job/render và số lệnh Git; dùng công cụ profiling của Node khi phát triển để tìm điểm nghẽn trước khi tăng cache/worker. Không sao chép cổng pprof của Go sang ứng dụng Node. [Cách LazyGit đo CPU và bộ nhớ](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/dev/Profiling.md).

Chuẩn hóa quy trình phát hành: kiểm tra version TUI/CLI, test, lockfile, nội dung gói và hướng dẫn cài gỡ `kapygit`; kiểm tra chạy từ đường dẫn có khoảng trắng và thư mục ngoài repo. Workflow phải có chốt kiểm tra trước khi phát hành; chưa xuất bản package trong giai đoạn đề xuất. [Workflow phát hành LazyGit](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/.github/workflows/release.yml).

**Nghiệm thu:** config cũ được di chuyển có kiểm soát; schema/cheatsheet khớp app; báo cáo chẩn đoán không lộ credential; `kapygit --version` và TUI cùng version; artifact đã thử trong môi trường sạch.

### P2 — Công cụ phục hồi và xử lý xung đột

Bắt đầu bằng trình xem file xung đột và reflog chỉ đọc. Cho phép tạo nhánh phục hồi từ SHA đã chọn qua preview. Cân nhắc stage/commit/stash và xử lý từng hunk ở giai đoạn riêng vì đây là thao tác ghi index/working tree, khác phạm vi duyệt diff hiện tại. LazyGit có các luồng này nhưng không nên bổ sung đồng loạt. [Tính năng](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/README.md#features), [giới hạn undo](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Undoing.md).

**Nghiệm thu:** không gọi phục hồi là “undo mọi thứ”; không hứa khôi phục nội dung working tree đã bỏ hoặc đảo ngược push lên remote. Giữ nguyên hủy merge và kiểm tra dirty tree hiện có.

### P2 — Mở rộng Git workflow theo từng khả năng

Thứ tự phù hợp: xem working tree → stage/unstage theo file → commit → stash → chọn hunk → cherry-pick/revert → rebase/bisect. Mỗi bước cần mô hình trạng thái riêng và đường lui rõ ràng trước khi thêm bước tiếp theo. Diff renderer ngoài, editor, clipboard và PR là tích hợp tùy chọn; khi thiếu công cụ vẫn dùng được chức năng cốt lõi. [Tính năng LazyGit](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/README.md#features), [diff renderer](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Custom_DiffRenderers.md).

**Nghiệm thu:** trước thao tác phải thể hiện repo, branch, file/ref và phạm vi thay đổi. Có test lỗi hook, xung đột, file binary, file ngoài index và thao tác bị gián đoạn. Mọi thao tác ghi lên `main/master`, kể cả commit, reset hoặc rebase, đều bị chặn; pull vẫn chỉ fast-forward theo chính sách hiện tại.

## Lộ trình và tiêu chí nghiệm thu

| Đợt | Nội dung | Quy mô tương đối | Điều kiện hoàn tất |
| --- | --- | --- | --- |
| 1 | Chuẩn hóa action/context, busy/idle; ổn định test đa nền tảng | Vừa–lớn | Menu/phím/chuột nhất quán, không nhận kết quả UI cũ, kiểm tra bảo vệ vẫn đạt |
| 2 | So sánh ref, lọc file, danh sách tag, đổi tên branch local | Lớn | Thao tác đọc không đổi Git; thao tác ghi có preview và không tác động branch bảo vệ |
| 3 | Refresh có trạng thái, schema/preset, profiling, reflog chỉ đọc và quy trình phát hành | Lớn | Không tăng job trùng; có số đo; config cũ vẫn mở được; gói chạy được ngoài repo |
| 4 | Working tree, stash, worktree/submodule và Git workflow nâng cao | Rất lớn, chia nhiều đợt nhỏ | Mỗi khả năng có preview, tiếp tục/hủy, E2E và bảo vệ branch xuyên suốt |

Quy mô là đánh giá tại thời điểm đề xuất. Các đợt 1–4 đã có phần triển khai và kiểm thử được đánh dấu ở đầu tài liệu; phần nghiệm thu CI/công cụ ngoài còn mở được ghi riêng, không coi cấu hình workflow là một lần chạy CI thành công.

## Những thay đổi cần cân nhắc riêng

- **Không sao chép phím tắt nguyên trạng:** LazyGit dùng phím theo context; Kapybara Git phải giữ các phím và quy tắc chuột người dùng đã chọn. Có thể thêm tùy chỉnh phím sau khi có action registry. [Tùy chỉnh phím](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/keybindings/Custom_Keybindings.md).
- **Không đồng nhất “main branch” của LazyGit với chính sách bảo vệ của Kapybara Git:** `main/master` ở đây luôn chỉ xem/pull, không merge nguồn/đích, không push/xóa/đổi tên. Các action mới phải kiểm tra cả core và UI.
- **Chưa đề xuất bật force checkout, reset hard, force push, rebase/amend hàng loạt hoặc xóa remote.** Các thao tác này thay đổi phạm vi và chính sách an toàn hiện có.
- **Custom command có phạm vi giới hạn:** bản hiện tại chỉ hỗ trợ Git chỉ đọc qua executable + mảng đối số đã kiểm tra; không chèn branch/path vào shell string. Script tùy ý cần thiết kế quyền riêng. [Custom command của LazyGit](https://github.com/jesseduffield/lazygit/blob/0002c0354770ff8ec6abe4d5ab4d025ea40e1619/docs/Custom_Command_Keybindings.md).
- **Không cần đổi tên dữ liệu lưu chỉ vì lệnh gọi là `kapygit`:** giữ tương thích thư mục cấu hình, cache và journal hiện tại của Kapybara Git. `npm link` chỉ đăng ký lệnh, không phát hành package.
