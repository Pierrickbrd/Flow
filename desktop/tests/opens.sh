#!/usr/bin/env bash
# The window opens, and QML found its way to it.
#
# Compiling proves nothing about this: the module's resource path moved between Qt 6.4 and
# 6.5, so a build that links perfectly can still exit at once with "no such file or
# directory".
#
#     tests/opens.sh <path-to-flow-desktop>
set -u

binary="${1:-build/flow-desktop}"
log=$(mktemp)
home=$(mktemp -d)
trap 'rm -rf "$log" "$home"' EXIT

# Offscreen, so it runs the same on a machine with no display and in a container. A home of
# its own: the real one would have read the settings of whoever ran this.
# And a server of its own that answers nothing: the usual address is where the real one listens.
HOME="$home" FLOW_SERVER="${FLOW_SERVER:-http://127.0.0.1:1}" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" \
    XDG_CACHE_HOME="$home/cache" \
    QT_QPA_PLATFORM=offscreen timeout 6 "$binary" > "$log" 2>&1
outcome=$?

if [[ $outcome -ne 124 ]]; then
    echo "✗ it exited on its own with $outcome — a window that opens does not stop"
    cat "$log"
    exit 1
fi

if grep -qiE "failed to load|no such file|error|binding loop" "$log"; then
    echo "✗ it ran, and said:"
    cat "$log"
    exit 1
fi
echo "✓ the window opens, and stays"
