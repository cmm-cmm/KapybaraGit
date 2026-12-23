//! `kapygit --help` in both display languages, ported from `src/help-text.ts`. "Usage:" stays
//! identical so scripts can detect it; the lines about npm and Node name the Rust equivalents.

use kapygit_core::i18n::Language;

pub const USAGE: &str =
    "Usage: kapygit [repo-path ...] [--scan directory] [--config file] [--logs | --settings | --workspace] [--color | --no-color] [--lang vi|en]";

const EN: &str = r#"Kapybara Git · Git workspace manager

Usage: kapygit [repo-path ...] [--scan directory] [--config file] [--logs | --settings | --workspace] [--color | --no-color] [--lang vi|en]
From the source checkout: cargo run --release -- [options]

Git >=2.38.2 required. One executable, no runtime to install.

  Enter  Repository overview   o  Repo action menu / a  Add repo / s  Scan directory
  1–6    Workspace / Branch / Stash / Tag / Logs / Settings (workers in Settings)    Ctrl+P or .  Command menu
  /      Live repo search      n / N  Next / previous repo needing attention
  V      Filter repos: all / attention / changes / errors / each group
  m  Merge current repo         b  Merge checked repos / B  Merge all repos
  f  Fetch + sync / F Fetch all  c  Check Git connection / C  Check all
  p / P  Workspace pull (fast-forward at once) / push selected branch (preview)
  u      Pull all: every remote → local in checked repos (also in Branch); skips what cannot move
  i  Repo information           e  Edit name, notes, group / E  Rename (also in Branch)
  g  Branch                     w  Session workers and job queue
  C  Commit / Stage HEAD in either Branch pane
  O  Open repository folder
  l  Persistent logs            L  Current repo logs
  kapygit --logs                Open the TUI log browser directly
  kapygit --settings            Workers, merge targets, cache, language and Git identity
  kapygit update                Check for a new version and install it after a yes (--check, --yes)
  t  Target (dev)               A  Abort pending merge
  ?  Help                       q  Drain jobs, save logs, stop workers, quit

Mouse: left-click to select, right-click to go back, double-click selected rows to open, wheel to scroll.

Sync: fetch --all --prune, import remote branches, fast-forward local upstreams.
Merge requires preview + confirmation; never pushes or force-resets branches.
Branch: c creates a tag, d deletes a local tag, K pushes a selected tag after confirmation.
Branch: b creates a local branch, x safely deletes a local branch after confirmation.
Branch: C opens stage/commit for HEAD, p pulls the selected local branch, P selects a remote to push it.
Branch: m marks ref A and o compares it with the selection, B opens the pull request page.
main/master are protected: view/pull only, never merge sources or destinations.
Repository metadata and rotating JSONL logs survive application restarts.
Started inside a Git folder: opens that repo in Branch and adds it to the workspace (unchecked for
Merge checked); --workspace starts on Workspace instead.
Language: --lang vi|en or KAPYGIT_LANG for this run; Settings → n switches and saves it (default vi).
AI agents and scripts: kapygit ai <command> prints JSON (kapygit ai help lists the commands);
kapygit mcp serves them as MCP tools over stdio; kapygit mcp install <client> adds it to Codex,
opencode, Claude Code/Desktop, Antigravity, Cursor, VS Code, Gemini CLI or Windsurf; kapygit ai guide
and kapygit ai skill install explain the commands to an agent. Writes need --yes; see docs/ai.md."#;

const VI: &str = r#"Kapybara Git · Quản lý nhiều repository Git

Usage: kapygit [repo-path ...] [--scan directory] [--config file] [--logs | --settings | --workspace] [--color | --no-color] [--lang vi|en]
Từ mã nguồn: cargo run --release -- [tùy chọn]

Cần Git >=2.38.2. Một file chạy duy nhất, không cần cài runtime.

  Enter  Repo overview          o  Menu repo / a  Thêm repo / s  Quét thư mục
  1–6    Workspace / Branch / Stash / Tag / Logs / Settings (worker ở Settings)    Ctrl+P hoặc .  Tìm lệnh
  /      Tìm repo trực tiếp     n / N  Repo cần chú ý kế tiếp / trước đó
  V      Lọc repo: tất cả / cần chú ý / có thay đổi / lỗi / từng nhóm
  m  Merge repo hiện tại        b  Merge các repo đã tích / B  Merge tất cả
  f  Fetch + sync / F Fetch all  c  Kiểm tra kết nối / C  Kiểm tra tất cả
  p / P  Pull (fast-forward ngay) / push branch đang chọn ở Workspace (push cần preview)
  u      Pull all: mọi remote → local ở các repo đã chọn (cả ở Branch); bỏ qua nhánh không đi được
  i  Thông tin repo             e  Sửa tên, ghi chú, nhóm / E  Đổi tên (cả ở Branch)
  g  Branch                     w  Worker và hàng đợi trong phiên
  C  Commit / Stage HEAD ở cả hai cột Branch
  O  Mở thư mục repo
  l  Log đã lưu                 L  Log của repo hiện tại
  kapygit --logs                Mở thẳng màn hình log
  kapygit --settings            Worker, nhánh đích, cache, ngôn ngữ và danh tính Git
  kapygit update                Kiểm tra bản mới, hỏi rồi cập nhật (--check, --yes)
  t  Nhánh đích (dev)           A  Hủy merge đang chờ
  ?  Trợ giúp                   q  Chờ tác vụ, lưu log, dừng worker rồi thoát

Chuột: trái để chọn, phải để quay lại, nhấp đúp dòng đã chọn để mở, cuộn bằng bánh xe.

Sync: fetch --all --prune, tạo nhánh local từ remote, fast-forward upstream.
Merge luôn có preview + xác nhận; không bao giờ push hay reset cưỡng bức.
Branch: c tạo tag, d xóa tag local, K push tag đã chọn sau khi xác nhận.
Branch: b tạo branch local, x xóa an toàn branch local sau khi xác nhận.
Branch: C mở stage/commit cho HEAD, p pull branch local đang chọn, P chọn remote để push.
Branch: m đánh dấu ref A rồi o so sánh với dòng đang chọn, B mở trang tạo pull request.
main/master được bảo vệ: chỉ xem/pull, không làm nguồn hay đích merge.
Thông tin repo và log JSONL xoay vòng được giữ qua các lần chạy.
Mở trong thư mục Git: mở repo đó ở Branch và thêm vào workspace (không tích cho Merge các repo đã
tích); --workspace để vẫn mở Workspace.
Ngôn ngữ: --lang vi|en hoặc KAPYGIT_LANG cho lần chạy này; Settings → n đổi và lưu (mặc định vi).
AI agent và script: kapygit ai <lệnh> in JSON (kapygit ai help liệt kê các lệnh);
kapygit mcp phục vụ chúng dưới dạng tool MCP qua stdio; kapygit mcp install <client> thêm nó vào Codex,
opencode, Claude Code/Desktop, Antigravity, Cursor, VS Code, Gemini CLI hoặc Windsurf; kapygit ai guide
và kapygit ai skill install hướng dẫn agent dùng các lệnh. Lệnh ghi cần --yes; xem docs/ai.md."#;

pub fn help_text(language: Language) -> &'static str {
    match language {
        Language::En => EN,
        Language::Vi => VI,
    }
}
