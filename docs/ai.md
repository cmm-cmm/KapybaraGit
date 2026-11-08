# Dùng Kapybara Git từ AI agent và script

Mọi chức năng của TUI đều có lệnh tương ứng không cần terminal:

- `kapygit ai <lệnh>`: chạy một lệnh và in đúng một object JSON. Hợp với AI agent chạy lệnh shell (Claude Code, Codex, Cursor…) và với script, CI.
- `kapygit mcp`: máy chủ [Model Context Protocol](https://modelcontextprotocol.io) qua stdio, cung cấp cùng các lệnh đó dưới dạng tool cho Claude Desktop, Claude Code và các MCP client khác.

Cả hai dùng chung cấu hình, workspace và log với TUI. Việc AI làm hiện ngay trong Activity và trang Logs của TUI đang mở, có icon riêng để phân biệt (`✦` trong bộ `unicode`). Workspace cũng tự cập nhật vì ứng dụng theo dõi thư mục `.git`.

`kapygit ai help` liệt kê mọi lệnh kèm tham số (JSON schema). `kapygit ai help <lệnh>` mô tả một lệnh.

## An toàn

Các quy tắc của TUI vẫn giữ nguyên:

- Mỗi lệnh có một mức tác động (`effect` trong `help`):

  | effect | Nghĩa | Cần xác nhận |
  | --- | --- | --- |
  | `read` | Chỉ đọc, không thay đổi gì | không |
  | `network-read` | Liên lạc remote (`ls-remote`, fetch vào remote-tracking ref); nhánh local giữ nguyên | không |
  | `workspace-config` | Chỉ đổi cấu hình Kapybara Git (danh sách repo, tên, thiết lập) | không |
  | `repository-write` | Đổi repo: nhánh, HEAD, working tree, index, cấu hình Git | có |
  | `remote-write` | Push lên remote | có |

- Lệnh cần xác nhận từ chối chạy nếu thiếu `--yes` (CLI) hoặc `"confirm": true` (MCP). Agent chỉ nên xác nhận sau khi người dùng đã xem và đồng ý.
- Mọi thao tác mà TUI có preview thì ở đây đi qua hai bước: lệnh `*-plan` trả về `plan` và `preview`, còn lệnh `*-apply` nhận lại đúng plan đó và từ chối nếu có gì đã đổi kể từ lúc preview. Có ba cặp như vậy:
  - merge: `merge-plan` → `merge-apply`, so SHA nhánh nguồn và đích;
  - pull/push một nhánh: `transfer-plan` → `transfer-apply`, so nhánh, upstream, URL và SHA trên remote;
  - thao tác working tree và lịch sử: `operation-plan` → `operation-apply`, so HEAD, nhánh, index, working tree và stash.
- Xóa hoặc đổi tên branch/tag cũng so SHA: chỉ thực hiện khi ref vẫn đúng SHA đã đọc. Xóa branch luôn dùng `git branch --delete` (từ chối nếu chưa merge), không bao giờ ép buộc.
- Nhánh được bảo vệ (`main`, `master` và các nhánh khai báo trong Settings) chỉ được đọc và pull fast-forward. Không lệnh nào ghi lên chúng.
- Không lệnh nào force, reset hay rebase ngầm. Chỉ hai lệnh gửi thay đổi lên remote: `tag-push` và `transfer-apply` với một plan push.

## Danh sách lệnh

Tên lệnh CLI dùng gạch ngang (`merge-plan`), tên tool MCP dùng gạch dưới (`merge_plan`).

### Workspace

| Lệnh | Việc làm | Effect |
| --- | --- | --- |
| `repos` | Danh sách repo: nhánh đích, nhóm, ghi chú, lần sync, merge và kiểm tra kết nối gần nhất | read |
| `status` | Nhánh đang checkout, thay đổi chưa commit, thao tác dở, remote. Với mỗi nhánh local: upstream, ahead/behind, đích đã chứa nó chưa, có được bảo vệ không | read |
| `check` | Kiểm tra remote có trả lời không | network-read |
| `fetch` | `git fetch --all --prune` | network-read |
| `sync` | Fetch rồi fast-forward nhánh local | repository-write |
| `merge-plan` / `merge-apply` | Preview rồi merge các nhánh có commit mới vào nhánh đích | read / repository-write |
| `merge-abort` | `git merge --abort` sau khi có xung đột | repository-write |
| `logs` | Log hoạt động (giống trang Logs) | read |
| `repo-add` | Thêm repo theo đường dẫn (`--paths`) hoặc quét thư mục (`--scan`) | workspace-config |
| `repo-remove` | Gỡ repo khỏi workspace; file vẫn giữ nguyên | workspace-config |
| `repo-edit` | Đổi tên hiển thị, ghi chú, nhóm, nhánh đích riêng | workspace-config |
| `settings` / `settings-set` | Đọc và đổi thiết lập của trang Settings: nhánh đích, nhánh bảo vệ, worker, các công tắc, ngôn ngữ, icon, theme, chu kỳ làm mới/fetch | read / workspace-config |

### Lịch sử và trạng thái (trang Branch, chỉ đọc)

| Lệnh | Việc làm |
| --- | --- |
| `branches` | Branch local và remote: upstream, ahead/behind, worktree đang checkout |
| `graph` | Lịch sử commit (mọi nhánh, một ref hoặc một file). `--lanes` thêm các đường graph như trang Branch vẽ |
| `commit` | Một commit: tác giả, ngày, parent, message đầy đủ, file thay đổi |
| `diff` | Diff của một file trong commit (theo số thứ tự hoặc đường dẫn); `--word` để diff theo từ |
| `compare` / `compare-diff` | So sánh hai ref: danh sách file, rồi diff từng file |
| `inspect` | `--kind` là `tags`, `working`, `stash`, `reflog`, `worktrees`, `submodules` hoặc `conflicts` |
| `inspect-diff` | Diff của một mục trong `inspect` |
| `hunks` | Các hunk chưa stage của một file, đánh số cho `stage_hunk` / `stage_lines` |
| `identity` | `user.name` / `user.email`: global, local, giá trị hiệu lực và nơi khai báo |
| `custom-commands` / `custom-run` | Các custom command chỉ đọc đã cấu hình, và chạy một lệnh |
| `pull-request-url` | Link mở pull request trên GitHub cho một nhánh (không tự mở trình duyệt) |

### Thay đổi một repo (cần `--yes`)

| Lệnh | Việc làm |
| --- | --- |
| `branch-create` | Tạo branch local từ một revision, không checkout |
| `branch-delete` | Xóa branch đã merge (`git branch --delete`) |
| `branch-rename` | Đổi tên branch |
| `tag-create` | Tạo tag: có `--message` là annotated, không có là lightweight. Không ký, không push |
| `tag-delete` | Xóa tag local |
| `tag-push` | Push một tag lên một remote (effect `remote-write`) |
| `transfer-plan` / `transfer-apply` | Pull (chỉ fast-forward) hoặc push một nhánh, như phím `p`/`P` ở Workspace và `f`/`I` ở Branch |
| `operation-plan` / `operation-apply` | Thao tác trên nhánh đang checkout. Xem danh sách ngay dưới bảng |
| `identity-set` | Đặt `user.name` / `user.email` (global hoặc local) |

`--operation` nhận một object JSON có trường `kind`, kèm các trường riêng của từng loại:

| `kind` | Trường đi kèm |
| --- | --- |
| `stage`, `unstage` | `paths` |
| `commit` | `message` |
| `stash_save` | `message` |
| `stash_apply`, `stash_pop`, `stash_drop` | `id`, `sha` (lấy từ `inspect --kind stash`) |
| `cherry_pick`, `revert`, `rebase`, `squash`, `fixup` | `sha` |
| `continue`, `abort`, `skip` | — (cho rebase, cherry-pick, revert hoặc merge đang dở) |
| `bisect_start` | `good`, `bad` |
| `bisect_good`, `bisect_bad`, `bisect_skip`, `bisect_reset` | — |
| `worktree_add` | `location`, `branch` |
| `worktree_remove` | `location` |
| `submodule_update` | `path` |
| `stage_hunk` | `path`, `hunk` (lấy từ `hunks`) |
| `stage_lines` | `path`, `hunk`, `first`, `last` (lấy từ `hunks`) |

## Tham số trên dòng lệnh

```
kapygit ai <lệnh> [--<tham-số> giá-trị]... [--repo R] [--yes] [--json '{…}']
                  [--config FILE] [--lang vi|en] [--compact]
```

- Tên tham số viết bằng gạch ngang: tham số `new_name` thành `--new-name x`.
- Tham số kiểu danh sách được lặp lại: `--repo a --repo b`. Chữ đứng sau tên lệnh được hiểu là repo: `kapygit ai status api web`.
- Công tắc viết là `--word`, `--no-word` hoặc `--word true|false`.
- Object và plan nhận JSON viết trực tiếp, đường dẫn tới file, hoặc `-` để đọc từ stdin. File có thể chứa nguyên kết quả của lệnh `*-plan`.
- `--json '{…}'` đặt nhiều tham số cùng lúc, đúng như khi gọi qua MCP.
- `--repo` nhận đường dẫn, tên hiển thị hoặc tên thư mục của repo trong workspace, hoặc đường dẫn bất kỳ của một work tree Git. Lệnh chỉ làm việc trên một repo mà không có `--repo` thì dùng work tree chứa thư mục hiện tại, hoặc repo duy nhất của workspace.

## Kết quả

Thành công:

```json
{"ok": true, "command": "status", "data": {"repos": [...]}}
```

Thất bại:

```json
{"ok": false, "command": "sync", "error": {"kind": "confirmation_required", "message": "..."}}
```

| `error.kind` | Nghĩa | Mã thoát |
| --- | --- | --- |
| `usage` | Lệnh, tham số hoặc repo không hợp lệ | 2 |
| `confirmation_required` | Lệnh cần xác nhận nhưng thiếu `--yes` | 2 |
| `refused` | Một quy tắc an toàn từ chối (tree có thay đổi, ref đã đổi, nhánh được bảo vệ…) | 1 |
| `git` | Lệnh Git lỗi; `message` là output của Git | 1 |
| `io` | Lỗi file hoặc tiến trình | 1 |
| `git_unavailable` | Chưa cài Git, hoặc Git cũ hơn 2.38.2 | 1 |

Thông báo dùng ngôn ngữ của ứng dụng (`--lang`, `KAPYGIT_LANG` hoặc Settings). Tên trường JSON luôn bằng tiếng Anh.

## Ví dụ

Merge các nhánh mới vào `dev` trong mọi repo:

```sh
kapygit ai status
kapygit ai sync --yes                            # tùy chọn: lấy trạng thái mới nhất từ remote
kapygit ai merge-plan > plan.json                # cho người dùng xem data.preview
kapygit ai merge-apply --plans plan.json --yes   # sau khi người dùng đồng ý
```

Stage rồi commit trong repo `api`:

```sh
kapygit ai inspect api --kind working
kapygit ai operation-plan api --operation '{"kind":"stage","paths":["src/app.rs"]}' > stage.json
kapygit ai operation-apply --plan stage.json --yes
kapygit ai operation-plan api --operation '{"kind":"commit","message":"Fix login"}' > commit.json
kapygit ai operation-apply --plan commit.json --yes
```

Push một nhánh:

```sh
kapygit ai transfer-plan api --direction push --branch feature/login > push.json
kapygit ai transfer-apply --plan push.json --yes
```

Nếu repo thay đổi giữa lúc preview và lúc chạy, lệnh `*-apply` báo `refused`; khi đó tạo plan mới. Gặp xung đột merge thì batch dừng, và repo ở lại nhánh đích với merge đang dở. Lúc đó sửa bằng Git, hoặc chạy `kapygit ai merge-abort <repo> --yes`. Các merge đã xong trước đó vẫn được giữ.

## MCP: `kapygit mcp`

`kapygit mcp [--config FILE] [--lang vi|en]` đọc JSON-RPC 2.0 từ stdin, mỗi dòng một message, và trả lời trên stdout. Máy chủ hỗ trợ `initialize`, `ping`, `tools/list` và `tools/call`, với các protocol `2025-06-18`, `2025-03-26` và `2024-11-05`.

- Mỗi tool có `inputSchema` và annotation: `readOnlyHint`, `destructiveHint` (các lệnh cần xác nhận) và `openWorldHint` (các lệnh dùng mạng). Nhờ đó client biết tool nào cần hỏi người dùng.
- Kết quả nằm ở `structuredContent`, kèm bản JSON dạng chữ trong `content`. Khi lỗi, `isError` là `true`.

### Cài vào MCP client

`kapygit mcp install <client>` tự ghi mục `kapybara-git` vào tệp cấu hình của client. Lệnh giữ nguyên mọi mục khác, chỉ thay mục `kapybara-git`, và lưu bản cũ thành `<tệp>.bak`. Chạy lại nhiều lần không thay đổi gì thêm. `kapygit mcp config <client>` chỉ in mục đó ra để bạn tự thêm.

| Client | `install` (người dùng) | `install --project` (thư mục hiện tại) |
| --- | --- | --- |
| `codex` | `$CODEX_HOME/config.toml`, mặc định `~/.codex/config.toml` | `.codex/config.toml` (Codex chỉ đọc tệp này trong project đã tin cậy) |
| `opencode` | `$XDG_CONFIG_HOME/opencode/opencode.json`, mặc định `~/.config/opencode/opencode.json` | `opencode.json` |
| `claude-code` | — (in lệnh `claude mcp add --scope user …` để chạy) | `.mcp.json` |
| `claude-desktop` | `claude_desktop_config.json` trong thư mục của ứng dụng | — |
| `antigravity` (hoặc `agy`) | `~/.gemini/config/mcp_config.json`. Bản Antigravity cũ đọc `~/.gemini/antigravity/mcp_config.json`; nếu chỉ có tệp cũ thì lệnh ghi vào đó | `.agents/mcp_config.json` |

```sh
kapygit mcp install codex
kapygit mcp install opencode
kapygit mcp install claude-code --project
kapygit mcp install antigravity
kapygit mcp install codex --dry-run       # chỉ xem tệp sẽ thành thế nào
```

Các tùy chọn:

- `--config FILE`: agent dùng một workspace riêng; đường dẫn này được thêm vào lệnh chạy máy chủ.
- `--command kapygit`: ghi tên lệnh thay vì đường dẫn tuyệt đối của file chạy. Mặc định dùng đường dẫn tuyệt đối, vì client mở từ giao diện đồ họa thường không có `PATH` của shell.
- `--dry-run`: in nội dung tệp sẽ ghi, không ghi gì.

Tệp không đọc được an toàn sẽ không bị sửa, và lệnh in mục cấu hình ra để bạn thêm tay. Đó là các trường hợp: JSON có chú thích, `opencode.jsonc`, hoặc JSON không hợp lệ. Sau khi cài, khởi động lại client.

Mục được ghi trông như sau.

Codex (`config.toml`). `tool_timeout_sec = 600` cho phép sync/fetch nhiều repo chạy lâu hơn mức mặc định 60 giây của Codex:

```toml
[mcp_servers.kapybara-git]
command = "/usr/local/bin/kapygit"
args = ["mcp"]
tool_timeout_sec = 600
```

Lệnh tương đương của Codex: `codex mcp add kapybara-git -- kapygit mcp`.

opencode (`opencode.json`):

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "kapybara-git": {"type": "local", "command": ["/usr/local/bin/kapygit", "mcp"], "enabled": true}
  }
}
```

Claude Code (`.mcp.json`), Claude Desktop (`claude_desktop_config.json`) và Antigravity (`mcp_config.json`):

```json
{
  "mcpServers": {
    "kapybara-git": {"command": "/usr/local/bin/kapygit", "args": ["mcp"]}
  }
}
```

Lệnh tương đương của Claude Code: `claude mcp add kapybara-git -- kapygit mcp`. Trong Antigravity, bạn có thể kiểm tra tệp đang dùng bằng menu "…" ở khung agent → Manage MCP Servers → View raw config, rồi bấm Refresh để nạp lại máy chủ.
