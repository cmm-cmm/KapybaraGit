# Website Kapybara Git

Trang giới thiệu tĩnh, HTML/CSS thuần: không có bước build, không JavaScript, không tải font hay thư viện từ bên ngoài.

```
site/
  index.html        trang tiếng Việt (mặc định)
  en/index.html     trang tiếng Anh
  404.html          trang lỗi (Cloudflare Pages tự dùng)
  assets/style.css  toàn bộ CSS
  assets/img/       ảnh chụp màn hình (WebP), logo, favicon
  _headers          header bảo mật và cache cho Cloudflare Pages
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
- Số đo hiệu năng theo `CHANGELOG.md` (mục Chưa phát hành) và `docs/performance.md`.
- Ảnh trong `assets/img/` chuyển từ `docs/screenshots/` và từ ảnh chụp ứng dụng các đợt 12–13/12/2026, thu lại còn chiều ngang tối đa 1.600 px.

Khi phát hành phiên bản đầu tiên, cập nhật dòng trạng thái (`2.0.0-alpha.3 · đang phát triển`) và khung "Chưa có bản phát hành đóng gói" ở cả hai trang.

## Publish

Site chưa được đưa lên mạng. Hai cách, chọn một:

**Cloudflare Pages (khuyến nghị, chạy được cả khi repo còn private).**

- Kết nối repo: Workers & Pages → Create → Pages → Connect to Git → chọn `cmm-cmm/KapybaraGit`. Production branch `main`, Framework preset `None`, Build command để trống, Build output directory `site`.
- Hoặc tải lên trực tiếp từ máy (Wrangler): `npx wrangler pages deploy site --project-name kapybara-git`.
- Tên miền riêng: Custom domains trong project Pages.

**GitHub Pages.** GitHub Pages chỉ phục vụ thư mục gốc hoặc `docs/`, nên thư mục `site/` cần một workflow Actions (`actions/upload-pages-artifact` với `path: site`, rồi `actions/deploy-pages`). Với repo private, GitHub Pages cần gói trả phí. Site dạng `cmm-cmm.github.io/KapybaraGit/` chạy dưới đường dẫn con, nên `404.html` (dùng đường dẫn tuyệt đối `/`) cần sửa lại; hai trang chính dùng đường dẫn tương đối nên không ảnh hưởng.

Link GitHub trên site chỉ tới `main`, nên nội dung tài liệu khớp sau khi `dev` được merge vào `main`. Khi repo còn private, người ngoài bấm các link đó sẽ gặp trang 404 của GitHub.
