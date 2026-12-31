"""The guards, run as functions so that coverage sees them, and against what they must refuse."""

import pathlib
import tempfile
import unittest
from unittest import mock

import bytes_stay_utf8
import nothing_talks_to_the_console as console


def tree(test, files):
    scratch = tempfile.TemporaryDirectory()
    test.addCleanup(scratch.cleanup)
    folder = pathlib.Path(scratch.name)
    for name, text in files.items():
        (folder / name).parent.mkdir(parents=True, exist_ok=True)
        (folder / name).write_text(text, encoding="utf-8")
    return folder


class TalksToTheConsole(unittest.TestCase):
    def blocks(self, files):
        root = tree(self, files)
        return [console.Block(b.name, root / b.where.relative_to(console.ROOT), b.suffixes,
                              b.speaks, b.spared) for b in console.BLOCKS]

    def run_over(self, files):
        blocks = self.blocks(files)
        with mock.patch.object(console, "BLOCKS", blocks), \
                mock.patch.object(console, "ROOT", blocks[0].where.parent.parent):
            return console.main()

    QUIET = {"desktop/qml/a.qml": "Item {}", "desktop/src/main.cpp": "int main() {}",
             "server/src/main.rs": 'println!("said");'}

    def test_the_tree_as_it_is_passes(self):
        self.assertEqual(console.main(), 0)

    def test_what_the_command_line_says_is_spared(self):
        self.assertEqual(self.run_over(self.QUIET), 0)

    def test_a_debugging_line_is_refused_in_each_block(self):
        for name, line in (("desktop/qml/a.qml", "console.log(1)"),
                           ("desktop/src/a.cpp", "qDebug() << 1;"),
                           ("server/src/api.rs", "dbg!(1);")):
            self.assertEqual(self.run_over({**self.QUIET, name: line}), 1, name)

    def test_a_block_with_no_file_says_the_guard_is_broken(self):
        self.assertEqual(self.run_over({"server/src/main.rs": ""}), 2)


class RefusesLatin1(unittest.TestCase):
    def run_over(self, text):
        root = tree(self, {"desktop/src/a.cpp": text, "desktop/qml/a.qml": "Item {}"})
        places = [root / "desktop" / "src", root / "desktop" / "qml"]
        with mock.patch.object(bytes_stay_utf8, "LOOKED_AT", places), \
                mock.patch.object(bytes_stay_utf8, "ROOT", root):
            return bytes_stay_utf8.main()

    def test_the_tree_as_it_is_passes(self):
        self.assertEqual(bytes_stay_utf8.main(), 0)

    def test_both_spellings_are_refused(self):
        self.assertEqual(self.run_over('auto a = QLatin1String("x");'), 1)
        self.assertEqual(self.run_over('auto a = u"x"_L1;'), 1)

    def test_a_missing_folder_says_the_guard_is_broken(self):
        with mock.patch.object(bytes_stay_utf8, "LOOKED_AT", [bytes_stay_utf8.ROOT / "nowhere"]):
            self.assertEqual(bytes_stay_utf8.main(), 1)


if __name__ == "__main__":
    unittest.main()
