#!/usr/bin/env python3
"""Helpers for the release workflow (.github/workflows/release.yml). Standard library only.

    release.py version                 print the [workspace.package] version of Cargo.toml
    release.py notes <version> [out]   write the release notes: the CHANGELOG section of
                                       <version> and how to install; fails when the
                                       section is missing, so a release always has notes
    release.py check-tag <tag>         fail unless <tag> is v<Cargo.toml version>

A version is new when the tag v<version> does not exist on origin yet; the workflow looks
that up with `git ls-remote`.
"""
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
SEMVER = re.compile(r"^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$")
INSTALL = (
    "Binaries for Linux (x86_64, ARM64) and Windows x86_64 are attached below, with "
    "kapygit.rb (Homebrew on Linux) and kapygit.json (Scoop). Also on npm: "
    "`npm install -g kapygit`."
)


def version(root=ROOT):
    with open(root / "Cargo.toml", "rb") as file:
        value = tomllib.load(file)["workspace"]["package"]["version"]
    if not SEMVER.match(value):
        raise SystemExit(f"release: version {value!r} in Cargo.toml is not semver")
    return value


def section(changelog, wanted):
    """The body of `## <wanted>` (a heading may go on with ` · <date>`), without the heading."""
    lines, body, inside = changelog.splitlines(), [], False
    for line in lines:
        if line.startswith("## "):
            if inside:
                break
            inside = line[3:].split(" · ")[0].strip() == wanted
            continue
        if inside:
            body.append(line)
    text = "\n".join(body).strip()
    if not inside and not text:
        raise SystemExit(f"release: CHANGELOG.md has no section `## {wanted}`")
    if not text:
        raise SystemExit(f"release: the CHANGELOG.md section `## {wanted}` is empty")
    return text


def notes(wanted, root=ROOT):
    changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    return f"{section(changelog, wanted)}\n\n{INSTALL}\n"


def main(argv):
    if argv[:1] == ["version"] and len(argv) == 1:
        print(version())
    elif argv[:1] == ["notes"] and len(argv) in (2, 3):
        text = notes(argv[1])
        if len(argv) == 3:
            Path(argv[2]).write_text(text, encoding="utf-8")
        else:
            sys.stdout.write(text)
    elif argv[:1] == ["check-tag"] and len(argv) == 2:
        expected = f"v{version()}"
        if argv[1] != expected:
            raise SystemExit(f"release: tag {argv[1]} does not match Cargo.toml ({expected})")
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
