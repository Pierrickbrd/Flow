#!/usr/bin/env bash
# Runs the static server on Linux distributions it was not built on: the same binary answers
# /health in each, or this fails naming the one it did not.
#
#   tools/runs_anywhere.sh <flow-server> [image...]
#
# The binary is musl and links nothing from the system, so a distribution's C library, its
# age or its absence of one is not supposed to matter. Each image proves that once.
set -Eeuo pipefail

binary=$(realpath -- "${1:?usage: tools/runs_anywhere.sh <flow-server> [image...]}")
shift
(($#)) || set -- ubuntu:22.04 ubuntu:24.04 debian:12 debian:13 fedora:latest \
    opensuse/tumbleweed archlinux:latest alpine:latest
name=flow-anywhere-$$
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT

port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')

for image in "$@"; do
    docker run -d --name "$name" --network host -v "$binary:/flow-server:ro" \
        -e FLOW_PORT="$port" -e FLOW_DATA=/var/lib/flow "$image" /flow-server serve >/dev/null
    answered=
    for _ in $(seq 1 50); do
        if answered=$(python3 -c "import urllib.request; print(urllib.request.urlopen('http://127.0.0.1:$port/health', timeout=1).status)" 2>/dev/null); then
            break
        fi
        sleep 0.2
    done
    docker rm -f "$name" >/dev/null
    [[ "$answered" == 200 ]] || { printf '%s: /health did not answer\n' "$image" >&2; exit 1; }
    printf '%-22s /health 200\n' "$image"
done
