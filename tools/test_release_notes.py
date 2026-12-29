# Tests for release_notes.py assembly logic.

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from release_notes import build_release_notes


class BuildReleaseNotesTests(unittest.TestCase):
    def test_combines_all_sections(self) -> None:
        changelog = (
            "## [Unreleased]\n\n- pending\n\n"
            "## [0.2.0] - 2026-01-01\n\n- Fixed bug\n\n"
            "## [0.1.0] - 2025-12-01\n\n- Initial\n"
        )
        generated = (
            "## What's Changed\n"
            "* PR one by @alice\n\n"
            "## New Contributors\n"
            "* @alice made their first contribution\n\n"
            "**Full Changelog**: https://example.com/compare/v0.1.0...v0.2.0\n"
        )
        verification = "## Verification\n\nChecksum note."
        out = build_release_notes("0.2.0", changelog, generated, verification)
        self.assertIn("## What's Changed\n\n- Fixed bug", out)
        self.assertIn("## Merged PRs\n\n* PR one by @alice", out)
        self.assertIn("**Full Changelog**: https://example.com/compare/v0.1.0...v0.2.0", out)
        self.assertIn("## Verification\n\nChecksum note.", out)
        self.assertIn("## New Contributors\n\n* @alice made their first contribution", out)
        self.assertNotIn("- Initial", out)

    def test_missing_changelog_section_and_no_verification(self) -> None:
        out = build_release_notes("9.9.9", "## [0.1.0]\n\n- Old\n", "## What's Changed\n* Fix\n")
        self.assertEqual(out, "## Merged PRs\n\n* Fix\n")


if __name__ == "__main__":
    unittest.main()
