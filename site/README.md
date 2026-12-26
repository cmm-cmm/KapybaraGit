# Website Kapybara Git

Trang giới thiệu tĩnh, HTML/CSS thuần: không có bước build, không JavaScript, không tải font hay thư viện từ bên ngoài.

```
site/
  index.html        trang tiếng Việt (mặc định)
  en/index.html     trang tiếng Anh
  404.html          trang lỗi (not_found_handling = "404-page" trong wrangler.toml)
  assets/style.css  toàn bộ CSS
  assets/img/       ảnh chụp màn hình (WebP), logo, favicon
  _headers          header bảo mật và cache
  .assetsignore     file không tải lên (README.md, .nojekyll)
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
- Ảnh trong `assets/img/` (cả `og-image.jpg`) chụp từ bản phát hành 2.7.0 ngày 26/12/2026, trên repo mẫu của `scripts/screenshots/demo-workspace.sh`, rộng tối đa 1.600 px.

Khi phát hành phiên bản mới, đổi `VERSION` trong `scripts/set-site-domain.py`, dòng trạng thái (`2.7.0 · Linux và Windows`), mục Phiên bản và Hỏi đáp ở cả hai trang, rồi chạy `python3 scripts/set-site-domain.py kapybara.konexforge.com` và `python3 scripts/check-site.py`.

## Publish

Giống Guinea Note, site chạy bằng Cloudflare Worker với static assets: Worker `kapybara-git`, tên miền `https://kapybara.konexforge.com/`, cấu hình trong `wrangler.toml` ở thư mục gốc. Cloudflare Workers Builds nối Worker với `cmm-cmm/KapybaraGit` và chạy `npx wrangler deploy` mỗi lần push lên `main`, nên merge vào `main` là website cập nhật. Cách thiết lập một lần ở [docs/release.md](../docs/release.md), phần 4. Deploy bằng tay từ `main`:

```bash
python3 scripts/check-site.py
npx wrangler deploy
```

Nếu đổi tên miền: sửa `pattern` trong `wrangler.toml`, chạy `python3 scripts/set-site-domain.py <tên-miền-mới>` rồi `python3 scripts/check-site.py`. Script viết lại khối `<!-- seo -->` ở đầu hai trang (canonical, hreflang, Open Graph, Twitter card, JSON-LD) và các file `sitemap.xml`, `robots.txt`, `llms.txt`. Khi sửa mục Hỏi đáp trên trang, chạy lại script để JSON-LD FAQ khớp với nội dung hiện trên trang (script kiểm tra sẽ báo nếu lệch).

Sau khi site chạy: gửi `https://kapybara.konexforge.com/sitemap.xml` trong Google Search Console và Bing Webmaster Tools; kiểm tra dữ liệu có cấu trúc bằng Rich Results Test của Google.

**GitHub Pages.** GitHub Pages chỉ phục vụ thư mục gốc hoặc `docs/`, nên thư mục `site/` cần một workflow Actions (`actions/upload-pages-artifact` với `path: site`, rồi `actions/deploy-pages`). Với repo private, GitHub Pages cần gói trả phí. Site dạng `cmm-cmm.github.io/KapybaraGit/` chạy dưới đường dẫn con, nên `404.html` (dùng đường dẫn tuyệt đối `/`) cần sửa lại; hai trang chính dùng đường dẫn tương đối nên không ảnh hưởng.

Link GitHub trên site chỉ tới `main`, nên nội dung tài liệu khớp sau khi `dev` được merge vào `main`. Repo `cmm-cmm/KapybaraGit` là public từ 13/12/2026, nên người ngoài mở được các link này. Quy trình phát hành chung (GitHub Releases, npm, website) ở [docs/release.md](../docs/release.md).
