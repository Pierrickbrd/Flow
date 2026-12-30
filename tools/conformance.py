#!/usr/bin/env python3
"""Checks what a running server answers against contract/openapi.yaml.

    python3 tools/conformance.py <url>

Every path of the contract that takes a GET without a parameter is asked, and its answer
validated against the schema given for 200. It says how many it drove, and refuses to drive
none: a check that reads nothing would pass everything.
"""

import json
import pathlib
import sys
import urllib.request

import jsonschema
import yaml

ROOT = pathlib.Path(__file__).resolve().parent.parent


def checks(contract):
    """(path, schema) for every GET the contract lets this drive."""
    for path, operations in contract["paths"].items():
        if "{" in path or "get" not in operations:
            continue
        answer = operations["get"]["responses"]["200"]["content"]["application/json"]["schema"]
        # References point into the contract: the schema is read with its components.
        yield path, {**answer, "components": contract["components"]}


def main(argv):
    if len(argv) != 2:
        raise SystemExit("usage: tools/conformance.py <url>")
    contract = yaml.safe_load((ROOT / "contract" / "openapi.yaml").read_text(encoding="utf-8"))
    driven = 0
    for path, schema in checks(contract):
        with urllib.request.urlopen(argv[1].rstrip("/") + path, timeout=10) as response:
            jsonschema.validate(json.load(response), schema)
        print(f"✓ GET {path}")
        driven += 1
    if not driven:
        raise SystemExit("no route driven: this check is broken, not the server")
    print(f"{driven} route(s) answer as the contract says")


if __name__ == "__main__":
    main(sys.argv)
