# Dùng Kapybara Git từ AI agent và script

Mọi chức năng của TUI đều có lệnh tương ứng không cần terminal:

- `kapygit ai <lệnh>`: chạy một lệnh và in đúng một object JSON. Hợp với AI agent chạy lệnh shell (Claude Code, Codex, Cursor…) và với script, CI.
- `kapygit mcp`: máy chủ [Model Context Protocol](https://modelcontextprotocol.io) qua stdio, cung cấp cùng các lệnh đó dưới dạng tool cho Claude Desktop, Claude Code và các MCP client khác.

**Không có HTTP API, theo quyết định ngày 09/11/2026.**

- Kapybara Git chỉ chạy trên máy của người dùng, cho người dùng và AI agent ở cùng máy. `kapygit ai` chính là API dạng dòng lệnh (JSON), còn `kapygit mcp` là cùng các lệnh đó qua MCP.
- Cả hai được sinh từ một bảng lệnh duy nhất (`crates/kapygit/src/agent/catalog.rs`), nên lệnh mới chỉ khai báo một lần.
- Một máy chủ HTTP sẽ phải có xác thực cho các lệnh push và xóa trên remote, có vòng đời tiến trình nền và một bề mặt nữa phải bảo trì, trong khi chưa có ai cần dùng nó.

Cả hai dùng chung cấu hình, workspace và log với TUI. Việc AI làm hiện ngay trong Activity và trang Logs của TUI đang mở, có icon riêng để phân biệt (`✦` trong bộ `unicode`). Workspace cũng tự cập nhật vì ứng dụng theo dõi thư mục `.git`.

`kapygit ai help` liệt kê mọi lệnh kèm tham số (JSON schema). `kapygit ai help <lệnh>` mô tả một lệnh. `kapygit ai guide` in hướng dẫn cho agent dạng Markdown, gồm quy tắc, quy trình mẫu và mọi lệnh; nội dung này sinh từ cùng bảng lệnh.

Cách nhanh nhất để bắt đầu:

```sh
kapygit mcp install codex        # hoặc opencode, claude-code, cursor, vscode, gemini, windsurf, antigravity, claude-desktop
kapygit mcp status               # client nào đã có kapybara-git
kapygit ai skill install claude-code   # agent chỉ dùng shell: cài hướng dẫn làm skill
```

## An toàn

Các quy tắc của TUI vẫn giữ nguyên:

- Mỗi lệnh có một mức tác động (`effect` trong `help`):

  | effect | Nghĩa | Cần xác nhận |
  | --- | --- | --- |
  | `read` | Chỉ đọc, không thay đổi gì | không |
  | `network-read` | Liên lạc remote (`ls-remote`, fetch vào remote-tracking ref); nhánh local giữ nguyên | không |
  | `workspace-config` | Chỉ đổi cấu hình Kapybara Git (danh sách repo, tên, thiết lập) | không |
  | `workspace-replace` | Thay cả workspace bằng một bundle hoặc preset | có |
  | `repository-write` | Đổi repo: nhánh, HEAD, working tree, index, cấu hình Git | có |
  | `remote-write` | Push lên remote | có |
  | `program-update` | Thay chính chương trình Kapybara Git bằng bản mới | có |

- Lệnh cần xác nhận từ chối chạy nếu thiếu `--yes` (CLI) hoặc `"confirm": true` (MCP). Agent chỉ nên xác nhận sau khi người dùng đã xem và đồng ý.
- Mọi thao tác mà TUI có preview thì ở đây đi qua hai bước: lệnh `*-plan` trả về `plan` và `preview`, còn lệnh `*-apply` nhận lại đúng plan đó và từ chối nếu có gì đã đổi kể từ lúc preview. Có ba cặp như vậy:
  - merge: `merge-plan` → `merge-apply`, so SHA nhánh nguồn và đích;
  - pull/push một nhánh: `transfer-plan` → `transfer-apply`, so nhánh, upstream, URL và SHA trên remote;
  - thao tác working tree và lịch sử: `operation-plan` → `operation-apply`, so HEAD, nhánh, index, working tree và stash.
- Xóa hoặc đổi tên branch/tag cũng so SHA: chỉ thực hiện khi ref vẫn đúng SHA đã đọc. Xóa branch luôn dùng `git branch --delete` (từ chối nếu chưa merge), không bao giờ ép buộc.
- Nhánh được bảo vệ (`main`, `master` và các nhánh khai báo trong Settings) chỉ được đọc và pull fast-forward. Không lệnh nào ghi lên chúng.
- Không lệnh nào force, reset hay rebase ngầm. Chỉ các lệnh sau gửi thay đổi lên remote: `tag-push`, `tag-delete-remote`, `commit-push-apply` và `transfer-apply` với một plan push.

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
| `pull` | Pull fast-forward một nhánh (mặc định nhánh đang checkout) như `p` ở Workspace; đã mới nhất thì báo `upToDate`; phân kỳ thì không đụng gì và trả `ahead`/`behind`/`remoteSha` để dùng `operation_plan` rebase hoặc merge | repository-write |
| `pull_all` | Pull mọi remote về local: fast-forward mọi nhánh đang chậm hơn upstream, tạo nhánh local cho nhánh chỉ có trên remote; nhánh không di chuyển được thì bỏ qua kèm lý do | repository-write |
| `merge-plan` / `merge-apply` | Preview rồi merge các nhánh có commit mới vào nhánh đích. Mỗi nhánh nguồn trong plan có `conflicts`: các file `git merge-tree` dự báo sẽ xung đột (rỗng thì bỏ qua); plan đã dự báo có `predicted: true`. Khi mọi plan đã dự báo không xung đột, hoặc `on_conflict` là `skip_repo`, các repo không chung kho Git được merge song song (tối đa 4); log merge có thể xen kẽ giữa các repo. `merge-apply` nhận `on_conflict`: `stop` (mặc định, dừng ở xung đột đầu tiên) hoặc `skip_repo` (abort merge đó, giữ merge trước của repo, bỏ qua phần còn lại của repo, chạy tiếp repo sau); kết quả có `skipped` | read / repository-write |
| `merge-abort` | `git merge --abort` sau khi có xung đột | repository-write |
| `logs` | Log hoạt động (giống trang Logs) | read |
| `repo-add` | Thêm repo theo đường dẫn (`--paths`) hoặc quét thư mục (`--scan`) | workspace-config |
| `repo-remove` | Gỡ repo khỏi workspace; file vẫn giữ nguyên | workspace-config |
| `repo-edit` | Đổi tên hiển thị, ghi chú, nhóm, nhánh đích riêng | workspace-config |
| `settings` / `settings-set` | Đọc và đổi thiết lập của trang Settings: nhánh đích, nhánh bảo vệ, worker, các công tắc, ngôn ngữ, icon, theme, chu kỳ làm mới/fetch, tự kiểm tra bản mới | read / workspace-config |
| `update-plan` | Có bản Kapybara Git mới không, bản này cài bằng cách nào, lệnh cập nhật, và `automatic`: `update-apply` có tự làm được không | network-read |
| `update-apply` | Cập nhật lên đúng `--version` mà `update-plan` trả về và người dùng đã đồng ý. Từ chối khi `automatic` là `false` hoặc đã có bản khác. Máy chủ MCP và TUI đang mở vẫn là bản cũ tới khi khởi động lại | program-update |
| `selection` | Repo được tích và nhánh được chọn trong Workspace của TUI. `merge-plan --selection` merge đúng các lựa chọn đó | read |
| `workspace-export` / `workspace-import` | Xuất workspace ra bundle JSON (Settings → `x`) / thay workspace bằng một bundle (Settings → `I`) | workspace-config / workspace-replace |
| `presets` / `preset-save` / `preset-load` | Liệt kê, lưu và mở preset (Settings → `s`, `l`) | read / workspace-config / workspace-replace |
| `keybindings` / `keybindings-set` | Mọi action của TUI với phím mặc định và phím đang dùng; đổi phím, chuỗi rỗng để trả về mặc định (Settings → `K`) | read / workspace-config |

### Lịch sử và trạng thái (trang Branch, chỉ đọc)

| Lệnh | Việc làm |
| --- | --- |
| `branches` | Branch local và remote: upstream, ahead/behind, worktree đang checkout |
| `graph` | Lịch sử commit (mọi nhánh, một ref hoặc một file). `--lanes` thêm các đường graph như trang Branch vẽ |
| `commit` | Một commit: tác giả, ngày, parent, message đầy đủ, file thay đổi |
| `diff` | Diff của một file trong commit (theo số thứ tự hoặc đường dẫn); `--word` để diff theo từ |
| `compare` / `compare-diff` | So sánh hai ref: danh sách file, rồi diff từng file |
| `inspect` | `--kind` là `tags`, `working`, `stash`, `reflog`, `worktrees`, `submodules` hoặc `conflicts`. Với `stash`: `working` là các file đang thay đổi, mỗi stash có `overlap` (file của stash mà working tree đang sửa: apply có thể xung đột) |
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
| `commit-suggest` | Gợi ý cho message commit, giống bảng SẼ COMMIT của TUI: `suggestion` (cả tiêu đề), tiền tố từ tên nhánh, các subject gần đây, giới hạn 72 ký tự, có nội dung staged hay không, `files` sẽ commit kèm số dòng, `added`/`removed`, `leftOut`, `conflicts` (effect `read`) |
| `commit-push-plan` | Preview Commit & Push (commit phần staged, hoặc tất cả với `--all`, rồi push nhánh đang checkout); một lần duyệt cho cả hai (effect `read`) |
| `commit-push-apply` | Chạy plan của `commit-push-plan`: commit rồi push đúng remote/nhánh/URL đã duyệt; push lỗi thì giữ commit và báo lại (effect `remote-write`) |
| `tag-changes` | Commit của một tag kể từ tag trước (`--previous`), như `c` ở thẻ Tag (effect `read`) |
| `tag-remote-status` | Tag trên từng remote (`git ls-remote --tags`): tên → đối tượng, hoặc lỗi của remote đó (effect `network`) |
| `tag-delete-remote` | Xóa một tag trên một remote khi nó vẫn đúng đối tượng của tag local (`--force-with-lease`); giữ tag local (effect `remote-write`) |
| `transfer-plan` / `transfer-apply` | Pull (chỉ fast-forward) hoặc push một nhánh, như phím `p`/`P` ở Workspace và Branch |
| `operation-plan` / `operation-apply` | Thao tác trên nhánh đang checkout. Xem danh sách ngay dưới bảng |
| `identity-set` | Đặt `user.name` / `user.email` (global hoặc local) |
| `identity-inherit` | Xóa `user.name` / `user.email` local để repo dùng danh tính global |

`--operation` nhận một object JSON có trường `kind`, kèm các trường riêng của từng loại:

| `kind` | Trường đi kèm |
| --- | --- |
| `stage`, `unstage` | `paths` |
| `commit` | `message` |
| `stash_save` | `message` |
| `stash_apply`, `stash_pop`, `stash_drop` | `id`, `sha` (lấy từ `inspect --kind stash`) |
| `cherry_pick`, `revert`, `rebase`, `squash`, `fixup` | `sha` |
| `merge` | `sha`, `from`: tên nhánh local hoặc nhánh remote đã fetch (ví dụ `origin/dev`) đang trỏ đúng vào `sha`. Nhánh protected (`main`, `master`, nhánh bảo vệ thêm, kể cả bản remote như `origin/main`) bị từ chối |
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
| `git_unavailable` | Git không dùng được. `data.git.problem` là `missing` (chưa cài), `notOnPath` (đã cài nhưng thiếu PATH), `outdated` (cũ hơn 2.38.2) hoặc `broken` (lỗi/treo). `data.git.steps` là các lệnh cài/cập nhật cho máy này, `data.git.found` là phiên bản đang có | 1 |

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
- **Prompts** (`prompts/list`, `prompts/get`) là các quy trình mẫu để client hiện thành lệnh nhanh:
  - `workspace_report`: báo cáo trạng thái mọi repo;
  - `merge_new_branches` (tùy chọn `target`, `repos`): merge các nhánh có commit mới, có preview;
  - `merge_my_selection`: merge đúng những gì đã chọn trong TUI;
  - `commit_changes` (`repo`, tùy chọn `message`): stage rồi commit, có preview từng bước;
  - `review_branch` (`repo`, `branch`, tùy chọn `target`): review một nhánh, chỉ đọc;
  - `sync_workspace`: đưa mọi repo lên mới nhất, chỉ fast-forward.
- **Resources** (`resources/list`, `resources/read`):
  - `kapygit://guide`: hướng dẫn;
  - `kapygit://workspace`: danh sách repo;
  - `kapygit://status`: trạng thái mọi repo;
  - `kapygit://selection`: lựa chọn trong TUI;
  - `kapygit://logs`: 50 log mới nhất.

### Cài vào MCP client

`kapygit mcp install <client>` tự ghi mục `kapybara-git` vào tệp cấu hình của client. Lệnh giữ nguyên mọi mục khác, chỉ thay mục `kapybara-git`, và lưu bản cũ thành `<tệp>.bak`. Chạy lại nhiều lần không thay đổi gì thêm. `kapygit mcp config <client>` chỉ in mục đó ra để bạn tự thêm.

| Client | `install` (người dùng) | `install --project` (thư mục hiện tại) |
| --- | --- | --- |
| `codex` | `$CODEX_HOME/config.toml`, mặc định `~/.codex/config.toml` | `.codex/config.toml` (Codex chỉ đọc tệp này trong project đã tin cậy) |
| `opencode` | `$XDG_CONFIG_HOME/opencode/opencode.json`, mặc định `~/.config/opencode/opencode.json` | `opencode.json` |
| `claude-code` | — (in lệnh `claude mcp add --scope user …` để chạy) | `.mcp.json` |
| `claude-desktop` | `claude_desktop_config.json` trong thư mục của ứng dụng | — |
| `cursor` | `~/.cursor/mcp.json` | `.cursor/mcp.json` |
| `vscode` (GitHub Copilot) | `mcp.json` trong thư mục profile người dùng của VS Code (`~/.config/Code/User`, `~/Library/Application Support/Code/User`, `%APPDATA%\Code\User`); mục dùng khóa `servers` và `"type": "stdio"` | `.vscode/mcp.json` |
| `gemini` (Gemini CLI) | `~/.gemini/settings.json`, với `timeout` 600000 ms cho lệnh chạy lâu | `.gemini/settings.json` |
| `windsurf` | `~/.codeium/windsurf/mcp_config.json` | — |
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

## Skill cho agent chỉ dùng shell

Agent không dùng MCP vẫn gọi được `kapygit ai`. `kapygit ai skill install <client>` cài hướng dẫn (`kapygit ai guide`) dưới dạng skill `SKILL.md`, để agent tự biết dùng lệnh nào và lúc nào:

| Client | Người dùng | `--project` |
| --- | --- | --- |
| `claude-code` | `~/.claude/skills/kapybara-git/SKILL.md` | `.claude/skills/kapybara-git/SKILL.md` |
| `codex` | `~/.agents/skills/kapybara-git/SKILL.md` | `.agents/skills/kapybara-git/SKILL.md` |

Codex đọc skill người dùng ở `~/.agents/skills`, không đọc `$CODEX_HOME/skills` (theo [tài liệu Codex](https://developers.openai.com/codex/skills)). Nếu đã cài bằng bản cũ hơn, xóa thư mục `~/.codex/skills/kapybara-git` rồi cài lại.

Một số tùy chọn khác:

- `kapygit ai skill show <client>` in nội dung skill.
- `--dry-run` cho biết tệp sẽ thành thế nào mà không ghi gì.
- Cài lại chỉ ghi đè khi nội dung khác đi, và giữ bản cũ thành `SKILL.md.bak`.

Với agent khác, có thể thêm hướng dẫn vào tệp chỉ dẫn của project, ví dụ `kapygit ai guide >> AGENTS.md`.

## Trong TUI

- Log do AI ghi hiện trong Activity và trang Logs sau khoảng 1 giây, có icon `✦` trước tên repo.
- Header hiện `✦ AI · … phút trước` khi agent vừa làm việc trong 10 phút gần nhất.
- Ở trang Logs, phím `s` lần lượt lọc: tất cả phiên → phiên hiện tại → chỉ các phiên AI (khi đã có).
- Thiết lập, repo, preset hay workspace mà agent lưu vào tệp cấu hình có hiệu lực trong TUI đang chạy sau khoảng 1 giây, không cần mở lại:
  - repo được thêm hiện trong danh sách và được đọc ngay; repo bị gỡ rời khỏi danh sách;
  - số worker, bộ icon, theme, ngôn ngữ, chuột và trang Settings áp dụng ngay.
- Nhánh đang chọn của một repo đã mở trong TUI vẫn theo lựa chọn trong TUI: TUI ghi lại lựa chọn của mình ở lần lưu kế tiếp.
- Nếu tệp cấu hình bị sửa sai cú pháp, TUI giữ cấu hình đang dùng và ghi một dòng lỗi vào log.
