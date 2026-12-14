# Website Kapybara Git

Trang giới thiệu tĩnh, HTML/CSS thuần: không có bước build, không JavaScript, không tải font hay thư viện từ bên ngoài.

```
site/
  index.html        trang tiếng Việt (mặc định)
  en/index.html     trang tiếng Anh
  404.html          trang lỗi (Cloudflare Pages tự dùng)
  assets/style.css  toàn bộ CSS
  assets/img/       ảnh chụp màn hình (WebP), logo, favicon
  _headers          header bảo mật, cache, noindex cho *.pages.dev
  sitemap.xml, robots.txt, llms.txt   sinh bởi scripts/set-site-domain.py
  .nojekyll         để GitHub Pages phục vụ nguyên thư mục
```

## Xem thử trên máy

Mở thẳng `site/index.html` trong trình duyệt, hoặc chạy một server tĩnh bất kỳ:

```bash
python3 -m http.server -d site 8080   # rồi mở http://localhost:8080
```

## Kiểm tra trước khi publish

```bash
python3 scripts/check-site.py
```

Script kiểm tra: `lang`, title, mô tả, mọi link và ảnh nội bộ tồn tại, ảnh có `alt` và kích thước, hai trang vi/en có cùng số mục và cùng bộ ảnh, mỗi ảnh dưới 400 KB.

## Nội dung lấy từ đâu

- Mô tả, tính năng, cài đặt và mô hình an toàn theo `README.md` / `README.en.md`.
- Số đo hiệu năng theo `CHANGELOG.md` (mục 2.0.0-alpha.4) và `docs/performance.md`.
- Ảnh trong `assets/img/` chuyển từ `docs/screenshots/` và từ ảnh chụp ứng dụng các đợt 12–13/12/2026, thu lại còn chiều ngang tối đa 1.600 px.

Khi phát hành phiên bản mới, đổi `VERSION` trong `scripts/set-site-domain.py`, dòng trạng thái (`2.3.0 · Linux và Windows`), mục Phiên bản và Hỏi đáp ở cả hai trang, rồi chạy `python3 scripts/set-site-domain.py kapybara.konexforge.com` và `python3 scripts/check-site.py`.

## Publish

Site chạy trên Cloudflare Pages từ 13/12/2026: project `kapybara-git` (production branch `main`), tên miền `https://kapybara.konexforge.com/`, bản phụ `https://kapybara-git.pages.dev/`. Project được tạo bằng Wrangler và không kết nối Git. Workflow Release deploy site mỗi lần push lên `main` khi đã bật `SITE_DEPLOY` (cách bật ở [docs/release.md](../docs/release.md), phần 4); khi chưa bật, deploy bằng tay từ `main`:

```bash
python3 scripts/check-site.py
npx wrangler pages deploy site --project-name kapybara-git --branch main
```

Cách thiết lập ban đầu, ghi lại để tham khảo:

**Cloudflare Pages (đã chọn, tên miền `kapybara.konexforge.com`).**

Repo có sẵn `wrangler.toml` ở thư mục gốc (`name = "kapybara-git"`, `pages_build_output_dir = "site"`), nên Cloudflare lấy thư mục xuất từ file này và không cần bước build.

1. Tên miền đã được gắn sẵn vào trang. Nếu đổi tên miền, chạy lại:
   `python3 scripts/set-site-domain.py <tên-miền-mới>` rồi `python3 scripts/check-site.py`.
   Script viết lại khối `<!-- seo -->` ở đầu hai trang (canonical, hreflang, Open Graph, Twitter card, JSON-LD) và các file `sitemap.xml`, `robots.txt`, `llms.txt`. Khi sửa mục Hỏi đáp trên trang, chạy lại script để JSON-LD FAQ khớp với nội dung hiện trên trang (script kiểm tra sẽ báo nếu lệch).
2. Tạo project, chọn một trong hai:
   - Kết nối Git: Workers & Pages → Create → Pages → Connect to Git → chọn `cmm-cmm/KapybaraGit`. Production branch `main`, Framework preset `None`, Build command để trống, Root directory để trống (thư mục gốc). Mỗi lần push lên `main` site tự cập nhật; nhánh khác thành bản xem trước.
   - Tải lên từ máy: `npx wrangler pages deploy` (đọc `wrangler.toml`), hoặc ghi rõ `npx wrangler pages deploy site --project-name kapybara-git --branch main`.
3. Gắn subdomain: trong project → Custom domains → Set up a custom domain → nhập `kapybara.konexforge.com` → Continue. Vì konexforge.com đã là zone trên cùng tài khoản Cloudflare, Cloudflare tự tạo bản ghi CNAME trỏ về `kapybara-git.pages.dev` và cấp chứng chỉ HTTPS. Đừng tự tạo CNAME trước bước này: Cloudflare ghi rõ làm vậy sẽ gây lỗi 522. Nếu zone đang bật Zone Hold, tạm tắt nó khi gắn.
4. Kiểm tra: mở `https://kapybara.konexforge.com/` và `/en/`, xem header bằng `curl -I`.

Địa chỉ `kapybara-git.pages.dev` vẫn mở được song song, nhưng `_headers` gắn `X-Robots-Tag: noindex` cho nó và canonical trỏ về tên miền riêng, nên công cụ tìm kiếm chỉ lấy `kapybara.konexforge.com`. Muốn chuyển hẳn thì dùng Bulk Redirects của Cloudflare.

Sau khi site chạy: gửi `https://kapybara.konexforge.com/sitemap.xml` trong Google Search Console và Bing Webmaster Tools; kiểm tra dữ liệu có cấu trúc bằng Rich Results Test của Google.

**GitHub Pages.** GitHub Pages chỉ phục vụ thư mục gốc hoặc `docs/`, nên thư mục `site/` cần một workflow Actions (`actions/upload-pages-artifact` với `path: site`, rồi `actions/deploy-pages`). Với repo private, GitHub Pages cần gói trả phí. Site dạng `cmm-cmm.github.io/KapybaraGit/` chạy dưới đường dẫn con, nên `404.html` (dùng đường dẫn tuyệt đối `/`) cần sửa lại; hai trang chính dùng đường dẫn tương đối nên không ảnh hưởng.

Link GitHub trên site chỉ tới `main`, nên nội dung tài liệu khớp sau khi `dev` được merge vào `main`. Repo `cmm-cmm/KapybaraGit` là public từ 13/12/2026, nên người ngoài mở được các link này. Quy trình phát hành chung (GitHub Releases, npm, website) ở [docs/release.md](../docs/release.md).
