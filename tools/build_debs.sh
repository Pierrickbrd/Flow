#!/usr/bin/env bash
# Builds Flow's Debian packages: flow-server, the server alone, and flow-desktop, the
# application, its launcher and its icon. Built on the oldest Ubuntu the release supports,
# so that they install on the later ones.
#
#   tools/build_debs.sh <output-folder> [server] [client]
#
# Both by default. Writes <output-folder>/flow-server_<version>_<arch>.deb and
# flow-desktop_<version>_<release>_<arch>.deb, and keeps the trees they were made from beside them.
# The application links the libraries of the release it is built on (FFmpeg, Qt): one package per
# release, ubuntu24.04 and ubuntu26.04, whose version says which, later release sorting after.
#
# The server is the static binary (musl): it links nothing from the system, so its package
# depends on nothing. FLOW_SERVER_BINARY names one already built; otherwise it is built here,
# which needs the musl target (`rustup target add`) and, for SQLite, a C compiler for it
# (musl-tools).
#
# The application carries its own libmpv, in /usr/lib/flow. FLOW_MPV_PREFIX names one already made
# by tools/build_mpv.sh, rebuilt if the script changed; otherwise it is made here, in <output-folder>/.mpv.
#
# The packages carry the programs and nothing about one machine: the account the server runs
# as and its service are what install.sh writes.
set -Eeuo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
out=$(realpath -m -- "${1:?usage: tools/build_debs.sh <output-folder> [server] [client]}")
shift
(($#)) || set -- server client
version=$(tr -d '[:space:]' < "$root/VERSION")
arch=$(dpkg --print-architecture)
maintainer="Pierrick Breaud <149166886+Pierrickbrd@users.noreply.github.com>"
homepage=https://github.com/Pierrickbrd/Flow
# The same sources give the same packages: dpkg-deb dates every file from this.
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git -C "$root" log -1 --format=%ct 2>/dev/null || date +%s)}

mkdir -p "$out"

# The libraries the programs link, as dpkg-shlibdeps names them, with the oldest version that
# provides every symbol they use. $1 is the folder of the package's own libraries.
linked_packages() {
    local own=$1 work
    shift
    work=$(mktemp -d)
    mkdir "$work/debian"
    printf 'Source: flow\n\nPackage: flow\nArchitecture: any\n' > "$work/debian/control"
    # The libmpv of the package is no dependency of it.
    printf 'libmpv 2\n' > "$work/debian/shlibs.local"
    # Qt's libraries took a `t64` suffix in 24.04, and some dropped it again later: either
    # name is accepted.
    (cd "$work" && dpkg-shlibdeps -O -l"$own" "$@") | sed -n 's/^shlibs:Depends=//p' \
        | sed -E 's/(libqt6[a-z0-9-]*6)t64( \([^)]*\))?/\1t64\2 | \1\2/g'
    rm -r -- "$work"
}

# The copyright file Debian expects, and the notices, in the package's documentation folder.
add_documents() {
    local stage=$1 package=$2 doc
    doc="$stage/usr/share/doc/$package"
    install -d -m 0755 "$doc/licenses"
    install -m 0644 "$root/LICENSE" "$doc/copyright"
    install -m 0644 "$root/THIRD-PARTY-NOTICES.md" "$root/README.md" "$doc/"
}

# The file is named after its tree.
make_package() {
    local stage=$1 package=$2 depends=$3 summary=$4 description=$5 debian_version=${6:-$version} size file
    size=$(du -sk --exclude=DEBIAN "$stage" | cut -f1)
    install -d -m 0755 "$stage/DEBIAN"
    {
        printf 'Package: %s\n' "$package"
        printf 'Version: %s\n' "$debian_version"
        printf 'Architecture: %s\n' "$arch"
        printf 'Maintainer: %s\n' "$maintainer"
        printf 'Installed-Size: %s\n' "$size"
        [[ -z "$depends" ]] || printf 'Depends: %s\n' "$depends"
        printf 'Section: video\n'
        printf 'Priority: optional\n'
        printf 'Homepage: %s\n' "$homepage"
        printf 'Description: %s\n' "$summary"
        printf '%s\n' "$description" | fold -s -w 72 | sed 's/ *$//; s/^/ /'
    } > "$stage/DEBIAN/control"
    file="$out/${stage##*/}.deb"
    dpkg-deb --root-owner-group -Zxz --build "$stage" "$file" >/dev/null
    printf '%s\n' "$file"
}

