# Phát hành: GitHub Releases, npm, website

Tài liệu này ghi cách đưa một phiên bản ra ngoài: file chạy trên GitHub Releases, gói npm `kapygit` và website `kapybara.konexforge.com`. Những bước cần tài khoản (npm, Cloudflare) làm tay; workflow không giữ token nào.

## 1. Chuẩn bị phiên bản

1. Đổi `version` trong `Cargo.toml` (gốc workspace), chạy `cargo build` để cập nhật `Cargo.lock`.
2. Thêm mục phiên bản vào đầu `CHANGELOG.md`.
3. Sửa số phiên bản và câu trạng thái trên website (`site/index.html`, `site/en/index.html`, `site/llms.txt`), rồi chạy `python3 scripts/check-site.py`.
4. Chạy `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` và `node --test npm/kapygit/test/launcher.test.js`.
5. Merge `dev` vào `main` qua pull request (workflow **Check** chạy trên PR này).

## 2. GitHub Releases

Push tag trên `main`:

```bash
git tag v2.1.0
git push origin v2.1.0
```

Workflow **Release** (`.github/workflows/release.yml`):

- build và test file chạy cho Linux x86_64/ARM64 và Windows x86_64 (giai đoạn này không phát hành macOS);
- đóng gói `kapygit-<phiên bản>-<target>.tar.gz|zip`, tính `SHA256SUMS.txt`;
- tạo `kapygit.rb` (Homebrew, chỉ Linux) và `kapygit.json` (Scoop) bằng `scripts/release/manifests.py`;
- tạo **bản nháp** release, đánh dấu prerelease khi tag có `-` (alpha, beta, rc);
- job `npm` tạo 4 gói npm và giữ chúng thành artifact `npm-packages` (xem phần 3).

Kiểm tra bản nháp (tải một archive, đối chiếu SHA-256, chạy `kapygit --version`), rồi bấm **Publish release**.

## 3. npm

### Cách đóng gói

Gói `kapygit` (thư mục `npm/kapygit/`) chỉ có launcher `bin/kapygit.js`. File chạy nằm trong 3 gói nền tảng, khai báo trong `optionalDependencies`. Mỗi gói có trường `os`/`cpu` (và `libc` với Linux), nên npm chỉ cài gói khớp với máy:

| Gói | Target Rust | Ghi chú |
| --- | --- | --- |
| `@cmm_cmm/kapygit-linux-x64` | `x86_64-unknown-linux-gnu` | glibc |
| `@cmm_cmm/kapygit-linux-arm64` | `aarch64-unknown-linux-gnu` | glibc |
| `@cmm_cmm/kapygit-win32-x64` | `x86_64-pc-windows-msvc` | Windows ARM64 chạy bản này qua giả lập |

Launcher chạy binary với cùng tham số và terminal (`stdio: "inherit"`) và trả lại mã thoát của nó. Nếu máy không có gói phù hợp (macOS ở giai đoạn này, Linux musl/Alpine, nền tảng khác) hoặc gói bị bỏ qua (`--omit=optional`), nó báo cách sửa và thoát mã 1. Biến `KAPYGIT_BINARY` chỉ tới một binary khác.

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
     npm publish "npm-out/$p" --access public --tag latest
   done
   ```

### Trusted publishing (các lần sau)

1. Với **từng gói trong 4 gói**, trên npmjs.com hoặc bằng `npm trust github <gói> --file release.yml --repo cmm-cmm/KapybaraGit`: Settings → Trusted publisher → GitHub Actions. Organization or user `cmm-cmm`, repository `KapybaraGit`, workflow filename `release.yml`, environment để trống.
2. Trong repo GitHub đặt biến `NPM_PUBLISH=true` (Settings → Secrets and variables → Actions → Variables, hoặc `gh variable set NPM_PUBLISH --body true`).
3. Từ đó mỗi tag `v*` tự publish lên npm bằng OIDC: job cần `id-token: write`, npm ≥ 11.5.1 và **không** đặt `registry-url` cho `actions/setup-node`. Khi repo public, npm tự gắn provenance.
4. Sau khi trusted publishing chạy được, có thể bật "Require two-factor authentication and disallow tokens" trong Settings của từng gói.

Muốn tạm dừng publish tự động thì xóa biến `NPM_PUBLISH` hoặc đặt giá trị khác `true`; job vẫn tạo artifact.

### Kiểm tra sau khi publish

- `npx kapygit --version` trên Linux và Windows; trên macOS lệnh phải báo chưa có bản build;
- mở TUI thật qua `npx kapygit`: phím, chuột, `Ctrl+C`, `q`, mã thoát;
- `npx -y kapygit mcp` với một MCP client;
- cài với `--ignore-scripts` (launcher không cần script cài đặt).

Bước tiếp theo đã lên kế hoạch: `kapygit mcp install --npx` ghi cấu hình MCP dùng `npx -y kapygit mcp`.

## 4. Website

Website tĩnh nằm trong `site/` (không có bước build); cách viết và kiểm tra ở [site/README.md](../site/README.md). Repo có `wrangler.toml` (`name = "kapybara-git"`, `pages_build_output_dir = "site"`), nên dùng Wrangler.

Site đã chạy từ 13/12/2026 (project `kapybara-git`, tên miền `kapybara.konexforge.com`). Mỗi lần sửa site, deploy lại từ `main`:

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

Sau đó gắn tên miền trong dashboard: project `kapybara-git` → Custom domains → `kapybara.konexforge.com`. Cloudflare tự tạo CNAME trỏ về `kapybara-git.pages.dev` vì `konexforge.com` cùng tài khoản; đừng tự tạo CNAME trước. Lần sau chỉ cần `npx wrangler pages deploy` từ `main`, hoặc kết nối project với repo GitHub để mỗi lần push lên `main` tự cập nhật.

Khi gói npm đã lên, cập nhật mục cài đặt và Hỏi đáp của website (hai ngôn ngữ, cả JSON-LD FAQ) và `site/llms.txt`, rồi chạy lại `scripts/check-site.py`.
