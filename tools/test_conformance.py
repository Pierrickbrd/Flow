import unittest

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


if __name__ == "__main__":
    unittest.main()
