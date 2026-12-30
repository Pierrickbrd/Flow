#!/usr/bin/env python3
"""Refuses the word Latin1 anywhere in the client.

Every literal in this client is `u"…"_s`, UTF-16, which carries a title in any script, so
the rule has no exceptions. What is passed is not looked at: an argument has an unbounded
number of shapes, the name `Latin1` (or `_L1`) has one. A string read as Latin-1 turns `é`
into `Ã©`, a valid string that is simply the wrong one, which no run-time test catches.

    tools/bytes_stay_utf8.py

**It refuses to see nothing.** A folder that is missing or holds no source file is a broken
guard, not a clean client. Exits non-zero, listing every place with its line.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOOKED_AT = [
    ROOT / "desktop" / "src",
    ROOT / "desktop" / "qml",
]
SUFFIXES = {".h", ".cpp", ".qml"}

# The whole identifier, not the word: there is no word boundary between the Q and the L of
# QLatin1String, so a pattern anchored with \b matches QStringConverter::Latin1 and sails
# straight past QLatin1String("é") — which is the case that matters most.
#
# `_L1` too, and it has to be spelled out: there is no "Latin1" inside it, so the pattern
# above sails straight past `u"é"_L1`. That door used to be closed by a deleted operator in
# Ascii.h; the file is gone, and this line is what stands in its place.
ANY = re.compile(r"\w*Latin1\w*|(?<![\w])_L1\b")


def files_to_read():
    """Every source file the rule covers, in a stable order."""
    for place in LOOKED_AT:
        if not place.is_dir():
            continue
        for path in sorted(place.rglob("*")):
            if path.suffix in SUFFIXES:
                yield path


def asks_for_latin1(path):
    """Every place in one file that names Latin-1."""
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        for hit in ANY.finditer(line):
            yield number, hit.group(0), line.strip()


def holds_source(place):
    """Whether the folder is there and holds at least one file the rule reads."""
    return place.is_dir() and any(p.suffix in SUFFIXES for p in place.rglob("*"))


def main() -> int:
    for place in LOOKED_AT:
        if not holds_source(place):
            print(f"✗ {place.relative_to(ROOT)} is missing or holds no source file: this guard is broken, "
                  "not the client.")
            return 1
    found = [
        (path.relative_to(ROOT), number, word, line)
        for path in files_to_read()
        for number, word, line in asks_for_latin1(path)
    ]

    for path, number, word, line in found:
        print(f"✗ {path}:{number} — {word}\n    {line}")

    if found:
        print(f"\n{len(found)} place(s) asking for Latin-1. Every literal here is u\"…\"_s,"
              "\nwhich carries any script; toUtf8 for bytes that have to leave.")
        return 1

    print("Latin-1 appears nowhere in the client.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
