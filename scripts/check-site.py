#!/usr/bin/env python3
"""Check the static site in site/ before publishing.

Standard library only. Run from the repository root:

    python3 scripts/check-site.py

Checks every HTML page for: a lang attribute, a title and description,
local links and images that exist, alt text on every image, width and
height on every image, and that the Vietnamese and English pages have
the same sections and images.
"""

from __future__ import annotations

import json
import re
import sys
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit

SITE = Path(__file__).resolve().parent.parent / "site"
PAGES = {"vi": SITE / "index.html", "en": SITE / "en" / "index.html"}
MAX_IMAGE_BYTES = 400 * 1024


class Page(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.lang = ""
        self.title = ""
        self.description = ""
        self.ids: list[str] = []
        self.sections: list[str] = []
        self.links: list[str] = []
        self.images: list[dict[str, str | None]] = []
        self._in_title = False
        self.canonical = ""
        self.jsonld: list[str] = []
        self._in_jsonld = False

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        a = dict(attrs)
        if tag == "html":
            self.lang = a.get("lang") or ""
        if tag == "title":
            self._in_title = True
        if tag == "meta" and a.get("name") == "description":
            self.description = a.get("content") or ""
        if a.get("id"):
            self.ids.append(a["id"] or "")
        if tag == "section":
            self.sections.append(a.get("id") or "")
        if tag in ("a", "link") and a.get("href"):
            self.links.append(a["href"] or "")
        if tag == "img":
            self.images.append(a)
            self.links.append(a.get("src") or "")
        if tag == "meta" and (a.get("property") == "og:image" or a.get("name") == "twitter:image"):
            self.links.append(a.get("content") or "")
        if tag == "link" and a.get("rel") == "canonical":
            self.canonical = a.get("href") or ""
        if tag == "script" and a.get("type") == "application/ld+json":
            self._in_jsonld = True
            self.jsonld.append("")

    def handle_endtag(self, tag: str) -> None:
        if tag == "title":
            self._in_title = False
        if tag == "script":
            self._in_jsonld = False

    def handle_data(self, data: str) -> None:
        if self._in_title:
            self.title += data
        if self._in_jsonld:
            self.jsonld[-1] += data


def main() -> int:
    errors: list[str] = []
    parsed: dict[str, Page] = {}
    hosts: set[str] = set()
    for lang, path in PAGES.items():
        if not path.is_file():
            errors.append(f"missing page {path.relative_to(SITE)}")
            continue
        page = Page()
        raw = path.read_text(encoding="utf-8")
        page.feed(raw)
        parsed[lang] = page
        rel = path.relative_to(SITE)
        if page.lang != lang:
            errors.append(f"{rel}: lang is {page.lang!r}, expected {lang!r}")
        if not page.title.strip():
            errors.append(f"{rel}: empty <title>")
        if not page.description.strip():
            errors.append(f"{rel}: no meta description")
        if len(page.description) > 160:
            errors.append(f"{rel}: meta description is {len(page.description)} characters (keep it within 160)")
        if page.canonical:
            hosts.add(urlsplit(page.canonical).netloc)
            if not page.canonical.startswith("https://"):
                errors.append(f"{rel}: canonical is not https: {page.canonical}")
        for block in page.jsonld:
            try:
                data = json.loads(block)
            except ValueError as e:
                errors.append(f"{rel}: JSON-LD does not parse: {e}")
                continue
            faq = [n for n in data.get("@graph", []) if n.get("@type") == "FAQPage"]
            shown = len(re.findall(r'<div class="qa">', raw))
            asked = len(faq[0]["mainEntity"]) if faq else 0
            if asked != shown:
                errors.append(f"{rel}: FAQ JSON-LD has {asked} questions, page shows {shown}")
        dupes = {i for i in page.ids if page.ids.count(i) > 1}
        if dupes:
            errors.append(f"{rel}: duplicate ids {sorted(dupes)}")
        for href in page.links:
            parts = urlsplit(href)
            if parts.scheme == "https" and parts.netloc in hosts:
                href = parts.path
                parts = urlsplit(href)
                if href.startswith("/"):
                    href = parts.path.lstrip("/") or "index.html"
                    target = (SITE / href).resolve()
                    target = target / "index.html" if target.is_dir() else target
                    if not target.is_file():
                        errors.append(f"{rel}: own-domain URL has no file: {parts.path}")
                    continue
            if parts.scheme in ("http", "https", "mailto"):
                if parts.scheme == "http":
                    errors.append(f"{rel}: insecure link {href}")
                continue
            if href.startswith("#"):
                if href[1:] not in page.ids:
                    errors.append(f"{rel}: anchor {href} has no target")
                continue
            target = (path.parent / parts.path).resolve()
            if target.is_dir():
                target = target / "index.html"
            if not target.is_file():
                errors.append(f"{rel}: broken local link {href}")
            elif SITE not in target.parents:
                errors.append(f"{rel}: link leaves site/: {href}")
        for img in page.images:
            src = img.get("src") or "?"
            if img.get("alt") is None:
                errors.append(f"{rel}: image {src} has no alt attribute")
            if not img.get("width") or not img.get("height"):
                errors.append(f"{rel}: image {src} has no width/height")

    if len(parsed) == 2:
        vi, en = parsed["vi"], parsed["en"]
        if len(vi.sections) != len(en.sections):
            errors.append(f"section count differs: vi {len(vi.sections)}, en {len(en.sections)}")
        vi_imgs = [Path(str(i.get("src"))).name for i in vi.images]
        en_imgs = [Path(str(i.get("src"))).name for i in en.images]
        only = set(vi_imgs) ^ set(en_imgs)
        if len(vi_imgs) != len(en_imgs) or only - {"workspace-vi.webp", "workspace-en.webp"}:
            errors.append(f"images differ between pages: {sorted(only)}")

    if len(hosts) > 1:
        errors.append(f"pages use different canonical hosts: {sorted(hosts)}")
    for name in ("sitemap.xml", "robots.txt", "llms.txt"):
        f = SITE / name
        if hosts and not f.is_file():
            errors.append(f"missing {name} (run scripts/set-site-domain.py)")
        elif f.is_file() and hosts and not all(h in f.read_text(encoding="utf-8") for h in hosts):
            errors.append(f"{name} does not use the canonical host")

    for f in sorted((SITE / "assets" / "img").iterdir()):
        if f.stat().st_size > MAX_IMAGE_BYTES:
            errors.append(f"image too large ({f.stat().st_size // 1024} KB): {f.relative_to(SITE)}")

    total = sum(f.stat().st_size for f in SITE.rglob("*") if f.is_file())
    for e in errors:
        print(f"error: {e}")
    pages = len(parsed)
    links = sum(len(p.links) for p in parsed.values())
    images = sum(len(p.images) for p in parsed.values())
    print(f"{pages} pages, {links} links and sources, {images} images, site size {total / 1024:.0f} KB")
    print("site check: " + ("FAILED" if errors else "ok"))
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
