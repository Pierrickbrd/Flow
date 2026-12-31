#!/usr/bin/env bash
# Builds the libmpv Flow ships: the distribution's mpv 0.41 draws Dolby Vision profile 5 in green
# and purple. libplacebo goes inside it, static and unexported: FFmpeg loads the system's own
# libplacebo into the same process.
#
#   tools/build_mpv.sh <prefix>
#
# Writes <prefix>/lib/libmpv.so.2, its headers and mpv.pc, and <prefix>/share/doc/flow-mpv, what
# the package says of it. What it needs is in packaging/ubuntu/client-build.txt.
# FLOW_MPV_SOURCE and FLOW_LIBPLACEBO_SOURCE name local clones, so as not to download them.
set -Eeuo pipefail

# A commit id is the checksum of everything in it: git refuses what does not match.
mpv_url=https://github.com/mpv-player/mpv.git
mpv_commit=26d96d4092fd89037b14eb8cf6d873bda23e0a05
placebo_url=https://code.videolan.org/videolan/libplacebo.git
placebo_commit=8c3c0579afd1fdc42dddc7fc403de715e0b8da68
# What libplacebo's build takes from its submodules, at the commits it names itself.
placebo_modules=(3rdparty/glad 3rdparty/jinja 3rdparty/markupsafe 3rdparty/fast_float)

prefix=$(realpath -m -- "${1:?usage: tools/build_mpv.sh <prefix>}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
doc="$prefix/share/doc/flow-mpv"

# Copies one commit of a repository, an address or a local clone, which is only read.
fetch() {
    local into=$1 from=$2 commit=$3
    git init -q "$into"
    git -C "$into" fetch -q --depth 1 "$from" "$commit"
    git -C "$into" checkout -q --detach "$commit"
}

# The comments of the files compiled in under other terms than the LGPL, or with holders of
# their own.
notices() {
    local file
    for file in "$@"; do
        printf '== %s\n' "${file#"$work/"}"
        awk '/\/\*/ { inside = 1; block = "" }
             inside { block = block $0 "\n" }
             inside && /\*\// { inside = 0; if (block ~ /Copyright|\(MIT\)/) printf "%s\n", block }' "$file"
    done
}

fetch "$work/mpv" "${FLOW_MPV_SOURCE:-$mpv_url}" "$mpv_commit"
fetch "$work/libplacebo" "${FLOW_LIBPLACEBO_SOURCE:-$placebo_url}" "$placebo_commit"
for module in "${placebo_modules[@]}"; do
    from=$(git -C "$work/libplacebo" config -f .gitmodules "submodule.$module.url")
    [[ -z ${FLOW_LIBPLACEBO_SOURCE:-} ]] || from=$FLOW_LIBPLACEBO_SOURCE/$module
    commit=$(git -C "$work/libplacebo" rev-parse "HEAD:$module")
    fetch "$work/libplacebo/$module" "$from" "$commit"
done

meson setup "$work/placebo-build" "$work/libplacebo" --prefix="$work/placebo" --libdir=lib \
    --buildtype=release --wrap-mode=nodownload -Ddefault_library=static -Ddemos=false \
    -Ddovi=enabled -Dopengl=enabled -Dgl-proc-addr=enabled -Dvulkan=disabled -Dd3d11=disabled \
    -Dglslang=disabled -Dshaderc=disabled -Dlcms=disabled -Dlibdovi=disabled -Dunwind=disabled \
    -Dxxhash=disabled
meson compile -C "$work/placebo-build" -j 4
meson install -C "$work/placebo-build" --no-rebuild >/dev/null
# It holds C++, and a static library cannot say so by itself.
sed -i 's/^Libs:.*/& -lstdc++/' "$work/placebo/lib/pkgconfig/libplacebo.pc"

# LGPL (-Dgpl=false), which also leaves out mpv's X11: an X11 session decodes VA-API with a copy.
# Every feature is named: one whose library is missing stops the build instead of vanishing.
# Wayland alone depends on the system: Ubuntu 24.04's is too old for this mpv.
wayland=disabled
if pkg-config --atleast-version=1.23.0 wayland-client wayland-cursor \
    && pkg-config --atleast-version=1.38 wayland-protocols; then
    wayland=enabled
fi
PKG_CONFIG_PATH="$work/placebo/lib/pkgconfig" LDFLAGS="-Wl,--exclude-libs,ALL" \
    meson setup "$work/mpv-build" "$work/mpv" --prefix="$prefix" --libdir=lib \
    --buildtype=release --wrap-mode=nodownload --auto-features=disabled -Db_lundef=true \
    -Dgpl=false -Dlibmpv=true -Dcplayer=false -Dbuild-date=false -Dlua=disabled \
    -Dgl=enabled -Dplain-gl=enabled -Degl=enabled -Ddrm=enabled \
    -Dwayland="$wayland" -Dvaapi-wayland="$wayland" \
    -Dvaapi=enabled -Dvaapi-drm=enabled -Dcuda-hwaccel=enabled -Dcuda-interop=enabled \
    -Dalsa=enabled -Dpulse=enabled -Dpipewire=enabled \
    -Dlibavdevice=enabled -Diconv=enabled -Duchardet=enabled -Dzimg=enabled -Dzlib=enabled \
    -Dvector=enabled
meson compile -C "$work/mpv-build" -j 4
meson install -C "$work/mpv-build" --no-rebuild --strip >/dev/null
# libplacebo is inside: pkg-config must not send whoever builds against this looking for it.
sed -i '/^Requires\.private:/d; /^Libs\.private:/d' "$prefix/lib/pkgconfig/mpv.pc"

library="$prefix/lib/libmpv.so.2"
# Read first: grep leaving at the first match would fail the pipe, and the check with it.
needed=$(readelf -d "$library")
if grep -q 'NEEDED.*libplacebo' <<< "$needed"; then
    printf '%s links a libplacebo of the system
' "$library" >&2
    exit 1
fi
others=$(nm -D --defined-only "$library" | awk '$3 !~ /^mpv_/ { print $3 }')
if [[ -n $others ]]; then
    printf '%s exports more than mpv:\n%s\n' "$library" "$others" >&2
    exit 1
fi

install -d -m 0755 "$doc"
install -m 0644 "$work/mpv/LICENSE.LGPL" "$doc/mpv.LGPL"
install -m 0644 "$work/mpv/Copyright" "$doc/mpv.Copyright"
install -m 0644 "$work/libplacebo/LICENSE" "$doc/libplacebo.LICENSE"
install -m 0644 "$work/libplacebo/3rdparty/fast_float/LICENSE-MIT" "$doc/fast_float.LICENSE"
install -m 0644 "$work/libplacebo/3rdparty/glad/LICENSE" "$doc/glad.LICENSE"
notices "$work"/mpv/{ta/ta.c,ta/ta_talloc.c,ta/ta_utils.c,misc/thread_pool.c,misc/thread_tools.c} \
    "$work"/mpv/{player/client.c,video/out/opengl/gl_headers.h} \
    "$work"/libplacebo/src/{convert.cc,dither.c,filters.c,hash.h} \
    "$work"/libplacebo/src/shaders/{deinterlacing.c,film_grain_av1.c} > "$doc/notices.txt"
cat > "$doc/SOURCES" <<EOF
libmpv.so.2 is mpv, built without its GPL parts, with libplacebo inside it. Both are under the
LGPL 2.1 or later. Its exact sources, and tools/build_mpv.sh of Flow which builds them:

mpv        $mpv_url  commit $mpv_commit
libplacebo $placebo_url  commit $placebo_commit
EOF
printf '%s\n' "$library"
