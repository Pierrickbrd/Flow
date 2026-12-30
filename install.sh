#!/usr/bin/env bash
# Installs Flow: the server and its service, the application, or both.
set -Eeuo pipefail

# The sources sit beside the script only when the script is a file. Through a pipe it has no
# folder of its own, and the current directory is not one to trust: this runs as root and
# builds what it finds.
FLOW_ROOT=""
if [[ -n ${BASH_SOURCE[0]:-} && -f ${BASH_SOURCE[0]} ]]; then
    FLOW_ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
fi

FLOW_RELEASES=https://github.com/Pierrickbrd/Flow/releases
FLOW_ENV=/etc/flow/server.env
FLOW_UNIT=/etc/systemd/system/flow-server.service
FLOW_USER=flow

component=""
updating=0
packages_dir=""
with_dependencies=1
host=""
port=""

usage() {
    cat <<'EOF'
Usage:
  ./install.sh server|client|all [options]
  ./install.sh update server|client|all [options]
  ./install.sh version

Commands:
  server   install the server and its systemd service
  client   install the application, its icon and launcher
  all      install both
  update   install the latest release of the selected component

Options:
  --host ADDRESS   address the server binds (default: 127.0.0.1)
  --port PORT      server port (default: 8482)
  --packages DIR   install the flow-server and flow-desktop packages in DIR
                   instead of downloading or building them
  --no-deps        do not install the packages a build needs

Without a checkout beside it, the script installs the packages of the latest release.
In a checkout it builds them from the checkout.
EOF
}

fail() {
    printf 'Flow : %s\n' "$*" >&2
    exit 1
}

as_root() {
    if (( EUID == 0 )); then
        "$@"
    else
        command -v sudo >/dev/null || fail "sudo est nécessaire."
        sudo "$@"
    fi
}

need_value() {
    [[ -n ${2:-} ]] || fail "$1 attend une valeur."
}

parse_arguments() {
    while (($#)); do
        case $1 in
            server|client|all)
                [[ -z "$component" ]] || fail "un seul composant à la fois."
                component=$1 ;;
            update) updating=1 ;;
            --host) need_value "$@"; host=$2; shift ;;
            --port) need_value "$@"; port=$2; shift ;;
            --packages) need_value "$@"; packages_dir=$2; shift ;;
            --no-deps) with_dependencies=0 ;;
            version|--version)
                printf 'Flow %s\n' "${FLOW_VERSION:-inconnue}"
                exit 0 ;;
            -h|--help) usage; exit 0 ;;
            *) usage >&2; fail "argument inconnu : $1" ;;
        esac
        shift
    done
    [[ -n "$component" ]] || { usage >&2; exit 2; }
    [[ -z "$port" || "$port" =~ ^[1-9][0-9]{0,4}$ ]] && (( ${port:-1} <= 65535 )) || fail "port non valide : $port"
    [[ -z "$host" || "$host" =~ ^[0-9A-Fa-f.:]+$ ]] || fail "--host attend une adresse IP : $host"
}

