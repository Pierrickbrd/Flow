"""sonar_gate.py: which commits may be released, on answers made up here."""

import base64
import io
import json
import os
import pathlib
import tempfile
import unittest
from unittest import mock

import sonar_gate

RELEASED = "eee1378d2edb61acbeebae4bee386b22df434126"


def branch(name, sha, status="OK", main=True):
    return {"name": name, "isMain": main, "commit": {"sha": sha},
            "status": {"qualityGateStatus": status}}


class PassesOnlyWhatMainPassed(unittest.TestCase):
    def test_main_at_the_commit_passed(self):
        said = sonar_gate.verdict([branch("main", RELEASED)], RELEASED)
        self.assertEqual(said, "SonarCloud passed eee1378d on main")

    def test_another_branch_at_the_commit_does_not_count(self):
        # SonarCloud lists `develop` once analysed, with neither commit nor status on the free
        # plan; a branch that did name the commit is still not the one the plan lets be read.
        with self.assertRaises(SystemExit) as refused:
            sonar_gate.verdict([branch("main", "0" * 40), branch("develop", RELEASED, main=False)],
                               RELEASED)
        self.assertIn("last analysed main at 00000000, not eee1378d", str(refused.exception))

    def test_a_gate_that_failed_is_refused(self):
        with self.assertRaises(SystemExit) as refused:
            sonar_gate.verdict([branch("main", RELEASED, "ERROR")], RELEASED)
        self.assertIn("is ERROR", str(refused.exception))

    def test_a_gate_not_computed_is_refused(self):
        unrated = {"name": "main", "isMain": True, "commit": {"sha": RELEASED}, "status": {}}
        with self.assertRaises(SystemExit) as refused:
            sonar_gate.verdict([unrated], RELEASED)
        self.assertIn("not computed", str(refused.exception))

    def test_a_main_never_analysed_is_refused(self):
        with self.assertRaises(SystemExit) as refused:
            sonar_gate.verdict([{"name": "main", "isMain": True}], RELEASED)
        self.assertIn("at nothing", str(refused.exception))

    def test_a_project_without_a_main_branch_is_refused(self):
        with self.assertRaises(SystemExit):
            sonar_gate.verdict([branch("develop", RELEASED, main=False)], RELEASED)


class ReadsTheProject(unittest.TestCase):
    def test_the_key_is_read_from_the_properties(self):
        with tempfile.TemporaryDirectory() as folder:
            pathlib.Path(folder, "sonar-project.properties").write_text(
                "# comment\nsonar.organization=o\nsonar.projectKey = Owner_Flow\n")
            self.assertEqual(sonar_gate.project_key(pathlib.Path(folder)), "Owner_Flow")

    def test_properties_without_a_key_are_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            pathlib.Path(folder, "sonar-project.properties").write_text("sonar.organization=o\n")
            with self.assertRaises(SystemExit):
                sonar_gate.project_key(pathlib.Path(folder))

    def test_the_repository_names_its_project(self):
        self.assertEqual(sonar_gate.project_key(), "Pierrickbrd_Flow")


class AsksSonarCloud(unittest.TestCase):
    def asked(self, environment):
        requests = []

        def answer(request, **_):
            requests.append(request)
            return io.BytesIO(json.dumps({"branches": [branch("main", RELEASED)]}).encode())

        with mock.patch("urllib.request.urlopen", answer), \
                mock.patch.dict(os.environ, environment, clear=True):
            self.assertIn("passed", sonar_gate.main(["sonar_gate", RELEASED]))
        self.assertEqual(len(requests), 1)
        return requests[0]

    def test_the_token_travels_in_the_header_and_not_in_the_address(self):
        request = self.asked({"SONAR_TOKEN": "a-token"})
        self.assertEqual(request.full_url,
                         "https://sonarcloud.io/api/project_branches/list?project=Pierrickbrd_Flow")
        kind, credentials = request.get_header("Authorization").split()
        self.assertEqual((kind, base64.b64decode(credentials)), ("Basic", b"a-token:"))

    def test_without_a_token_it_asks_as_anyone(self):
        self.assertFalse(self.asked({}).has_header("Authorization"))

    def test_without_a_commit_it_says_how_to_be_run(self):
        with self.assertRaisesRegex(SystemExit, "usage"):
            sonar_gate.main(["sonar_gate"])


if __name__ == "__main__":
    unittest.main()
