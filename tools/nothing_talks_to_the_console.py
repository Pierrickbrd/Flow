#!/usr/bin/env python3
"""Refuses a debugging line left in any block.

A debugging line is written to be read once and deleted the same minute; committed, it is
printed into the terminal of whoever runs the program. What is refused:

    qml       anything on console
    desktop   qDebug, qInfo, qCDebug, std::cout/cerr/clog, printf, fprintf, puts, outside main.cpp
    server    dbg!, print!/println!/eprint!/eprintln!, io::stdout()/stderr(), outside main.rs

`qWarning` and `qCritical` stay: diagnostics the program means to emit.

**It refuses to see nothing.** Each block must yield files: a path that stopped matching would
otherwise pass in silence and go on passing.

    tools/nothing_talks_to_the_console.py

Exits non-zero, listing every place with its line.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class Block:
    """One block, the files it is read from, and what it may not say."""

    def __init__(self, name: str, where: Path, suffixes: tuple[str, ...], speaks: re.Pattern,
                 spared: tuple[str, ...] = ()):
        """`spared` are paths relative to `where`, not file names: a second `main.rs` deeper
        down is not the command line."""
        self.name = name
        self.where = where
        self.suffixes = suffixes
        self.speaks = speaks
        self.spared = spared

    def files(self) -> list[Path]:
        found = [f for s in self.suffixes for f in self.where.rglob(f"*{s}")]
        return sorted(f for f in found if f.relative_to(self.where).as_posix() not in self.spared)


BLOCKS = [
    # The object and not one of its methods: `log`, `warn`, `debug`, `trace` and whatever Qt
    # adds next are the same mistake, and listing them by name lets the next one through.
    Block("qml", ROOT / "desktop" / "qml", (".qml",), re.compile(r"\bconsole\s*\.")),
    # `qWarning` and `qCritical` are not here, as the docstring says; the C and C++ streams are,
    # because `std::cout << x` is the same line as `qDebug() << x` to whoever runs the program.
    Block("desktop", ROOT / "desktop" / "src", (".cpp", ".h"),
          re.compile(r"\bq(?:C?Debug|Info)\s*\(|\bstd::c(?:out|err|log)\b|\b(?:f?printf|puts)\s*\("),
          spared=("main.cpp",)),
    # `main.rs` is a command-line program: it says its version, its usage, where it listens.
    Block("server", ROOT / "server" / "src", (".rs",),
          re.compile(r"\bdbg!|\be?print(?:ln)?!|\bio::std(?:out|err)\s*\("),
          spared=("main.rs",)),
]


def said(block: Block) -> list[tuple[Path, int, str]]:
    found: list[tuple[Path, int, str]] = []
    for file in block.files():
        for number, line in enumerate(file.read_text(encoding="utf-8").splitlines(), 1):
            if block.speaks.search(line):
                found.append((file, number, line.strip()))
    return found


def main() -> int:
    # Spared files count: a block whose only file is spared is still being read.
    blind = [b.name for b in BLOCKS if not any(f for s in b.suffixes for f in b.where.rglob(f"*{s}"))]
    if blind:
        print(
            "✗ this guard is broken, not the client: it read no file at all for "
            f"{', '.join(blind)}. Something moved, and a guard that sees nothing passes "
            "everything.",
            file=sys.stderr,
        )
        return 2

    spoke: list[tuple[Path, int, str]] = []
    read = 0
    for block in BLOCKS:
        read += len(block.files())
        spoke += said(block)

    if not spoke:
        print(f"✓ {read} file(s) across three blocks — none of them talks to the console")
        return 0

    for file, number, line in spoke:
        print(f"✗ {file.relative_to(ROOT)}:{number} — {line}", file=sys.stderr)
    print(
        f"\n{len(spoke)} debugging line(s). One of these reached the terminal of somebody "
        "running the application, where it read as something the program had to say.",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
