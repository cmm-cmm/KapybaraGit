"""Tests for release.py: python3 -m unittest discover -s scripts/release"""
import tempfile
import unittest
from pathlib import Path

import release

CHANGELOG = """# Changelog

Intro.

## 2.2.0 · 2026-12-14

- New things.
  - Nested.

## 2.1.1 · 2026-12-13

- Fix.

## 2.0.0-alpha.4

- Old.
"""


class Section(unittest.TestCase):
    def test_takes_the_body_of_the_matching_heading_only(self):
        self.assertEqual(release.section(CHANGELOG, "2.2.0"), "- New things.\n  - Nested.")
        self.assertEqual(release.section(CHANGELOG, "2.1.1"), "- Fix.")
        self.assertEqual(release.section(CHANGELOG, "2.0.0-alpha.4"), "- Old.")

    def test_a_missing_or_empty_section_stops_the_release(self):
        with self.assertRaises(SystemExit):
            release.section(CHANGELOG, "2.3.0")
        with self.assertRaises(SystemExit):
            release.section("## 2.3.0\n\n## 2.2.0\n- x\n", "2.3.0")
        with self.assertRaises(SystemExit):
            release.section(CHANGELOG, "2.2")


class Repository(unittest.TestCase):
    def test_version_and_notes_come_from_the_repository_files(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "2.2.0"\n')
            (root / "CHANGELOG.md").write_text(CHANGELOG)
            self.assertEqual(release.version(root), "2.2.0")
            text = release.notes("2.2.0", root)
            self.assertTrue(text.startswith("- New things."))
            self.assertIn("npm install -g kapygit", text)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "2.2"\n')
            with self.assertRaises(SystemExit):
                release.version(root)

    def test_this_repository_has_notes_for_its_version(self):
        notes = release.notes(release.version())
        self.assertTrue(notes.startswith("- "), notes[:80])
        self.assertIn("npm install -g kapygit", notes)


if __name__ == "__main__":
    unittest.main()
