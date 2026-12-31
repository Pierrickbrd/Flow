import pathlib
import tempfile
import unittest

import release_notes


def repository(test, version, changelog, contract="1.0.0"):
    scratch = tempfile.TemporaryDirectory()
    test.addCleanup(scratch.cleanup)
    root = pathlib.Path(scratch.name)
    (root / "contract").mkdir()
    (root / "contract" / "openapi.yaml").write_text(
        f"openapi: 3.1.0\ninfo:\n  title: Flow API\n  version: {contract}\n", encoding="utf-8")
    (root / "VERSION").write_text(version, encoding="utf-8")
    (root / "CHANGELOG.md").write_text(changelog, encoding="utf-8")
    return root


class ReleaseNotes(unittest.TestCase):
    DATED = "## 1.0.0 — 2027-01-01\n\n- it plays\n\n## 0.1.0 — 2026-12-30\n- older\n"

    def test_the_section_of_the_version_is_what_is_printed(self):
        root = repository(self, "1.0.0\n", self.DATED)
        self.assertEqual(release_notes.main(["x", "v1.0.0"], root), "- it plays\n")

    def test_a_tag_that_disagrees_with_version_is_refused(self):
        root = repository(self, "1.0.0", self.DATED)
        with self.assertRaisesRegex(SystemExit, "does not match"):
            release_notes.main(["x", "v1.0.1"], root)

    def test_a_section_missing_empty_or_unreleased_is_refused(self):
        for changelog in ("", "## 1.0.0 — 2027-01-01\n", "## 1.0.0 — unreleased\n- x\n"):
            root = repository(self, "1.0.0", changelog)
            with self.assertRaisesRegex(SystemExit, "CHANGELOG"):
                release_notes.main(["x"], root)

    def test_a_contract_of_another_version_is_refused(self):
        for contract in ("0.1.0", ""):
            root = repository(self, "1.0.0", self.DATED, contract)
            with self.assertRaisesRegex(SystemExit, "openapi.yaml"):
                release_notes.main(["x"], root)

    def test_the_contract_as_it_is_says_the_version(self):
        self.assertEqual(release_notes.contract_version(), release_notes.version())

    def test_a_version_that_is_not_semver_is_refused(self):
        root = repository(self, "1.0", self.DATED)
        with self.assertRaisesRegex(SystemExit, "MAJOR.MINOR.PATCH"):
            release_notes.main(["x"], root)


if __name__ == "__main__":
    unittest.main()
