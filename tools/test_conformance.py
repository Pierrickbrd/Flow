import contextlib
import io
import json
import os
import unittest
from unittest import mock

try:
    import conformance
except ImportError:  # pyyaml and jsonschema: the contract job has them.
    conformance = None


@unittest.skipIf(conformance is None, "pyyaml or jsonschema is missing")
class Conformance(unittest.TestCase):
    def test_every_plain_get_of_the_contract_is_driven(self):
        contract = {"components": {}, "paths": {
            "/a": {"get": {"responses": {"200": {"content": {"application/json": {"schema": {}}}}}}},
            "/a/{id}": {"get": {}},
            "/b": {"post": {}},
            "/c": {"get": {"parameters": [{"name": "q", "in": "query", "required": True}]}}}}
        self.assertEqual([path for path, _ in conformance.checks(contract)], ["/a"])

    def test_without_a_url_it_says_how_to_be_run(self):
        with self.assertRaisesRegex(SystemExit, "usage"):
            conformance.main(["x"])

    def test_only_a_server_on_this_machine_is_asked(self):
        for url in ("http://127.0.0.1:8482", "http://localhost:1/", "http://[::1]:65535"):
            self.assertEqual(conformance.server(url), url.rstrip("/"))
        for url in ("http://example.org:8482", "https://127.0.0.1:8482", "file:///etc/passwd",
                    "http://127.0.0.1:8482@example.org", "http://127.0.0.1", "8482",
                    "http://127.0.0.1:8482/?x=", "http://127x0.0.1:8482"):
            with self.assertRaisesRegex(SystemExit, "this machine"):
                conformance.server(url)

    def driven(self, videos, environment, works=(), more=()):
        answers = {"/health": {"status": "ok", "version": "0.1.0"},
                   "/videos": {"videos": videos, "skipped": []},
                   "/works": {"works": list(works)},
                   "/works?q=o": {"works": [], "files": []},
                   "/home": {"featured": [], "resume": [], "next": [], "recent": []},
                   "/works/filters": {"genres": ["Drame"], "years": [2001]},
                   **dict(more)}

        def answer(url, **_):
            return io.BytesIO(json.dumps(answers[url.removeprefix("http://127.0.0.1:8482")]).encode())

        with mock.patch("urllib.request.urlopen", answer), \
                mock.patch.dict(os.environ, environment, clear=True), \
                contextlib.redirect_stdout(io.StringIO()) as printed:
            conformance.main(["conformance", "http://127.0.0.1:8482/"])
        return printed.getvalue()

    def test_a_server_without_media_may_list_nothing(self):
        self.assertIn("6 route(s)", self.driven([], {}))

    def test_a_server_given_media_must_list_something(self):
        media = {"FLOW_MEDIA": "/srv/films"}
        with self.assertRaisesRegex(SystemExit, "lists nothing"):
            self.driven([], media)
        video = {"id": "0123456789abcdef", "name": "A film", "folder": "", "size": 0}
        self.assertIn("6 route(s)", self.driven([video], media))

    def test_the_first_film_and_the_first_series_listed_are_asked_for_whole(self):
        common = {"id": "movie-7", "category": "films", "title": "Low Tide", "originalTitle": "",
                  "originalLanguage": "", "year": None, "poster": None, "genres": [], "runtime": 97}
        summary = {**common, "added": 1000, "seen": False}
        whole = {**common, "overview": "", "cast": [], "backdrop": None,
                 "logo": None, "imdbId": None, "seasons": [], "rating": 7.8, "endYear": None,
                 "creators": ["Ana"], "certification": None, "resume": None, "openSeason": None}
        state = {"video": "0123456789abcdef", "progress": {"position": 60, "duration": 600}, "seen": False}
        episode = {"number": 1, "title": "", "overview": "", "still": None, "runtime": None,
                   "airDate": None, **state}
        resume = {"video": state["video"], "season": 1, "episode": 1, "position": 60}
        series = {**whole, "id": "tv-9", "resume": resume, "openSeason": 1,
                  "seasons": [{"number": 1, "title": "", "onDisk": True, "seenEpisodes": 0, "episodes": [episode]}]}
        listed = [summary, {**summary, "id": "movie-8"}, {**summary, "id": "tv-9", "episodes": 2, "seenEpisodes": 1}]
        more = {"/works/movie-7": {**whole, **state}, "/works/tv-9": series}
        self.assertIn("8 route(s)", self.driven([], {}, listed, more))
        for others, valid in ((["fedcba9876543210"], True), (["extra.mkv"], False), ([], False)):
            films = {**more, "/works/movie-7": {**whole, **state, "otherVideos": others}}
            with contextlib.nullcontext() if valid else self.assertRaises(conformance.jsonschema.ValidationError):
                self.driven([], {}, listed, films)
        with self.assertRaisesRegex(Exception, "dependency"):
            self.driven([], {}, [{**summary, "episodes": 2}], more)
        del episode["seen"]
        with self.assertRaisesRegex(Exception, "required"):
            self.driven([], {}, listed, more)
        with self.assertRaisesRegex(Exception, "required"):
            self.driven([], {}, [summary], {"/works/movie-7": summary})

    def test_a_search_must_say_which_files_it_finds(self):
        file = {"video": "0123456789abcdef", "title": "holiday", "folder": "", "recognised": None}
        found = {"works": [], "files": [file]}
        self.assertIn("✓ GET /works?q=o", self.driven([], {}, more={"/works?q=o": found}))
        with self.assertRaisesRegex(SystemExit, "without a work"):
            self.driven([], {}, more={"/works?q=o": {"works": []}})
        known = {**file, "recognised": {"type": "movie", "title": "Low Tide"}}
        self.driven([], {}, more={"/works?q=o": {"works": [], "files": [known]}})
        del file["folder"]
        for wrong in (file, {**known, "video": 1}, {**known, "recognised": {"type": "book", "title": ""}}):
            with self.assertRaises(conformance.jsonschema.ValidationError):
                self.driven([], {}, more={"/works?q=o": {"works": [], "files": [wrong]}})

    def test_the_rows_of_the_home_page_are_checked(self):
        resume = {"video": "0123456789abcdef", "season": None, "episode": None, "position": 60}
        alone = {**resume, "workId": None, "category": None, "title": "holiday", "folder": "trips",
                 "episodeTitle": None, "image": None, "duration": 600, "year": None}
        episode = {**alone, "workId": "tv-9", "category": "series", "folder": None, "season": 1,
                   "episode": 2, "episodeTitle": "The well", "image": "a.jpg"}
        featured = {"id": "movie-7", "category": "films", "title": "Low Tide", "year": None,
                    "rating": None, "genres": [], "certification": None, "seasons": None,
                    "endYear": None, "overview": "", "backdrop": "a.jpg", "logo": None, "resume": resume}
        following = {**episode, "position": 0, "duration": 0}
        home = {"featured": [featured], "resume": [episode, alone], "next": [following],
                "recent": []}
        self.assertIn("6 route(s)", self.driven([], {}, more={"/home": home}))
        for wrong in ({"resume": [{**alone, "workId": "holiday"}]}, {"resume": [resume]},
                      {"resume": [{**alone, "folder": 1}]},
                      {"next": [resume]}, {"next": [following] * 21},
                      {"featured": [{**featured, "backdrop": None}]}, {"featured": [featured] * 6}):
            with self.assertRaises(conformance.jsonschema.ValidationError):
                self.driven([], {}, more={"/home": {**home, **wrong}})

    def test_a_work_identifier_of_another_shape_is_not_asked(self):
        self.assertEqual(conformance.work_path("tv-009"), "/works/tv-9")
        for odd in ("movie-7/../../health", "movie-7?q=1", "person-7", "movie-"):
            with self.assertRaisesRegex(SystemExit, "names no work"):
                conformance.work_path(odd)


if __name__ == "__main__":
    unittest.main()