# The latest release's packages for this machine, each checked against the sums published
# with them. GitHub answers /releases/latest with a redirect to the release's tag.
download_release() {
    local into=$1 debian tag version name
    local -a names=()
    case $(uname -m) in
        x86_64) debian=amd64 ;;
        aarch64) debian=arm64 ;;
        *) fail "aucune version publiée pour $(uname -m)." ;;
    esac
    command -v curl >/dev/null || fail "curl est nécessaire pour télécharger Flow."
    tag=$(curl --proto '=https' --tlsv1.2 -fsSL -o /dev/null -w '%{url_effective}' "$FLOW_RELEASES/latest")
    tag=${tag##*/}
    [[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "aucune version publiée."
    version=${tag#v}

    printf 'Téléchargement de Flow %s…\n' "$version"
    curl --proto '=https' --tlsv1.2 -fsSL "$FLOW_RELEASES/download/$tag/SHA256SUMS" -o "$into/SHA256SUMS"
    [[ $component == client ]] || names+=("flow-server_${version}_${debian}.deb")
    [[ $component == server ]] || names+=("flow-desktop_${version}_${debian}.deb")
    for name in "${names[@]}"; do
        curl --proto '=https' --tlsv1.2 -fsSL "$FLOW_RELEASES/download/$tag/$name" -o "$into/$name"
        # Only the line naming this file, and a missing line must fail rather than check nothing.
        if ! grep -q "  $name\$" "$into/SHA256SUMS" \
            || ! (cd "$into" && grep "  $name\$" SHA256SUMS | sha256sum --check --quiet --strict -); then
            fail "la somme de contrôle de $name ne correspond pas."
        fi
    done
}

# Where the packages come from: a folder given, a checkout (built here), or the latest release.
obtain_packages() {
    local -a parts
    [[ -z "$packages_dir" ]] || return 0
    packages_dir=$FLOW_TMP/packages
    mkdir -p "$packages_dir"
    if (( ! updating )) && [[ -n "$FLOW_ROOT" && -d "$FLOW_ROOT/server" && -d "$FLOW_ROOT/desktop" ]]; then
        case $component in
            all) parts=(server client) ;;
            *) parts=("$component") ;;
        esac
        if (( with_dependencies )) && [[ $component != server ]]; then
            # shellcheck disable=SC2046 # one package per line, each its own argument
            as_root apt-get install -y $(grep -Ev '^(#|$)' "$FLOW_ROOT/packaging/ubuntu/client-build.txt")
        fi
        "$FLOW_ROOT/tools/build_debs.sh" "$packages_dir" "${parts[@]}"
    else
        download_release "$packages_dir"
    fi
}

install_package() {
    local -a found=("$packages_dir/$1"_*.deb)
    [[ ${#found[@]} -eq 1 && -f ${found[0]} ]] || fail "il faut un seul paquet $1 dans $packages_dir."
    as_root apt-get install -y "$(realpath -- "${found[0]}")"
}

# What an earlier installation chose, so that an update keeps it.
existing_value() {
    [[ -r $FLOW_ENV ]] || return 0
    sed -n "s/^$1=//p" "$FLOW_ENV" | tail -n1
}

render_server_env() {
    printf '# Flow server settings, written by install.sh.\nFLOW_HOST=%s\nFLOW_PORT=%s\n' "$1" "$2"
}

render_server_unit() {
    cat <<EOF
[Unit]
Description=Flow — serveur de films et de séries
Documentation=https://github.com/Pierrickbrd/Flow
After=network-online.target
Wants=network-online.target

[Service]
Type=exec
User=$FLOW_USER
Group=$FLOW_USER
EnvironmentFile=$FLOW_ENV
ExecStart=/usr/bin/flow-server serve
Restart=on-failure
RestartSec=5s

NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
RestrictSUIDSGID=yes
RestrictNamespaces=yes
RestrictRealtime=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM

[Install]
WantedBy=multi-user.target
EOF
}

check_health() {
    local asked=$1 number=$2
    case "$asked" in
        0.0.0.0) asked=127.0.0.1 ;;
        ::) asked=::1 ;;
    esac
    [[ "$asked" != *:* ]] || asked="[$asked]"
    for _ in $(seq 1 40); do
        curl -fsS "http://$asked:$number/health" >/dev/null 2>&1 && return 0
        sleep 0.25
    done
    fail "le service est installé mais /health ne répond pas ; consultez journalctl -u flow-server."
}

install_server() {
    host=${host:-$(existing_value FLOW_HOST)}
    port=${port:-$(existing_value FLOW_PORT)}
    host=${host:-127.0.0.1}
    port=${port:-8482}
    install_package flow-server
    id -u "$FLOW_USER" >/dev/null 2>&1 \
        || as_root useradd --system --no-create-home --shell /usr/sbin/nologin "$FLOW_USER"
    render_server_env "$host" "$port" > "$FLOW_TMP/server.env"
    render_server_unit > "$FLOW_TMP/flow-server.service"
    as_root install -D -m 0644 "$FLOW_TMP/server.env" "$FLOW_ENV"
    as_root install -D -m 0644 "$FLOW_TMP/flow-server.service" "$FLOW_UNIT"
    if [[ -d /run/systemd/system ]]; then
        as_root systemctl daemon-reload
        as_root systemctl enable flow-server.service
        as_root systemctl restart flow-server.service
        check_health "$host" "$port"
        printf 'Flow : serveur démarré sur http://%s:%s\n' "$host" "$port"
    else
        printf 'Flow : pas de systemd ici ; lancez « flow-server serve » vous-même.\n'
    fi
}

main() {
    FLOW_VERSION=$(tr -d '[:space:]' < "$FLOW_ROOT/VERSION" 2>/dev/null || true)
    parse_arguments "$@"
    command -v apt-get >/dev/null || fail "cette version s’installe avec apt (Debian, Ubuntu)."
    FLOW_TMP=$(mktemp -d /tmp/flow-install.XXXXXX)
    trap 'rm -rf -- "$FLOW_TMP"' EXIT
    obtain_packages
    # apt reads a package file as its own user, which mktemp's 0700 would shut out.
    chmod 0755 "$FLOW_TMP"

    [[ $component == client ]] || install_server
    [[ $component == server ]] || install_package flow-desktop
}

# Sourced by the tests, which call the functions one by one.
if [[ -z ${BASH_SOURCE[0]:-} || ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi
