import contextlib
import io
import itertools
import re
import socket
import struct
import tempfile
import threading
import unittest
import wave
from pathlib import Path
from unittest import mock

import play_report


class Player:
    """Answers what a playing file would, and can refuse to move."""

    def __init__(self, plays=True, moves=True, duration="10"):
        self.plays, self.moves = plays, moves
        self.values = {"time-pos": "1" if plays else None, "duration": duration,
                       "video-format": "h264", "audio-codec-name": "aac",
                       "track-list/count": "2", "track-list/0/type": "video", "video-params/w": "1920",
                       "track-list/1/type": "sub", "track-list/1/codec": "subrip",
                       "hwdec-current": "nvdec-copy", "seeking": "no"}

    def command(self, *words):
        if words[0] == "seek" and self.moves:
            self.values["time-pos"] = str(words[1])

    def get(self, name):
        return self.values.get(name)


class Report(unittest.TestCase):
    def probe(self, player):
        return play_report.probe("/films/a.mkv", player, patience=0.1)

    def test_a_file_that_plays_and_jumps_has_no_problem(self):
        row = self.probe(Player())
        self.assertEqual(("", "h264", "aac", "subrip", "nvdec-copy"),
                         (row["problem"], row["video"], row["audio"], row["subtitles"], row["decoder"]))

    def test_a_file_that_never_advances_is_said(self):
        self.assertEqual("does not play", self.probe(Player(plays=False))["problem"])

    def test_a_jump_that_goes_nowhere_is_said(self):
        self.assertEqual("jump to the middle fails", self.probe(Player(moves=False))["problem"])

    def test_sound_without_a_picture_is_said(self):
        player = Player()
        del player.values["video-params/w"]
        self.assertEqual("no picture", self.probe(player)["problem"])

    def test_reaching_the_end_is_not_reaching_the_middle(self):
        player = Player(moves=False)
        player.values["eof-reached"] = "yes"
        self.assertEqual("jump to the middle fails", self.probe(player)["problem"])

    def test_without_a_duration_the_jumps_are_not_claimed(self):
        self.assertEqual("no duration, jumps not tried", self.probe(Player(duration=None))["problem"])

    def test_a_folder_gives_its_videos_only(self):
        with tempfile.TemporaryDirectory() as folder:
            for name in ("b.MKV", "a.mp4", "notes.txt"):
                (Path(folder) / name).touch()
            self.assertEqual(["a.mp4", "b.MKV"], [p.name for p in play_report.files([folder])])

    def test_the_three_lists_of_extensions_are_the_same(self):
        # A file the server lists and the application passes over, or the reverse, says nothing.
        root = Path(play_report.__file__).parent.parent
        server = (root / "server/src/library.rs").read_text(encoding="utf-8")
        server = server.split("const EXTENSIONS", 1)[1].split("];", 1)[0]
        desktop = (root / "desktop/src/player.cpp").read_text(encoding="utf-8")
        self.assertEqual(play_report.VIDEO, {f".{e}" for e in re.findall(r'"(\w+)"', server)})
        self.assertEqual(play_report.VIDEO, set(re.findall(r'u"\*(\.\w+)"_s', desktop)))

    def test_a_bar_in_a_name_does_not_break_the_table(self):
        row = dict.fromkeys(["video", "audio", "subtitles", "decoder", "problem"], "")
        self.assertIn("| a/b |", play_report.table([{"file": "a|b", **row}]))

    def test_asked_for_nothing_it_says_how_to_ask(self):
        with contextlib.redirect_stderr(io.StringIO()) as said:
            self.assertEqual(2, play_report.main([]))
        self.assertIn("play_report.py", said.getvalue())


class Refusals(unittest.TestCase):
    def test_a_refused_option_or_start_stops_before_anything_is_probed(self):
        for failing, said in (("mpv_set_option_string", "refuses"), ("mpv_initialize", "cannot start")):
            library = mock.MagicMock()
            for name in ("mpv_set_option_string", "mpv_initialize"):
                getattr(library, name).return_value = -1 if name == failing else 0
            library.mpv_create.return_value = 1
            with mock.patch("ctypes.CDLL", return_value=library), \
                    self.assertRaisesRegex(RuntimeError, said):
                play_report.Mpv()


class RealMpv(unittest.TestCase):
    def setUp(self):
        try:
            self.player = play_report.Mpv()
        except OSError:
            self.skipTest("libmpv is not installed")
        self.addCleanup(self.player.close)

    def test_libmpv_answers_for_a_picture_it_draws_itself(self):
        row = play_report.probe("av://lavfi:testsrc=duration=30", self.player)
        self.assertEqual("wrapped_avframe", row["video"])

    def test_asked_for_a_file_it_reports_it_and_answers_with_zero(self):
        with tempfile.TemporaryDirectory() as folder:
            film = Path(folder) / "silence.wav"
            with wave.open(str(film), "wb") as out:
                out.setnchannels(1)
                out.setsampwidth(1)
                out.setframerate(8000)
                out.writeframes(bytes([128]) * 8000 * 6)
            said = io.StringIO()
            with contextlib.redirect_stdout(said):
                code = play_report.main([str(film)])
        self.assertEqual(0, code)
        self.assertIn("| silence.wav |", said.getvalue())

    def test_a_list_of_links_dressed_as_a_film_is_not_followed(self):
        with tempfile.TemporaryDirectory() as folder:
            sound = Path(folder) / "sound.wav"
            with wave.open(str(sound), "wb") as out:
                out.setnchannels(1)
                out.setsampwidth(1)
                out.setframerate(8000)
                out.writeframes(bytes(8000 * 5))
            dressed = Path(folder) / "list.mkv"
            dressed.write_text(f"#EXTM3U\n{sound}\n")
            row = play_report.probe(dressed, self.player, patience=2)
        self.assertEqual("does not play", row["problem"])

    def test_a_network_description_dressed_as_a_film_is_not_listened_to(self):
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as free:
            free.bind(("127.0.0.1", 0))
            port = free.getsockname()[1] & ~1  # RTP takes an even port
        over = threading.Event()

        def send():
            # 20 ms of silence at a time, as a telephone does.
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as out:
                for sequence in itertools.count():
                    header = struct.pack("!BBHII", 0x80, 0, sequence & 0xFFFF, sequence * 160, 1)
                    out.sendto(header + b"\xff" * 160, ("127.0.0.1", port))
                    if over.wait(0.02):
                        return

        with tempfile.TemporaryDirectory() as folder:
            dressed = Path(folder) / "call.mkv"
            dressed.write_text("v=0\no=- 0 0 IN IP4 127.0.0.1\ns=x\nc=IN IP4 127.0.0.1\n"
                               f"t=0 0\nm=audio {port} RTP/AVP 0\n")
            sender = threading.Thread(target=send)
            sender.start()
            try:
                row = play_report.probe(dressed, self.player, patience=3)
            finally:
                over.set()
                sender.join()
        self.assertEqual("does not play", row["problem"])


if __name__ == "__main__":
    unittest.main()