# A package whose binary disagrees with its name is refused here rather than found out on
# someone's machine.
check_version() {
    local binary=$1 name=$2
    [[ "$("$binary" --version)" == "$name $version" ]] \
        || { printf '%s does not report %s\n' "$name" "$version" >&2; exit 1; }
}

build_server() {
    local stage="$out/flow-server_${version}_${arch}"
    [[ ! -e "$stage" ]] || { printf '%s already exists\n' "$stage" >&2; exit 1; }
    local binary=${FLOW_SERVER_BINARY:-} target
    target=$(uname -m)-unknown-linux-musl
    if [[ -z "$binary" ]]; then
        cargo build --locked --release --target "$target" --manifest-path "$root/server/Cargo.toml"
        binary="$root/server/target/$target/release/flow-server"
    fi
    "$root/tools/is_static.sh" "$binary"
    install -D -m 0755 -s "$binary" "$stage/usr/bin/flow-server"
    check_version "$stage/usr/bin/flow-server" flow-server
    add_documents "$stage" flow-server
    # Run from the folder it writes in, the one place the script may write.
    mkdir -p "$stage/usr/share/doc/flow-server/licenses/server-crates"
    (cd "$stage/usr/share/doc/flow-server/licenses/server-crates" \
        && FLOW_TARGET="$target" python3 "$root/tools/crate_licenses.py")
    install -m 0644 "$root/packaging/licenses/musl.txt" "$stage/usr/share/doc/flow-server/licenses/"

    # A newer server replacing the running one takes over at once. A server removed stops,
    # and its service is disabled: left enabled, it would fail at every boot.
    install -d -m 0755 "$stage/DEBIAN"
    cat > "$stage/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = configure ] && [ -d /run/systemd/system ]; then
    systemctl try-restart flow-server.service || true
fi
EOF
    cat > "$stage/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = remove ] && [ -d /run/systemd/system ]; then
    systemctl disable --now flow-server.service 2>/dev/null || true
fi
EOF
    chmod 0755 "$stage/DEBIAN/postinst" "$stage/DEBIAN/prerm"

    make_package "$stage" flow-server "" \
        "video library server" \
        "The Flow server answers the Flow application. Its account and service are set up by install.sh, the installer attached to each release."
}

build_client() {
    local release stage build="$out/.client-build" depends name
    # shellcheck source=/dev/null
    release=$(. /etc/os-release && printf '%s%s' "$ID" "${VERSION_ID:-}")
    stage="$out/flow-desktop_${version}_${release}_${arch}"
    [[ ! -e "$stage" ]] || { printf '%s already exists\n' "$stage" >&2; exit 1; }
    local mpv=${FLOW_MPV_PREFIX:-$out/.mpv} library
    library="$stage/usr/lib/flow/libmpv.so.2"
    "$root/tools/build_mpv.sh" "$mpv"
    cmake -S "$root/desktop" -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr \
        -DFLOW_MPV_PREFIX="$mpv"
    cmake --build "$build" --target flow-desktop
    DESTDIR="$stage" cmake --install "$build" --strip
    check_version "$stage/usr/bin/flow-desktop" flow-desktop
    add_documents "$stage" flow-desktop
    install -m 0644 "$mpv/share/doc/flow-mpv/"* "$root/packaging/licenses/"{OFL,Apache}-*.txt \
        "$stage/usr/share/doc/flow-desktop/licenses/"

    # Where the program's $ORIGIN leads, dpkg-shlibdeps only follows in a tree with this folder.
    install -d -m 0755 "$stage/DEBIAN"
    depends=$(linked_packages "${library%/*}" "$stage/usr/bin/flow-desktop" "$library")
    while read -r name; do
        [[ ", $depends," == *", $name "* || ", $depends," == *", $name,"* ]] || depends+=", $name"
    done < <(grep -v -e '^#' -e '^[[:space:]]*$' "$root/packaging/ubuntu/client-runtime.txt")
    make_package "$stage" flow-desktop "$depends" \
        "video player for a Flow library" \
        "The Flow application plays the films and series of a Flow server." \
        "$version+$release"
}

for part in "$@"; do
    case "$part" in
        server) build_server ;;
        client) build_client ;;
        *) printf 'unknown part %s: server or client\n' "$part" >&2; exit 1 ;;
    esac
done
