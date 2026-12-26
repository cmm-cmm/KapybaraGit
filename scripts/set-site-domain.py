#!/usr/bin/env python3
"""Gắn tên miền cuối cùng vào site/ (chạy lại được nhiều lần).

    python3 scripts/set-site-domain.py kapybara.konexforge.com

Viết lại khối <!-- seo --> trong site/index.html và site/en/index.html:
canonical, hreflang, Open Graph, Twitter card và JSON-LD (SoftwareApplication,
SoftwareSourceCode, WebSite, WebPage, FAQPage lấy từ mục hỏi đáp hiện trên trang).
Viết site/sitemap.xml, site/robots.txt và site/llms.txt.
Chỉ dùng thư viện chuẩn.
"""
import html
import json
import re
import sys
from datetime import date
from pathlib import Path

SITE = Path(__file__).resolve().parent.parent / "site"
REPO = "https://github.com/cmm-cmm/KapybaraGit"
VERSION = "2.7.0"
HOST_RE = re.compile(r"^(?=.{4,253}$)([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$")
NPM = "https://www.npmjs.com/package/kapygit"
LAZYGIT = "https://github.com/jesseduffield/lazygit"
KONEX = "https://konexforge.com/"
FEATURES = {
    "vi": ["Workspace nhiều Git repo: nhóm, ghi chú, bộ lọc, quét thư mục",
           "Sync, Pull all và Merge all cho nhiều repo, có xem trước và dự báo xung đột",
           "Branch, Git graph, lịch sử và diff theo file",
           "Stash, tag, cherry-pick, revert, rebase tuyến tính, bisect, worktree",
           "Bảo vệ main, master và nhánh tự chọn",
           "kapygit ai (JSON) và kapygit mcp (MCP server) cho AI agent"],
    "en": ["Workspace of many Git repositories: groups, notes, filters, folder scan",
           "Sync, Pull all and Merge all across repositories, with preview and conflict forecast",
           "Branches, Git graph, history and per-file diffs",
           "Stash, tags, cherry-pick, revert, linear rebase, bisect, worktrees",
           "Protection for main, master and branches you choose",
           "kapygit ai (JSON) and kapygit mcp (MCP server) for AI agents"],
}
KEYWORDS = "git, tui, multi-repo, git client, terminal, lazygit alternative, mcp, rust"
START, END = "<!-- seo:start (scripts/set-site-domain.py) -->", "<!-- seo:end -->"

PAGES = [
    {"file": "index.html", "path": "/", "lang": "vi", "alt": "en_US",
     "img_alt": "Logo Kapybara Git cạnh ảnh chụp trang Workspace trong terminal"},
    {"file": "en/index.html", "path": "/en/", "lang": "en", "alt": "vi_VN",
     "img_alt": "Kapybara Git logo next to a screenshot of the Workspace screen in a terminal"},
]


def text(fragment: str) -> str:
    """HTML nhỏ -> chữ: bỏ thẻ, giải mã thực thể, gộp khoảng trắng."""
    return re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", "", fragment))).strip()


def meta(page_html: str, attr: str, name: str) -> str:
    m = re.search(rf'<meta {attr}="{re.escape(name)}" content="([^"]*)">', page_html)
    if not m:
        raise SystemExit(f'thiếu <meta {attr}="{name}">')
    return html.unescape(m.group(1))


