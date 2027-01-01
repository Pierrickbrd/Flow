#!/usr/bin/env python3
"""What libmpv makes of each file: does it open, what decodes it, does it jump.

    tools/play_report.py <file or folder>...   > report.md

Nothing is shown and nothing is heard: the colours and the sound are judged in the window.
It asks the system's libmpv, not the one the application's package carries: what differs
between the two, Dolby Vision profile 5 for one, is judged in the application.

The exit code is 1 when a file failed, 2 when nothing was asked for.
"""
import ctypes
import ctypes.util
import os
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

VIDEO = {".avi", ".hevc", ".m2ts", ".m4v", ".mkv", ".mov", ".mp4", ".ts", ".webm", ".wmv"}
PATIENCE = 20  # seconds, for any one step: a 4K file over a slow disk takes several


class Mpv:
    """The few calls of libmpv the report needs, every property read as text."""

    def __init__(self):
        lib = ctypes.CDLL(ctypes.util.find_library("mpv") or "libmpv.so.2")
        lib.mpv_create.restype = ctypes.c_void_p
        lib.mpv_get_property_string.restype = ctypes.c_void_p
        lib.mpv_free.argtypes = [ctypes.c_void_p]
        self.lib = lib
        self.handle = ctypes.c_void_p(lib.mpv_create())
        # hwdec "auto-copy": the hardware decoder is used even with nowhere to draw.
        # The last four as in the application: a folder is probed file by file, and none of them
        # may run yt-dlp or send a request by being a list of links renamed to .mkv.
        for option, value in (("config", "no"), ("vo", "null"), ("ao", "null"),
                              ("hwdec", "auto-copy"), ("keep-open", "yes"), ("idle", "yes"),
                              ("load-scripts", "no"), ("ytdl", "no"), ("access-references", "no"),
                              ("demuxer-lavf-o", "protocol_whitelist=file")):
            # A refused option stops here: going on would probe without the protection.
            if lib.mpv_set_option_string(self.handle, option.encode(), value.encode()) < 0:
                raise RuntimeError(f"mpv refuses {option}={value}")
        if lib.mpv_initialize(self.handle) < 0:
            raise RuntimeError("mpv cannot start")

    def command(self, *words):
        array = (ctypes.c_char_p * (len(words) + 1))(*[os.fsencode(str(w)) for w in words], None)
        return self.lib.mpv_command(self.handle, array)

    def get(self, name):
        pointer = self.lib.mpv_get_property_string(self.handle, name.encode())
        if not pointer:
            return None
        try:
            return ctypes.string_at(pointer).decode(errors="replace")
        finally:
            self.lib.mpv_free(pointer)

    def close(self):
        self.lib.mpv_terminate_destroy(self.handle)


def wait(condition, patience=PATIENCE, pause=0.05):
    end = time.monotonic() + patience
    while time.monotonic() < end:
        if condition():
            return True
        time.sleep(pause)
    return False


def number(text):
    try:
        return float(text)
    except (TypeError, ValueError):
        return None


def reached(player, seconds, ended):
    """Whether playback is at `seconds`, or, when the end counts, at the end."""
    position = number(player.get("time-pos"))
    return ((position is not None and position >= seconds)
            or (ended and player.get("eof-reached") == "yes"))


def probe(path, player, patience=PATIENCE):
    """One row of the report. `problem` is empty when everything asked for happened."""
    # A name that is not UTF-8 must not cost the whole report.
    name = Path(path).name.encode(errors="replace").decode()
    row = {"file": name, "video": "", "audio": "", "subtitles": "",
           "decoder": "", "problem": ""}
    player.command("loadfile", path)

    if not wait(lambda: reached(player, 0.5, True), patience):
        row["problem"] = "does not play"
        return row
    row["video"] = player.get("video-format") or ""
    row["audio"] = player.get("audio-codec-name") or ""
    count = int(number(player.get("track-list/count")) or 0)
    # The sound alone moves the clock: a video track has to have given a picture.
    pictured = any(player.get(f"track-list/{i}/type") == "video"
                   and player.get(f"track-list/{i}/albumart") != "yes" for i in range(count))
    row["subtitles"] = " ".join(
        player.get(f"track-list/{i}/codec") or "?"
        for i in range(count) if player.get(f"track-list/{i}/type") == "sub")
    row["decoder"] = player.get("hwdec-current") or ""
    if pictured and not wait(lambda: player.get("video-params/w"), patience):
        row["problem"] = "no picture"
        return row

    row["problem"] = jumps(player, patience)
    return row


def jumps(player, patience):
    """What went wrong going to the middle then the end, or nothing."""
    duration = number(player.get("duration"))
    if not duration:
        return "no duration, jumps not tried"
    for where, target in (("middle", duration / 2), ("end", max(0.0, duration - 3))):
        player.command("seek", target, "absolute+exact")
        # A container's clock may not start at zero: a second of slack either way.
        if not wait(lambda target=target, ended=where == "end":
                    reached(player, target - 1, ended) and player.get("seeking") == "no", patience):
            return f"jump to the {where} fails"
    return ""


def files(arguments):
    found = []
    for argument in map(Path, arguments):
        if argument.is_dir():
            found += sorted(p for p in argument.rglob("*") if p.suffix.lower() in VIDEO)
        else:
            found.append(argument)
    return found


def table(rows):
    keys = ["file", "video", "audio", "subtitles", "decoder", "problem"]
    lines = [" | ".join(keys), " | ".join("---" for _ in keys)]
    lines += [" | ".join(row[key].replace("|", "/") for key in keys) for row in rows]
    return "".join(f"| {line} |\n" for line in lines)


def one(path):
    player = Mpv()
    try:
        return probe(path, player)
    finally:
        player.close()


def main(arguments):
    paths = files(arguments)
    if not paths:
        print(__doc__, file=sys.stderr)
        return 2
    # Four at a time: more, and the decoders compete until a slow one looks broken.
    with ThreadPoolExecutor(max_workers=4) as pool:
        rows = list(pool.map(one, paths))
    sys.stdout.write(table(rows))
    return 1 if any(row["problem"] for row in rows) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))  # pragma: no cover
