"""Check the English entry points and the matching Japanese guides."""
from collections import Counter
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
GUIDE = ROOT / "docs/guide"


def examples(text):
    # Paths, sample text, comments and placeholder names vary by language.
    commands = Counter()
    for line in re.findall(r"^kakikake .+$", text, re.MULTILINE):
        command = re.sub(r"^kakikake (?:--vault \S+ )?", "", line).split()[0]
        flags = tuple(re.findall(r"--[a-z-]+", line.partition("#")[0]))
        commands[command, flags] += 1
    return commands


class GuideTests(unittest.TestCase):
    def test_language_links(self):
        pages = {ROOT / "README.md", ROOT / "tasks/README.md",
                 ROOT / "probes/windows_recovery/README.md",
                 ROOT / "docs/development/build.md", ROOT / "docs/development/release-validation.md"}
        pages.update((ROOT / "docs").rglob("README.md"))
        pages.update(p for p in GUIDE.glob("*.md") if not p.stem.endswith("-ja"))
        for page in sorted(pages):
            with self.subTest(page=page.name, folder=page.parent.name):
                alt = page.with_name(page.stem + "-ja.md")
                self.assertIn(f"[日本語](./{alt.name})", page.read_text(encoding="utf-8"))
                self.assertIn(f"[English](./{page.name})", alt.read_text(encoding="utf-8"))

    def test_guide_commands_and_options_match(self):
        for page in GUIDE.glob("*-ja.md"):
            with self.subTest(page=page.name):
                english = page.with_name(page.stem.removesuffix("-ja") + ".md")
                self.assertEqual(examples(english.read_text(encoding="utf-8")),
                                 examples(page.read_text(encoding="utf-8")))
