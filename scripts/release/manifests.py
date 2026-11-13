#!/usr/bin/env python3
"""Writes a Homebrew formula (kapygit.rb) and a Scoop manifest (kapygit.json) for one release.

Usage: manifests.py <version> <download base URL> <dist directory>

The dist directory holds the release archives and SHA256SUMS.txt, as the release workflow
leaves them. Both files are attached to the release. To publish them, copy kapygit.rb into a
Homebrew tap (`brew install <owner>/<tap>/kapygit`) and kapygit.json into a Scoop bucket.
"""
import json
import os
import sys

version, base, dist = sys.argv[1], sys.argv[2].rstrip("/"), sys.argv[3]
sums = {}
for line in open(os.path.join(dist, "SHA256SUMS.txt")):
    digest, name = line.split(maxsplit=1)
    sums[name.strip().lstrip("*")] = digest


def archive(target, extension):
    name = "kapygit-%s-%s.%s" % (version, target, extension)
    if name not in sums:
        sys.exit("missing %s in SHA256SUMS.txt" % name)
    return "%s/%s" % (base, name), sums[name], "kapygit-%s-%s" % (version, target)


def brew_block(target):
    url, digest, _ = archive(target, "tar.gz")
    return '      url "%s"\n      sha256 "%s"' % (url, digest)


formula = '''class Kapygit < Formula
  desc "Terminal dashboard for many Git repositories"
  homepage "https://github.com/cmm-cmm/kapybara-git"
  version "%(version)s"
  license "MIT"

  on_macos do
    on_arm do
%(mac_arm)s
    end
    on_intel do
%(mac_intel)s
    end
  end

  on_linux do
    on_arm do
%(linux_arm)s
    end
    on_intel do
%(linux_intel)s
    end
  end

  depends_on "git"

  def install
    bin.install "kapygit"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/kapygit --version")
  end
end
''' % {
    "version": version,
    "mac_arm": brew_block("aarch64-apple-darwin"),
    "mac_intel": brew_block("x86_64-apple-darwin"),
    "linux_arm": brew_block("aarch64-unknown-linux-gnu"),
    "linux_intel": brew_block("x86_64-unknown-linux-gnu"),
}
open(os.path.join(dist, "kapygit.rb"), "w").write(formula)

url, digest, folder = archive("x86_64-pc-windows-msvc", "zip")
manifest = {
    "version": version,
    "description": "Terminal dashboard for many Git repositories",
    "homepage": "https://github.com/cmm-cmm/KapybaraGit",
    "license": "MIT",
    "depends": "git",
    "architecture": {"64bit": {"url": url, "hash": digest, "extract_dir": folder}},
    "bin": "kapygit.exe",
}
open(os.path.join(dist, "kapygit.json"), "w").write(json.dumps(manifest, indent=2) + "\n")
print("wrote kapygit.rb and kapygit.json for", version)
