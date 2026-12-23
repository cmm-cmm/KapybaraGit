<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="icon/kapybara-git-brand-kit/kapybara-git-logo-dark-transparent.png">
    <img alt="Kapybara Git" src="icon/kapybara-git-brand-kit/kapybara-git-logo-full-transparent.png" width="340">
  </picture>
</h1>

<p align="center"><b>&gt;_ MULTI-REPO • SYNC • MERGE • GRAPH</b></p>

<p align="center">
  <a href="https://github.com/cmm-cmm/KapybaraGit/actions/workflows/ci.yml"><img alt="Check" src="https://github.com/cmm-cmm/KapybaraGit/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/cmm-cmm/KapybaraGit/releases"><img alt="Release" src="https://img.shields.io/github/v/release/cmm-cmm/KapybaraGit?include_prereleases&amp;label=release"></a>
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Rust 1.89+" src="https://img.shields.io/badge/rust-1.89%2B-orange">
  <img alt="Git 2.38.2+" src="https://img.shields.io/badge/git-2.38.2%2B-f05032">
  <a href="https://www.npmjs.com/package/kapygit"><img alt="npm" src="https://img.shields.io/npm/v/kapygit"></a>
  <img alt="Linux · Windows" src="https://img.shields.io/badge/n%E1%BB%81n%20t%E1%BA%A3ng-Linux%20%C2%B7%20Windows-555">
</p>

<p align="center"><b>Tiếng Việt</b> · <a href="README.en.md">English</a> · <a href="https://kapybara.konexforge.com/">Website</a> · <a href="docs/usage.md">Hướng dẫn</a> · <a href="docs/ai.md">AI &amp; MCP</a></p>

Kapybara Git là ứng dụng terminal (TUI) để quản lý nhiều Git repo cùng lúc. Nó đồng bộ mọi remote, xem trước rồi merge các nhánh vào `dev` (hoặc nhánh đích riêng của từng repo, hay nhánh bạn chọn ngay lúc merge), và cho xem branch, lịch sử, diff mà không rời terminal. Bản 2.x viết bằng Rust: một file chạy duy nhất, không cần cài runtime.

![Workspace của Kapybara Git](docs/screenshots/dashboard.png)

