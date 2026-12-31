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
            "/b": {"post": {}}}}
        self.assertEqual([path for path, _ in conformance.checks(contract)], ["/a"])

    def test_without_a_url_it_says_how_to_be_run(self):
        with self.assertRaisesRegex(SystemExit, "usage"):
            conformance.main(["x"])

    def driven(self, videos, environment):
        answers = {"/health": {"status": "ok", "version": "0.1.0"},
                   "/videos": {"videos": videos, "skipped": []}}

        def answer(url, **_):
            return io.BytesIO(json.dumps(answers[url.removeprefix("http://server")]).encode())

        with mock.patch("urllib.request.urlopen", answer), \
                mock.patch.dict(os.environ, environment, clear=True), \
                contextlib.redirect_stdout(io.StringIO()) as printed:
            conformance.main(["conformance", "http://server/"])
        return printed.getvalue()

    def test_a_server_without_media_may_list_nothing(self):
        self.assertIn("2 route(s)", self.driven([], {}))

    def test_a_server_given_media_must_list_something(self):
        media = {"FLOW_MEDIA": "/srv/films"}
        with self.assertRaisesRegex(SystemExit, "lists nothing"):
            self.driven([], media)
        video = {"id": "0123456789abcdef", "name": "A film", "folder": "", "size": 0}
        self.assertIn("2 route(s)", self.driven([video], media))


if __name__ == "__main__":
    unittest.main()
