# Phát hành: GitHub Releases, npm, website

Tài liệu này ghi cách đưa một phiên bản ra ngoài: file chạy trên GitHub Releases, gói npm `kapygit` và website `kapybara.konexforge.com`. Merge một phiên bản mới vào `main` là phát hành (phần 2). Workflow không giữ token npm (dùng trusted publishing); deploy website dùng một API token Cloudflare đặt trong secrets của repo (phần 4).

## 1. Chuẩn bị phiên bản

1. Đổi `version` trong `Cargo.toml` (gốc workspace), chạy `cargo build` để cập nhật `Cargo.lock`.
2. Thêm mục `## <phiên bản> · <ngày>` vào đầu `CHANGELOG.md`. Mục này thành ghi chú của release; workflow dừng nếu thiếu hoặc rỗng.
3. Sửa số phiên bản và câu trạng thái trên website (`site/index.html`, `site/en/index.html`, `site/llms.txt`, `VERSION` trong `scripts/set-site-domain.py`), chạy `python3 scripts/set-site-domain.py kapybara.konexforge.com` rồi `python3 scripts/check-site.py`.
4. Chạy `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `node --test npm/kapygit/test/launcher.test.js` và `python3 -m unittest discover -s scripts/release`.
5. Merge `dev` vào `main` qua pull request (workflow **Check** chạy trên PR này).

## 2. Phát hành tự động khi merge vào `main`

Giống Guinea Note: merge vào `main` một phiên bản chưa có tag là phát hành. Không ai cần push tag. Workflow **Release** (`.github/workflows/release.yml`):

| Job | Việc làm |
| --- | --- |
| `plan` | Đọc phiên bản trong `Cargo.toml` (`scripts/release/release.py version`), kiểm tra mục CHANGELOG, hỏi GitHub tag `v<phiên bản>` đã có chưa. Có rồi thì dừng, không build gì, trừ khi `NPM_PUBLISH` bật mà npm chưa có phiên bản đó (xem dưới). |
| `check` | Gọi workflow **Check**: fmt, Clippy, test trên Linux và Windows, test với Git tối thiểu 2.38.2. |
| `build` | Test và build bản release cho Linux x86_64/ARM64 và Windows x86_64, kiểm tra `kapygit --version`, đóng gói `kapygit-<phiên bản>-<target>.tar.gz|zip`. |
| `release` | Tính `SHA256SUMS.txt`, tạo `kapygit.rb` (Homebrew, chỉ Linux) và `kapygit.json` (Scoop), **tự tạo tag có chú thích** `v<phiên bản>` qua GitHub API, rồi publish release (không phải bản nháp) với ghi chú lấy từ CHANGELOG. Bản có `-` (alpha, beta, rc) là prerelease, bản ổn định là latest. Cuối cùng tải lại ẩn danh `SHA256SUMS.txt` và mọi file nó liệt kê để kiểm tra. |
| `npm` | Tạo 4 gói npm (artifact `npm-packages`); publish khi biến `NPM_PUBLISH` là `true` (phần 3). Gói đã có trên npm thì bỏ qua. |
| `site` | Deploy `site/` lên Cloudflare Pages khi biến `SITE_DEPLOY` là `true` (phần 4). |

Các trường hợp khác:

- **Merge không đổi phiên bản:** `plan` thấy tag đã có, không build, không release. Website vẫn deploy nếu bật `SITE_DEPLOY`.
- **Push tag bằng tay** (`git tag -a v2.2.0 …; git push origin v2.2.0`) vẫn chạy được: tag phải khớp `Cargo.toml`, và lần merge sau thấy tag đã có nên không phát hành lại.
- **Chạy thử:** Actions → Release → Run workflow, để `dry_run` bật (mặc định). Build và kiểm tra trên nhánh bất kỳ, giữ archive làm artifact, không tạo tag hay release, không publish, không deploy.
- **Chạy lại lượt lỗi** an toàn: tag và release chỉ được tạo khi chưa có, gói npm đã có thì bỏ qua.
- **Lượt phát hành dừng sau khi đã có tag** (job `npm` không chạy): lần push lên `main` sau, `plan` thấy tag đã có nhưng npm chưa có `kapygit@<phiên bản>` khi `NPM_PUBLISH` bật, nên build lại cùng phiên bản, giữ tag và GitHub release, rồi publish npm. Chạy lại lượt cũ không đủ vì nó dùng workflow của commit cũ.

Tag do workflow tạo bằng `GITHUB_TOKEN` không kích hoạt workflow lần nữa, nên mỗi phiên bản chỉ build một lần.

## 3. npm

### Cách đóng gói

Gói `kapygit` (thư mục `npm/kapygit/`) chỉ có launcher `bin/kapygit.js`. File chạy nằm trong 3 gói nền tảng, khai báo trong `optionalDependencies`. Mỗi gói có trường `os`/`cpu` (và `libc` với Linux), nên npm chỉ cài gói khớp với máy:

| Gói | Target Rust | Ghi chú |
| --- | --- | --- |
| `@cmm_cmm/kapygit-linux-x64` | `x86_64-unknown-linux-gnu` | glibc |
| `@cmm_cmm/kapygit-linux-arm64` | `aarch64-unknown-linux-gnu` | glibc |
| `@cmm_cmm/kapygit-win32-x64` | `x86_64-pc-windows-msvc` | Windows ARM64 chạy bản này qua giả lập |

Launcher chạy binary với cùng tham số và terminal (`stdio: "inherit"`) và trả lại mã thoát của nó. Nếu máy không có gói phù hợp (Linux musl/Alpine, nền tảng khác) hoặc gói bị bỏ qua (`--omit=optional`), nó báo cách sửa và thoát mã 1. Biến `KAPYGIT_BINARY` chỉ tới một binary khác.

`scripts/release/npm-pack.mjs <phiên bản> <thư mục archive> <thư mục ra>` giải nén archive của release, tạo 4 thư mục sẵn sàng cho `npm publish` và đặt mọi gói cùng một phiên bản. Bản có `-` (alpha, beta, rc) dùng dist-tag `next`, nên `npm install kapygit` vẫn lấy bản ổn định; bản ổn định dùng `latest`.

Thử trên máy (không cần đủ 5 archive):

```bash
node scripts/release/npm-pack.mjs 2.1.0 <thư mục archive> npm-out --allow-missing
cd npm-out/kapygit && npm pack --dry-run
```

### Lần publish đầu tiên (làm tay)

npm chỉ cho cấu hình trusted publisher cho gói đã tồn tại, nên lần đầu publish bằng tài khoản:

1. Các gói nền tảng nằm trong scope cá nhân `@cmm_cmm` (giống `@cmm_cmm/guinea-note-*` của GuineaNote), nên không cần tạo organization. Launcher `kapygit` không có scope.
2. Tải artifact `npm-packages` của lượt chạy Release: `gh run download <run-id> -n npm-packages -D npm-out`.
3. Gói Linux phải giữ quyền chạy (`755`) cho `bin/kapygit`. `npm pack` trên Windows bỏ quyền này (Windows không có bit thực thi), nên khi publish từ Windows hãy đóng gói hai gói Linux trên Linux, WSL hoặc Docker rồi `npm publish <file>.tgz`; kiểm tra bằng `tar -tvzf`. Workflow chạy trên Linux nên không gặp vấn đề này.
4. `npm login`, rồi publish 3 gói nền tảng trước, `kapygit` sau cùng (`--tag next` thay cho `latest` nếu là alpha/beta/rc). Tài khoản bật 2FA nên mỗi lệnh cần `--otp <mã>`:

   ```bash
   for p in linux-x64 linux-arm64 win32-x64 kapygit; do
     npm publish "./npm-out/$p" --access public --tag latest
   done
   ```

### Trusted publishing (các lần sau)

1. Với **từng gói trong 4 gói**, trên npmjs.com hoặc bằng `npm trust github <gói> --file release.yml --repo cmm-cmm/KapybaraGit`: Settings → Trusted publisher → GitHub Actions. Organization or user `cmm-cmm`, repository `KapybaraGit`, workflow filename `release.yml`, environment để trống.
2. Trong repo GitHub đặt biến `NPM_PUBLISH=true` (Settings → Secrets and variables → Actions → Variables, hoặc `gh variable set NPM_PUBLISH --body true`).
3. Từ đó mỗi lần phát hành tự publish lên npm bằng OIDC: job cần `id-token: write`, npm ≥ 11.5.1 và **không** đặt `registry-url` cho `actions/setup-node`. Khi repo public, npm tự gắn provenance.
4. Sau khi trusted publishing chạy được, có thể bật "Require two-factor authentication and disallow tokens" trong Settings của từng gói.

Muốn tạm dừng publish tự động thì xóa biến `NPM_PUBLISH` hoặc đặt giá trị khác `true`; job vẫn tạo artifact.

### Kiểm tra sau khi publish

- `npx kapygit --version` trên Linux và Windows;
- mở TUI thật qua `npx kapygit`: phím, chuột, `Ctrl+C`, `q`, mã thoát;
- `npx -y kapygit mcp` với một MCP client;
- cài với `--ignore-scripts` (launcher không cần script cài đặt).

Bước tiếp theo đã lên kế hoạch: `kapygit mcp install --npx` ghi cấu hình MCP dùng `npx -y kapygit mcp`.

## 4. Website

Website tĩnh nằm trong `site/` (không có bước build); cách viết và kiểm tra ở [site/README.md](../site/README.md). Repo có `wrangler.toml` (`name = "kapybara-git"`, `pages_build_output_dir = "site"`), nên dùng Wrangler.

Site đã chạy từ 13/12/2026 (project `kapybara-git`, tên miền `kapybara.konexforge.com`).

### Deploy tự động (job `site` của workflow Release)

Project Pages được tạo bằng Wrangler nên không nối Git được; workflow deploy bằng Wrangler với API token. Bật một lần:

1. Cloudflare → My Profile → API Tokens → Create Token → Custom token, quyền **Account → Cloudflare Pages → Edit**, chỉ cho tài khoản chứa `konexforge.com`. Ghi lại Account ID (trang Overview của tài khoản).
2. Trong repo GitHub: Settings → Secrets and variables → Actions:
   - Secrets: `CLOUDFLARE_API_TOKEN` và `CLOUDFLARE_ACCOUNT_ID`;
   - Variables: `SITE_DEPLOY` = `true`.

Từ đó mỗi lần push lên `main` (kể cả merge không đổi phiên bản) chạy `scripts/check-site.py` rồi `wrangler pages deploy site --project-name kapybara-git --branch main`. Khi có phát hành, job chờ release xong nên link tải đã có file. Xóa biến `SITE_DEPLOY` để tắt.

### Deploy bằng tay

```bash
python3 scripts/check-site.py
npx wrangler pages deploy site --project-name kapybara-git --branch main
```

Wrangler 4.16x chuyển lệnh tạo project Pages sang Workers và báo lỗi với `wrangler.toml` dạng Pages; project này được tạo bằng `wrangler pages project create kapybara-git --production-branch main --force`. Chỉ lần tạo cần `--force`, các lệnh sau chạy thẳng trên Pages.

Cách thiết lập lần đầu, ghi lại để tham khảo:

```bash
python3 scripts/check-site.py
npx wrangler pages project create kapybara-git --production-branch main
npx wrangler pages deploy
```

Sau đó gắn tên miền trong dashboard: project `kapybara-git` → Custom domains → `kapybara.konexforge.com`. Cloudflare tự tạo CNAME trỏ về `kapybara-git.pages.dev` vì `konexforge.com` cùng tài khoản; đừng tự tạo CNAME trước.

Khi gói npm đã lên, cập nhật mục cài đặt và Hỏi đáp của website (hai ngôn ngữ, cả JSON-LD FAQ) và `site/llms.txt`, rồi chạy lại `scripts/check-site.py`.