def jsonld(page: dict, page_html: str, base: str) -> str:
    url = base + page["path"]
    title = text(re.search(r"<title>(.*?)</title>", page_html, re.S).group(1))
    desc = meta(page_html, "name", "description")
    app_id, site_id = base + "/#app", base + "/#website"
    maker = {"@id": KONEX + "#organization"}
    graph = [
        {"@type": "Organization", "@id": KONEX + "#organization", "name": "Konex Forge", "url": KONEX},
        {"@type": "WebSite", "@id": site_id, "url": base + "/", "name": "Kapybara Git",
         "inLanguage": ["vi", "en"], "publisher": maker},
        {"@type": "WebPage", "@id": url + "#page", "url": url, "name": title, "description": desc,
         "inLanguage": page["lang"], "isPartOf": {"@id": site_id}, "about": {"@id": app_id},
         "primaryImageOfPage": base + "/assets/img/og-image.jpg", "dateModified": date.today().isoformat(),
         "mentions": {"@type": "SoftwareApplication", "name": "lazygit", "url": LAZYGIT,
                      "applicationCategory": "DeveloperApplication"}},
        {"@type": "SoftwareApplication", "@id": app_id, "name": "Kapybara Git", "alternateName": "kapygit",
         "description": desc, "url": base + "/", "applicationCategory": "DeveloperApplication",
         "applicationSubCategory": "Git client (terminal UI)",
         "operatingSystem": "Linux, Windows", "softwareVersion": VERSION,
         "softwareRequirements": "Git 2.38.2 or later",
         "license": "https://opensource.org/licenses/MIT", "inLanguage": ["vi", "en"],
         "image": base + "/assets/img/icon-512.png",
         "screenshot": base + "/assets/img/workspace-" + page["lang"] + ".webp",
         "author": maker, "publisher": maker,
         "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"}, "isAccessibleForFree": True,
         "downloadUrl": REPO + "/releases/latest", "installUrl": NPM,
         "releaseNotes": REPO + "/blob/main/CHANGELOG.md", "featureList": FEATURES[page["lang"]],
         "keywords": KEYWORDS, "sameAs": [REPO, NPM]},
        {"@type": "SoftwareSourceCode", "@id": base + "/#source", "name": "Kapybara Git",
         "codeRepository": REPO, "programmingLanguage": "Rust",
         "runtimePlatform": "Rust 1.89 or later (to build)",
         "license": "https://opensource.org/licenses/MIT", "targetProduct": {"@id": app_id}},
    ]
    qa = re.findall(r'<div class="qa">(?:<details[^>]*><summary>)?<h3>(.*?)</h3>(?:</summary>)?<p>(.*?)</p>(?:</details>)?</div>', page_html, re.S)
    if qa:
        graph.append({"@type": "FAQPage", "@id": url + "#faq", "inLanguage": page["lang"],
                      "mainEntity": [{"@type": "Question", "name": text(q),
                                      "acceptedAnswer": {"@type": "Answer", "text": text(a)}} for q, a in qa]})
    data = json.dumps({"@context": "https://schema.org", "@graph": graph}, ensure_ascii=False, indent=1)
    return data.replace("<", "\\u003c")  # không để "</script>" lọt vào


def head_block(page: dict, page_html: str, base: str) -> str:
    url = base + page["path"]
    img = base + "/assets/img/og-image.jpg"
    title = meta(page_html, "property", "og:title")
    desc = meta(page_html, "property", "og:description")
    esc = lambda s: html.escape(s, quote=True)
    tags = [
        START,
        f'<link rel="canonical" href="{url}">',
        f'<link rel="alternate" hreflang="vi" href="{base}/">',
        f'<link rel="alternate" hreflang="en" href="{base}/en/">',
        f'<link rel="alternate" hreflang="x-default" href="{base}/">',
        f'<meta property="og:url" content="{url}">',
        '<meta property="og:site_name" content="Kapybara Git">',
        f'<meta property="og:image" content="{img}">',
        '<meta property="og:image:type" content="image/jpeg">',
        '<meta property="og:image:width" content="1200">',
        '<meta property="og:image:height" content="630">',
        f'<meta property="og:image:alt" content="{esc(page["img_alt"])}">',
        f'<meta property="og:locale:alternate" content="{page["alt"]}">',
        '<meta name="twitter:card" content="summary_large_image">',
        f'<meta name="twitter:title" content="{esc(title)}">',
        f'<meta name="twitter:description" content="{esc(desc)}">',
        f'<meta name="twitter:image" content="{img}">',
        f'<meta name="twitter:image:alt" content="{esc(page["img_alt"])}">',
        '<script type="application/ld+json">',
    ]
    return ("\n".join("  " + t for t in tags) + "\n" + jsonld(page, page_html, base)
            + "\n  </script>\n  " + END + "\n")


def write_pages(base: str) -> None:
    for page in PAGES:
        file = SITE / page["file"]
        s = file.read_text(encoding="utf-8")
        s = re.sub(r"[ \t]*" + re.escape(START) + r".*?" + re.escape(END) + r"[ \t]*\n", "", s, flags=re.S)
        # thẻ phụ thuộc tên miền nằm ngoài khối (bản tương đối ban đầu)
        s = re.sub(r'\n[ \t]*<link rel="alternate" hreflang="[^"]*"[^>]*>', "", s)
        s = re.sub(r'\n[ \t]*<link rel="canonical"[^>]*>', "", s)
        s = re.sub(r'\n[ \t]*<meta property="og:(url|image)"[^>]*>', "", s)
        anchor = re.search(r'\n[ \t]*<link rel="stylesheet"', s)
        if not anchor:
            raise SystemExit(f'{page["file"]}: không tìm thấy <link rel="stylesheet"> để chèn khối SEO')
        s = s[:anchor.start() + 1] + head_block(page, s, base) + s[anchor.start() + 1:]
        file.write_text(s, encoding="utf-8")


