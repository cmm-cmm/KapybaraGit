# Dùng Kapybara Git từ AI agent và script

Ngoài TUI, `kapygit` có hai cách dùng không cần terminal:

- `kapygit ai <lệnh>`: chạy một lệnh và in đúng một object JSON. Hợp với AI agent chạy lệnh shell (Claude Code, Codex, Cursor…) và với script, CI.
- `kapygit mcp`: chạy máy chủ [Model Context Protocol](https://modelcontextprotocol.io) qua stdio, cung cấp cùng các lệnh đó dưới dạng tool cho Claude Desktop, Claude Code và các MCP client khác.

Hai cách dùng chung cấu hình, workspace và log với TUI. Việc AI làm hiện trong trang Logs, và Workspace đang mở cập nhật ngay vì ứng dụng theo dõi thư mục `.git`.

## An toàn

Các quy tắc của TUI vẫn giữ nguyên:

- Lệnh đọc (`repos`, `status`, `logs`, `merge-plan`) không bao giờ thay đổi repo. `check` và `fetch` dùng mạng nhưng không đổi nhánh local, HEAD hay working tree.
- Lệnh ghi (`sync`, `merge-apply`, `merge-abort`) từ chối chạy nếu không có xác nhận rõ ràng: `--yes` ở CLI, `"confirm": true` ở MCP. Agent chỉ nên xác nhận sau khi người dùng đã xem và đồng ý.
- Merge luôn qua preview. `merge-plan` ghi lại đúng SHA của nhánh nguồn và nhánh đích. `merge-apply` chỉ nhận plan đó, và từ chối nếu có nhánh đã đổi, working tree không sạch, hoặc nhánh nằm trong danh sách bảo vệ (`main`, `master` và các nhánh khai báo trong Settings).
- Sync chỉ fast-forward, không reset, rebase hay force. Mọi repo được kiểm tra sạch trước khi repo đầu tiên thay đổi.
- Không lệnh nào push.

## CLI: `kapygit ai`

```
kapygit ai <lệnh> [--repo R]... [--target T] [--branch B]... [--plan FILE|-]
                  [--level L] [--limit N] [--query Q] [--yes]
                  [--config FILE] [--lang vi|en] [--compact]
```

| Lệnh | Việc làm | Ghi? |
| --- | --- | --- |
| `help` | Mô tả mọi lệnh và tham số dưới dạng JSON | — |
| `repos` | Danh sách repo, nhánh đích, nhóm, ghi chú, lần sync/merge/kiểm tra kết nối gần nhất | không |
| `status` | Nhánh đang checkout, thay đổi chưa commit, thao tác dở, remote; với mỗi nhánh local: upstream, ahead/behind, đã có trong đích chưa, có được bảo vệ không | không |
| `check` | Kiểm tra remote có trả lời không (`ls-remote`) | không (dùng mạng) |
| `fetch` | `git fetch --all --prune` | không (dùng mạng) |
| `sync` | Fetch rồi fast-forward nhánh local theo upstream | có, cần `--yes` |
| `merge-plan` | Preview merge: mặc định mọi nhánh có commit chưa có trong đích | không |
| `merge-apply` | Chạy plan của `merge-plan` | có, cần `--yes` |
| `merge-abort` | `git merge --abort` sau khi xung đột | có, cần `--yes` |
| `logs` | Đọc log hoạt động (giống trang Logs) | không |

- `--repo` nhận đường dẫn, tên hiển thị hoặc tên thư mục của repo trong workspace, hoặc đường dẫn bất kỳ của một work tree Git. Có thể viết repo ngay sau lệnh: `kapygit ai status api web`. Không truyền repo thì lệnh áp dụng cho mọi repo trong workspace.
- `--plan` nhận file chứa nguyên kết quả của `merge-plan`, phần `data` của nó, hoặc chỉ mảng `plans`. `-` nghĩa là đọc từ stdin.

### Kết quả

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
| `confirmation_required` | Lệnh ghi thiếu `--yes` | 2 |
| `refused` | Một quy tắc an toàn từ chối (tree bẩn, nhánh đổi, nhánh bảo vệ…) | 1 |
| `git` | Lệnh Git lỗi; `message` là output của Git | 1 |
| `io` | Lỗi file hoặc tiến trình | 1 |
| `git_unavailable` | Chưa cài Git hoặc Git cũ hơn 2.38.2 | 1 |

Thông báo dùng ngôn ngữ của ứng dụng (`--lang`, `KAPYGIT_LANG` hoặc Settings). Tên trường JSON luôn bằng tiếng Anh.

### Ví dụ: merge các nhánh mới vào `dev`

```sh
kapygit ai status                       # xem trước tình trạng
kapygit ai sync --yes                   # tùy chọn: lấy trạng thái mới nhất từ remote
kapygit ai merge-plan > plan.json       # preview; cho người dùng xem data.preview
kapygit ai merge-apply --plan plan.json --yes   # sau khi người dùng đồng ý
```

Nếu nhánh đổi giữa lúc preview và lúc chạy, `merge-apply` báo `refused`; khi đó tạo plan mới. Gặp xung đột thì batch dừng, repo ở lại nhánh đích với merge đang dở: sửa bằng Git hoặc chạy `kapygit ai merge-abort <repo> --yes`. Các merge đã xong trước đó vẫn được giữ.

## MCP: `kapygit mcp`

`kapygit mcp [--config FILE] [--lang vi|en]` đọc JSON-RPC 2.0 từ stdin, mỗi dòng một message, và trả lời trên stdout. Máy chủ hỗ trợ `initialize`, `ping`, `tools/list` và `tools/call`, với protocol `2025-06-18`, `2025-03-26` và `2024-11-05`.

Tên tool giống lệnh CLI nhưng dùng dấu gạch dưới: `repos`, `status`, `check`, `fetch`, `sync`, `merge_plan`, `merge_apply`, `merge_abort`, `logs`.

- Tham số là các trường JSON: `repos` (mảng), `target`, `branches` (mảng), `plans` (mảng plan của `merge_plan`), `repo`, `level`, `limit`, `query`, `confirm`.
- Mỗi tool có `inputSchema` và annotation (`readOnlyHint`, `destructiveHint`, `openWorldHint`), nên client biết tool nào cần hỏi người dùng.
- Kết quả trả về ở `structuredContent`, kèm bản văn bản JSON trong `content`. Lỗi có `isError: true`.

Claude Code:

```sh
claude mcp add kapybara-git -- kapygit mcp
```

Claude Desktop (`claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "kapybara-git": {"command": "kapygit", "args": ["mcp"]}
  }
}
```

Muốn dùng một workspace riêng cho agent thì thêm `"--config", "/đường/dẫn/config.json"` vào `args`.
