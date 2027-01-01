#!/usr/bin/env python3
"""Checks what a running server answers against contract/openapi.yaml.

    python3 tools/conformance.py <url>

Every path of the contract that takes a GET needing no parameter is asked, and its answer
validated against the schema given for 200. It says how many it drove, and refuses to drive
none: a check that reads nothing would pass everything. Likewise, told by FLOW_MEDIA that the
server has videos, it refuses an empty list: no item of it would be checked. The first film
and the first series listed are asked for whole, and a letter is sought among the works: no
other route is driven with a parameter. Only a server on this machine is asked: http://127.0.0.1:<port>, localhost or [::1].
"""

import json
import os
import pathlib
import re
import sys
import urllib.request

import jsonschema
import yaml

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOUGHT = "/works?q=o"


def checks(contract):
    """(path, schema) for every GET the contract lets this drive."""
    for path, operations in contract["paths"].items():
        if "{" not in path and "get" in operations and not needs(operations["get"]):
            yield path, answered(contract, path)


def needs(operation):
    """Whether it cannot be asked without a parameter."""
    return any(parameter.get("required") for parameter in operation.get("parameters", []))


def server(url):
    """The address `url` gives, made again from a host known here and a number."""
    for host in ("127.0.0.1", "localhost", "[::1]"):
        # The server has no TLS, and this asks this very machine.
        start = f"http://{host}:"  # NOSONAR
        port = re.fullmatch(re.escape(start) + "([0-9]{1,5})/?", url)
        if port:
            return f"{start}{int(port[1])}"
    raise SystemExit(f"{url!r} is not http://127.0.0.1:<port>: only this machine is asked")


def work_path(identifier):
    """The path of one work, made again from a kind known here and a number."""
    for kind in ("movie", "tv"):
        number = re.fullmatch(kind + "-([0-9]{1,19})", identifier)
        if number:
            return f"/works/{kind}-{int(number[1])}"
    raise SystemExit(f"GET /works gives {identifier!r}, which names no work")


def firsts(works):
    """The paths of the first film and of the first series: each has what the other lacks."""
    kinds = {}
    for path in (work_path(work["id"]) for work in works):
        kinds.setdefault(path.partition("-")[0], path)
    return kinds.values()


def asked(address, path, schema):
    with urllib.request.urlopen(address + path, timeout=10) as response:
        answer = json.load(response)
    jsonschema.validate(answer, schema)
    print(f"✓ GET {path}")
    return answer


def answered(contract, path):
    """The schema of a 200, with what it refers to."""
    answer = contract["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]
    return {**answer["schema"], "components": contract["components"]}


def main(argv):
    if len(argv) != 2:
        raise SystemExit("usage: tools/conformance.py <url>")
    address = server(argv[1])
    contract = yaml.safe_load((ROOT / "contract" / "openapi.yaml").read_text(encoding="utf-8"))
    driven = 0
    for path, schema in checks(contract):
        answer = asked(address, path, schema)
        if path == "/videos" and os.environ.get("FLOW_MEDIA") and not answer["videos"]:
            raise SystemExit("GET /videos lists nothing, while FLOW_MEDIA names a folder of videos")
        driven += 1
        if path == "/works":
            if "files" not in asked(address, SOUGHT, schema):
                raise SystemExit(f"GET {SOUGHT} says nothing of the files without a work")
            driven += 1
            for work in firsts(answer["works"]):
                asked(address, work, answered(contract, "/works/{id}"))
                driven += 1
    if not driven:
        raise SystemExit("no route driven: this check is broken, not the server")
    print(f"{driven} route(s) answer as the contract says")


if __name__ == "__main__":
    main(sys.argv)