def write_files(base: str) -> None:
    today = date.today().isoformat()
    urls = "".join(
        f"  <url>\n    <loc>{base}{p['path']}</loc>\n    <lastmod>{today}</lastmod>\n"
        f'    <xhtml:link rel="alternate" hreflang="vi" href="{base}/"/>\n'
        f'    <xhtml:link rel="alternate" hreflang="en" href="{base}/en/"/>\n'
        f'    <xhtml:link rel="alternate" hreflang="x-default" href="{base}/"/>\n  </url>\n'
        for p in PAGES)
    (SITE / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" '
        'xmlns:xhtml="http://www.w3.org/1999/xhtml">\n' + urls + "</urlset>\n", encoding="utf-8")
    (SITE / "robots.txt").write_text(
        f"User-agent: *\nAllow: /\n\nSitemap: {base}/sitemap.xml\n", encoding="utf-8")
    (SITE / "llms.txt").write_text(f"""# Kapybara Git

> Kapybara Git is a terminal app (Git TUI) written in Rust for managing many Git repositories at once: it syncs every remote, previews and then merges branches into `dev` or a target branch you pick, and shows branches, a Git graph, history, diffs, stashes and tags without leaving the terminal. It is a lazygit alternative for multi-repo work. Version {VERSION}, MIT licensed. Made by Konex Forge.

Key facts:

- Commands: `kapygit` (the interactive interface), `kapygit ai <command>` (runs without a terminal and prints JSON), `kapygit mcp` (the same commands as MCP tools; `kapygit mcp install <client>` sets it up for Claude Code, Codex, Cursor, VS Code, Gemini CLI and others).
- Install: `npm install -g kapygit` (or `npx kapygit`; npm package: {NPM}), or download a binary for Linux (x86_64, ARM64) or Windows x86_64 from GitHub Releases ({REPO}/releases). Or build from source: `cargo install --locked --git {REPO} kapygit`.
- Updates: `kapygit update` checks for a new version and installs it after a yes (npm copies through npm, release binaries with a SHA-256 check); the TUI looks once a day and never installs by itself.
- Requirements: Git 2.38.2 or later; an ANSI/UTF-8 terminal of at least 74 x 24 characters; Rust 1.89 or later (edition 2024) to build.
- Platforms: Linux (x86_64, ARM64) and Windows x86_64.
- Safety: sync only fetches with `--prune` and fast-forwards; it never resets, rebases or force-pushes. Every write (merge, push, commit, stash) has a preview and needs confirmation, also when it comes through `kapygit ai` or MCP. `main`, `master` and protected branches are never a merge source or target.
- Interface languages: Vietnamese and English.

## Compared with lazygit

[lazygit]({LAZYGIT}) is a popular open source Git TUI written in Go. It works inside one repository at a time and is very complete there (line staging, interactive rebase, custom commands). Kapybara Git starts from a list of many repositories instead:

- Scope: Kapybara Git keeps a workspace of many repositories (groups, notes, filters, `--scan`); lazygit opens one repository at a time.
- Batch operations: Kapybara Git runs Sync, Pull all and Merge all across repositories, with a preview and a `git merge-tree` conflict forecast; lazygit has no multi-repo batch operations.
- Protected branches: in Kapybara Git, `main`, `master` and branches you choose are never a merge source or target.
- AI agents: Kapybara Git has `kapygit ai` (JSON) and `kapygit mcp` (MCP server); lazygit has no built-in equivalent.
- Inside one repository lazygit has the more complete interactive rebase; Kapybara Git's rebase and squash accept linear history only. Both run plain Git, so they can be used together on the same repositories.
- lazygit is Jesse Duffield's project and is not affiliated with Kapybara Git.

## Website

- [Kapybara Git (English)]({base}/en/): features, Merge all, screenshots, performance figures, safety model, AI agent commands, comparison with lazygit, install steps and FAQ.
- [Kapybara Git (Tiếng Việt)]({base}/): the same page in Vietnamese.
- [Konex Forge]({KONEX}): the maker of Kapybara Git.

## Documentation

- [README (English)]({REPO}/blob/main/README.en.md): overview, install and command-line options.
- [Usage guide]({REPO}/blob/main/docs/usage.md): every screen, key and flow.
- [AI agents and MCP]({REPO}/blob/main/docs/ai.md): `kapygit ai` and `kapygit mcp`.
- [Performance]({REPO}/blob/main/docs/performance.md): response targets and measurements.
- [Changelog]({REPO}/blob/main/CHANGELOG.md)

## Optional

- [Keybindings]({REPO}/blob/main/docs/keybindings.md)
- [Architecture]({REPO}/blob/main/docs/architecture.md)
- [Security policy]({REPO}/blob/main/SECURITY.md)
""", encoding="utf-8")


def main() -> int:
    if len(sys.argv) != 2 or not HOST_RE.match(sys.argv[1].lower()):
        print("cách dùng: set-site-domain.py <tên-miền>, ví dụ kapybara.konexforge.com", file=sys.stderr)
        return 2
    base = "https://" + sys.argv[1].lower()
    write_pages(base)
    write_files(base)
    print(f"đã gắn {base}: 2 trang, sitemap.xml, robots.txt, llms.txt")
    return 0


if __name__ == "__main__":
    sys.exit(main())