> **Phiên bản 2.5.1.** Có file chạy cho Linux (x86_64, ARM64) và Windows x86_64 trên [GitHub Releases](https://github.com/cmm-cmm/KapybaraGit/releases) và npm. Kapybara Git hỗ trợ Linux và Windows. Bản TypeScript 1.x nằm ở [cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript) và do nhóm khác phụ trách.

## Tính năng

- **Workspace nhiều repo.** Thêm repo bằng đường dẫn hoặc `--scan <thư mục>`. Mỗi repo có tên hiển thị, ghi chú, nhóm và nhánh đích riêng. Có tìm kiếm trực tiếp, bộ lọc theo trạng thái hoặc nhóm, và phím nhảy tới repo cần chú ý.
- **Đồng bộ an toàn.** Fetch mọi remote với `--prune`, fast-forward các nhánh local trong một giao dịch `update-ref`. Không bao giờ reset, rebase hay push cưỡng bức.
- **Merge có xem trước.** Merge một repo, các repo đã tích, hoặc tất cả repo. Lần nào cũng có preview và xác nhận, và SHA được kiểm tra lại ngay trước khi ghi. Merge xong, mỗi repo quay về nhánh đang làm.
- **Branch và Git graph.** Branch local/remote, graph có lane màu, tag, chi tiết commit và diff theo file. Phần xem này chỉ đọc. Pull fast-forward chạy ngay; push từng nhánh, commit, stash và working tree đều qua preview.
- **Logs và worker.** Log JSONL xoay vòng có bộ lọc. Worker chạy song song, nhưng xếp hàng theo repo và theo thư mục Git chung của các worktree; trạng thái của chúng hiện trong Settings.
- **Giao diện có icon.** Tab, panel, trạng thái repo, nhánh, log và job đều có icon; chọn bộ `unicode`, `nerd` (Nerd Font), `ascii` hoặc `classic` trong Settings.
- **Song ngữ.** Có tiếng Việt và English, đổi ngay trong Settings. Chuột, command palette (`Ctrl+P` hoặc `.`) và phím tắt đổi được.
- **Mọi chức năng dùng được từ AI agent.** `kapygit ai <lệnh>` chạy không cần terminal và in JSON: workspace, sync, merge, branch, graph, commit, diff, tag, working tree, stash, rebase, bisect, worktree, pull/push từng nhánh, thiết lập… `kapygit mcp` cung cấp cùng các lệnh làm tool MCP cho Claude và các MCP client khác. Lệnh ghi vẫn cần preview và xác nhận. TUI đang mở hiện việc AI làm với icon `✦`. Cài cho Codex, opencode, Claude Code, Claude Desktop, Antigravity, Cursor, VS Code, Gemini CLI hoặc Windsurf bằng `kapygit mcp install <client>`; agent chỉ dùng shell thì cài skill bằng `kapygit ai skill install`. Xem [docs/ai.md](docs/ai.md).

Hướng dẫn đầy đủ từng màn hình, phím và luồng xử lý nằm ở [docs/usage.md](docs/usage.md). Bảng phím tắt nằm ở [docs/keybindings.md](docs/keybindings.md).

## So với lazygit

[lazygit](https://github.com/jesseduffield/lazygit) là Git TUI rất phổ biến, mạnh khi làm sâu trong một repo. Kapybara Git là lựa chọn thay thế khi bạn làm với nhiều repo: nó giữ cả danh sách repo, chạy Sync, Pull all và Merge all cho nhiều repo trong một lượt (có xem trước và dự báo xung đột), không bao giờ merge vào hay từ `main`/`master`, và có `kapygit ai`/`kapygit mcp` cho AI agent. Trong một repo, Kapybara Git có checkout, reword, drop, đổi chỗ commit, reset soft/mixed, bỏ thay đổi (cất vào stash), ignore và giải xung đột ours/theirs; lazygit vẫn có interactive rebase đầy đủ hơn (các thao tác sửa lịch sử của Kapybara Git chỉ nhận lịch sử tuyến tính), custom patch và undo. Bảng so sánh từng chức năng ở [docs/lazygit.md](docs/lazygit.md). Hai công cụ đều chỉ gọi Git, nên dùng chung được trên cùng repo. Bảng so sánh chi tiết ở [website](https://kapybara.konexforge.com/#so-sanh).

## Màn hình

| Phím | Màn hình | Nội dung |
| --- | --- | --- |
| `1` | Workspace | Danh sách repo, trạng thái, tích repo để merge hàng loạt (`Space`, `b`, `B`) |
| `2` | Branch | Branch, Git graph, commit/diff, pull/push từng nhánh |
| `3` | Stash | Stash của repo đang chọn: file, nhánh lúc lưu, lưu có tùy chọn, apply/pop có kiểm tra xung đột, tạo branch |
| `4` | Tag | Tag theo phiên bản, tag gần HEAD, tình trạng trên remote, thay đổi giữa hai tag, push/xóa |
| `5` | Logs | Lịch sử tác vụ, lọc theo repo/mức/phiên, tìm kiếm |
| `6` | Settings | Cấu hình ứng dụng, ngôn ngữ, phím, danh tính Git, worker và hàng đợi tác vụ |

Nếu mở `kapygit` trong một thư mục Git (kể cả thư mục con), ứng dụng vào thẳng **2 Branch** của repo đó. Repo chưa có trong Workspace sẽ được thêm vào ở trạng thái **không tích**, tức là nằm ngoài `b`/`B` cho tới khi bạn tích nó.

## Cài đặt và chạy

Cần có:

- **Git ≥ 2.38.2**;
- terminal ANSI/UTF-8 rộng tối thiểu 74 × 24 ký tự, chạy được ở cỡ mặc định 80 × 24 (nên từ 110 × 36);
- để build từ mã nguồn: **Rust ≥ 1.89** (edition 2024).

```bash
git clone https://github.com/cmm-cmm/KapybaraGit
cd KapybaraGit
cargo build --release
./target/release/kapygit --version
```

Tham số dòng lệnh:

```bash
kapygit                                  # mở Workspace, hoặc Branch nếu đang ở trong repo Git
kapygit ~/projects/api ~/projects/web    # thêm repo khi khởi động
kapygit --scan ~/projects                # tìm repo trong thư mục
kapygit --logs | --settings | --workspace
kapygit --config ./my-workspace.json --lang en --color
kapygit --help
```

Mỗi bản phát hành có file chạy cho Linux (x86_64, ARM64) và Windows x86_64 trên [GitHub Releases](https://github.com/cmm-cmm/KapybaraGit/releases), kèm `kapygit.rb` (Homebrew trên Linux) và `kapygit.json` (Scoop). Tải gói cho máy bạn, giải nén rồi đặt `kapygit` vào một thư mục trong `PATH`. Đối chiếu file với `SHA256SUMS.txt` trước khi chạy.

Hoặc build và cài thẳng bằng Cargo:

```bash
cargo install --locked --git https://github.com/cmm-cmm/KapybaraGit kapygit
```

**npm.** Cài file chạy qua npm, không cần Rust (vẫn cần Git):

```bash
npx kapygit                   # chạy thử một lần
npm install --global kapygit  # cài lệnh kapygit
npx -y kapygit mcp            # MCP server cho AI agent
```

Có gói cho Linux x64/ARM64 (glibc) và Windows x64. Quy trình phát hành ở [docs/release.md](docs/release.md).

**Cập nhật.** Khi có bản mới, header hiện `↑ <phiên bản>`. Nhấn `U` trong Settings (`6`) để cập nhật, hoặc chạy:

```bash
kapygit update          # kiểm tra, hỏi rồi cập nhật
kapygit update --check  # chỉ kiểm tra
```

Bản cài bằng npm (toàn máy) và file tải từ GitHub Releases tự cập nhật được; các cách cài khác hiện đúng lệnh cần chạy. Chi tiết và cách tắt tự kiểm tra: [docs/usage.md](docs/usage.md#kiểm-tra-phiên-bản-và-cập-nhật).

**Cấu hình:**

- File mặc định là `$XDG_CONFIG_HOME/kapybara-git/config.json` hoặc `~/.config/kapybara-git/config.json`. Ghi đè bằng `--config` hoặc `KAPYBARA_GIT_CONFIG`.
- Định dạng file giống bản TypeScript, nên hai bản dùng chung được một cấu hình. Schema: [schema/config.schema.json](schema/config.schema.json).
- Log nằm cạnh cấu hình.

## Mô hình an toàn

- Mọi thao tác ghi đều có preview và xác nhận, và nút chính nói rõ việc sẽ làm (`y · Merge`, `y · Push`).
- Merge hàng loạt làm theo thứ tự:
  1. kiểm tra mọi repo đều sạch;
  2. sync và lập kế hoạch;
  3. trước khi ghi, kiểm tra lại rằng nhánh nguồn/đích vẫn đúng commit đã xem trước.
- Gặp xung đột thì dừng ở nhánh đích, để bạn xử lý hoặc abort (`A`).
- `main`/`master` và các nhánh bảo vệ khai báo trong Settings chỉ được xem và pull fast-forward. Không bao giờ dùng làm nguồn/đích merge hay push hàng loạt.
- Không có bản mới nào được cài khi bạn chưa đồng ý. Việc tự kiểm tra (mỗi ngày một lần, tắt được) chỉ đọc danh sách tag công khai trên GitHub.
- Git chạy không qua shell và tắt prompt terminal. Credential trong URL và token bị che khỏi log.

## Cấu trúc dự án

```
crates/
  kapygit-core/   nghiệp vụ: Git, cấu hình, log, worker, i18n, bảng action. Không vẽ, không đọc phím
  kapygit-tui/    terminal: phím/chuột, bộ vẽ, các màn hình và dialog. Không chạy tiến trình
  kapygit/        file chạy: tham số, vòng lặp sự kiện, chế độ test driver
i18n/en.json      bản dịch tiếng Anh (khóa là câu tiếng Việt)
schema/           JSON Schema của cấu hình
docs/             hướng dẫn, kiến trúc, kế hoạch chuyển đổi, ảnh chụp màn hình
icon/             bộ nhận diện: logo, biểu tượng, mascot, wordmark, .ico
site/             website giới thiệu tĩnh (HTML/CSS), xem site/README.md
npm/kapygit/      gói npm: launcher chọn binary đúng nền tảng
scripts/release/  tạo manifest Homebrew/Scoop và các gói npm khi phát hành
```

Mỗi lớp chỉ phụ thuộc lớp bên dưới. Chi tiết module và quy tắc bảo trì ở [docs/architecture.md](docs/architecture.md).

## Logo và nhận diện

<img alt="" src="icon/kapybara-git-brand-kit/kapybara-git-icon-128.png" width="64" align="right">

Logo là đầu con capybara cạnh một ô terminal `>_` và đường commit màu vàng. Bộ nhận diện đầy đủ nằm ở [`icon/kapybara-git-brand-kit`](icon/kapybara-git-brand-kit): logo cho nền sáng và nền tối, biểu tượng từ 16 đến 1024 px, `kapybara-git.ico` cho Windows, mascot, wordmark và banner cho terminal. Cách chọn file cho từng chỗ dùng ghi ở [README của bộ nhận diện](icon/kapybara-git-brand-kit/README.md).

## Phát triển

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Workflow **Check** chạy các lệnh trên trên Linux và Windows, cộng một job chạy test tích hợp với Git 2.38.2. Nó chạy khi mở pull request vào `main` và khi bấm chạy tay (Actions > Check > Run workflow), không chạy mỗi lần push lên `dev`. Launcher npm có test riêng: `node --test npm/kapygit/test/launcher.test.js`. Test tích hợp tạo repo tạm và bare remote, không cần mạng hay tài khoản.

**Golden test.** `crates/kapygit-tui/tests/golden/*.json` là kết quả mẫu của bố cục 1.x, ghi từ bản TypeScript khi chuyển sang Rust; `cargo test` so từng ký tự. Không sửa tay. Thay đổi bố cục có chủ đích ghi ở [docs/differences.md](docs/differences.md) rồi ghi lại golden (xem [CONTRIBUTING.md](CONTRIBUTING.md)).

**Chuỗi hiển thị.** Viết câu tiếng Việt trong `t!("…")`, kèm `{0}`, `{1}` cho giá trị, rồi thêm bản dịch vào `i18n/en.json`. `cargo test` báo nếu thiếu bản dịch hoặc placeholder lệch.

## Tài liệu

- [Hướng dẫn sử dụng](docs/usage.md)
- [Phím tắt](docs/keybindings.md)
- [Dùng từ AI agent và script (`kapygit ai`, MCP)](docs/ai.md)
- [Kiến trúc](docs/architecture.md)
- [Hiệu năng: phản hồi phím dưới 150 ms](docs/performance.md)
- [Đánh giá xử lý và hiệu suất 04/12/2026](docs/audit-2026-12-04.md)
- [Khác biệt có chủ đích so với bản 1.x](docs/differences.md)
- [So sánh chức năng với lazygit](docs/lazygit.md)
- Lưu trữ: [quá trình chuyển sang Rust](docs/history/rust-migration.md), [đánh giá và đề xuất 11/2026](docs/history/improvements.md)
- [Phát hành: GitHub Releases, npm, website](docs/release.md)
- [Website](https://kapybara.konexforge.com/) (mã nguồn ở [site/](site/README.md))
- [Changelog](CHANGELOG.md)

## Đóng góp

Issue và pull request bằng tiếng Việt hay tiếng Anh đều được. Đọc [CONTRIBUTING.md](CONTRIBUTING.md) trước khi gửi thay đổi, và [Quy tắc ứng xử](CODE_OF_CONDUCT.md). Lỗi bảo mật xin báo riêng theo [SECURITY.md](SECURITY.md).

## Giấy phép

[MIT](LICENSE) © 2026 cmm-cmm.
