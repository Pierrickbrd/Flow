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
media=""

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
  --port PORT      server port, 1024 to 65535 (default: 8482)
  --media DIR      folder of videos the server serves, as an absolute path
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
    local option=$1 value=${2:-}
    [[ -n $value ]] || fail "$option attend une valeur."
}

# The service runs as its own account, which cannot open a port below 1024. The port, then
# where it comes from, to start the message with.
check_port() {
    # In the C locale: in most others, [0-9] and [A-F] hold signs of other scripts too.
    local value=$1 from=$2 LC_ALL=C
    # Quoted: a value kept in a file may hold anything, and would reach the terminal.
    if [[ ! $value =~ ^[1-9][0-9]{3,4}$ ]] || (( value < 1024 || value > 65535 )); then
        fail "$from : port non valide, il faut 1024 à 65535 : ${value@Q}"
    fi
}

need_curl() {
    local purpose=$1
    command -v curl >/dev/null || fail "curl est nécessaire pour $purpose."
}

is_ipv4() {
    local value=$1 byte='(25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])'
    [[ $value =~ ^($byte\.){3}$byte$ ]]
}

# Eight groups, or at most seven around one `::`.
is_ipv6() {
    local value=$1 group='[0-9A-Fa-f]{1,4}' some
    local -a groups
    # An IPv4 at the end stands for the last two.
    if [[ $value == *:*.* ]] && is_ipv4 "${value##*:}"; then
        value=${value%:*}:0:0
    fi
    [[ ! $value =~ ^($group:){7}$group$ ]] || return 0
    some="($group(:$group)*)?"
    [[ $value =~ ^$some::$some$ ]] || return 1
    read -ra groups <<< "${value//:/ }"
    (( ${#groups[@]} <= 7 ))
}

# An address the server reads, then where it comes from.
check_host() {
    # The C locale, as for the port.
    local value=$1 from=$2 LC_ALL=C
    is_ipv4 "$value" || is_ipv6 "$value" || fail "$from : il faut une adresse IP : ${value@Q}"
}

parse_arguments() {
    local argument
    while (($#)); do
        argument=$1
        case $argument in
            server|client|all)
                [[ -z "$component" ]] || fail "un seul composant à la fois."
                component=$argument ;;
            update) updating=1 ;;
            --host) need_value "$@"; host=$2; shift ;;
            --port) need_value "$@"; port=$2; shift ;;
            --media) need_value "$@"; media=$2; shift ;;
            --packages) need_value "$@"; packages_dir=$2; shift ;;
            --no-deps) with_dependencies=0 ;;
            version|--version)
                printf 'Flow %s\n' "${FLOW_VERSION:-inconnue}"
                exit 0 ;;
            -h|--help) usage; exit 0 ;;
            *) usage >&2; fail "argument inconnu : $argument" ;;
        esac
        shift
    done
    [[ -n "$component" ]] || { usage >&2; exit 2; }
    [[ -z "$port" ]] || check_port "$port" --port
    [[ -z "$host" ]] || check_host "$host" --host
    [[ -z "$media" || $component != client ]] || fail "--media ne concerne que le serveur."
}

# The distribution and its release, as the application's packages are named: ubuntu24.04.
this_release() {
    # shellcheck source=/dev/null
    (. /etc/os-release && printf '%s%s' "$ID" "${VERSION_ID:-}")
}

# The latest release's packages for this machine, each checked against the sums published
# with them. GitHub answers /releases/latest with a redirect to the release's tag.
download_release() {
    local into=$1 debian tag version name release="" LC_ALL=C
    local -a names=()
    case $(uname -m) in
        x86_64) debian=amd64 ;;
        aarch64) debian=arm64 ;;
        *) fail "aucune version publiée pour $(uname -m)." ;;
    esac
    # The application links the libraries of one release; the server, of none.
    if [[ $component != server ]]; then
        [[ $debian == amd64 ]] || fail "aucun paquet de l’application pour $(uname -m) : x86-64 seulement."
        release=$(this_release)
        [[ $release == ubuntu24.04 || $release == ubuntu26.04 ]] \
            || fail "aucun paquet de l’application pour $release : Ubuntu 24.04 et 26.04 seulement."
    fi
    need_curl "télécharger Flow"
    tag=$(curl --proto '=https' --tlsv1.2 -fsSL -o /dev/null -w '%{url_effective}' "$FLOW_RELEASES/latest")
    tag=${tag##*/}
    [[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "aucune version publiée."
    version=${tag#v}

    printf 'Téléchargement de Flow %s…\n' "$version"
    curl --proto '=https' --tlsv1.2 -fsSL "$FLOW_RELEASES/download/$tag/SHA256SUMS" -o "$into/SHA256SUMS"
    [[ $component == client ]] || names+=("flow-server_${version}_${debian}.deb")
    [[ $component == server ]] || names+=("flow-desktop_${version}_${release}_${debian}.deb")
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
        if (( with_dependencies )) && [[ $component != client ]]; then
            # SQLite is compiled into the server, against musl.
            as_root apt-get install -y musl-tools
        fi
        "$FLOW_ROOT/tools/build_debs.sh" "$packages_dir" "${parts[@]}"
    else
        download_release "$packages_dir"
    fi
}

# A package, and for the application the release it must be made for: a folder may hold several.
install_package() {
    local package=$1 release=${2:-}
    local -a found=("$packages_dir/$package"_*${release:+"_${release}_"*}.deb)
    [[ ${#found[@]} -eq 1 && -f ${found[0]} ]] \
        || fail "il faut un seul paquet $package ${release:+pour $release }dans $packages_dir."
    as_root apt-get install -y "$(realpath -- "${found[0]}")"
}

# What an earlier installation chose, so that an update keeps it.
existing_value() {
    local name=$1
    [[ -r $FLOW_ENV ]] || return 0
    sed -n "s/^$name=//p" "$FLOW_ENV" | tail -n1
}

# The media folder is written into two files systemd reads, and they are written as root.
# Its name, then where it comes from, to start the message with.
check_media_name() {
    # Whatever the caller's: in the C locale, U+0080 to U+009F are not control characters.
    local name=$1 from=$2 LC_ALL=C.UTF-8
    # systemd skips a line it cannot decode, once the unit before it has been overwritten.
    # To UTF-32: to UTF-8, glibc lets through code points above U+10FFFF.
    printf '%s' "$name" | iconv -f UTF-8 -t UTF-32 >/dev/null 2>&1 || fail "$from : le chemin n’est pas en UTF-8."
    # Not repeated in the message: it would reach the terminal.
    [[ $name != *[[:cntrl:]]* ]] || fail "$from : un caractère de contrôle est refusé."
    [[ $name != *[\"\'\\%:]* && $name != " "* && $name != *" " ]] \
        || fail "$from : guillemets, \\, %, : et espaces au bord sont refusés : $name"
}

# A folder by the name it has where /home, /root and /run/user are no links: the service is
# closed to all three wherever they are.
as_in_home() {
    local folder=$1 home real
    # /home last: another one may be a link into it.
    for home in /root /run/user /home; do
        real=$(realpath -m -- "$home")
        if [[ $folder/ == "$real"/* ]]; then
            folder=$home${folder#"$real"}
            break
        fi
    done
    printf '%s' "$folder"
}

# Whether it is the whole home of an account, /home/<name> being a link to it.
is_a_linked_home() {
    local folder=$1 home
    while IFS=: read -r _ _ _ _ _ home _; do
        if [[ $home == /home/* && $(realpath -m -- "$home") == "$folder" ]]; then
            return 0
        fi
    done < <(getent passwd)
    return 1
}

# The folder to serve, given or kept from an earlier installation, as its real path: a link
# into /home must get the unit of a folder in /home.
choose_media() {
    local from=--media
    if [[ -z $media ]]; then
        media=$(existing_value FLOW_MEDIA)
        from="FLOW_MEDIA ($FLOW_ENV)"
    fi
    [[ -n $media ]] || return 0
    check_media_name "$media" "$from"
    [[ $media == /* && -d $media ]] || fail "$from : il faut le chemin absolu d’un dossier existant : $media"
    # NUL-ended: a command substitution would drop a newline at the end of the target.
    IFS= read -r -d '' media < <(realpath -ze -- "$media") || fail "$from : chemin illisible."
    check_media_name "$media" "$from"
    case $media in
        /tmp|/tmp/*|/var/tmp|/var/tmp/*|/dev|/dev/*)
            fail "$from : le service a ses propres /tmp, /var/tmp et /dev (PrivateTmp, PrivateDevices) : $media" ;;
        *) ;;
    esac
    # A whole home too, which holds keys and passwords; a folder inside one is fine.
    if [[ $(as_in_home "$media") =~ ^(/|/home|/root|/run/user|/(home|run/user)/[^/]+)$ ]] \
        || is_a_linked_home "$media"; then
        fail "$from : $media est trop large ; donnez le dossier des vidéos avec --media."
    fi
}

# A port kept from an earlier installation is judged like a given one.
choose_port() {
    [[ -z $port ]] || return 0
    port=$(existing_value FLOW_PORT)
    [[ -z $port ]] || check_port "$port" "FLOW_PORT ($FLOW_ENV)"
}

# So is an address.
choose_host() {
    [[ -z $host ]] || return 0
    host=$(existing_value FLOW_HOST)
    [[ -z $host ]] || check_host "$host" "FLOW_HOST ($FLOW_ENV)"
    host=${host:-127.0.0.1}
}

render_server_env() {
    printf '# Flow server settings, written by install.sh.\nFLOW_HOST=%s\nFLOW_PORT=%s\n' "$1" "$2"
    [[ -z ${3:-} ]] || printf 'FLOW_MEDIA=%s\n' "$3"
}

# $1: the media folder as choose_media left it, if any. Quoted, for its spaces.
render_server_unit() {
    local folder=${1:-} requires="" home=ProtectHome=yes
    [[ -z $folder ]] || requires="RequiresMountsFor=\"$folder\""
    # Those are hidden from the service: it is shown the media folder there, and nothing else.
    case $(as_in_home "$folder") in
        /home/*|/root/*|/run/user/*) home=$'ProtectHome=tmpfs\n'"BindReadOnlyPaths=\"$folder\"" ;;
        *) ;;
    esac
    cat <<EOF
[Unit]
Description=Flow — serveur de films et de séries
Documentation=https://github.com/Pierrickbrd/Flow
After=network-online.target
Wants=network-online.target
$requires

[Service]
Type=exec
User=$FLOW_USER
Group=$FLOW_USER
Environment=FLOW_DATA=/var/lib/flow
EnvironmentFile=$FLOW_ENV
ExecStart=/usr/bin/flow-server serve
Restart=on-failure
# The server's own code for a database it refuses: starting over would not read it.
RestartPreventExitStatus=78
RestartSec=5s
# Where each video was left: /var/lib/flow, made for the service and kept by every update.
StateDirectory=flow
StateDirectoryMode=0700
UMask=0077

NoNewPrivileges=yes
CapabilityBoundingSet=
ProtectSystem=strict
$home
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectProc=invisible
SystemCallArchitectures=native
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

# Where this machine reaches a server bound to $1, port $2.
server_url() {
    local asked=$1
    case "$asked" in
        0.0.0.0) asked=127.0.0.1 ;;
        ::) asked=::1 ;;
        *) ;;
    esac
    [[ "$asked" != *:* ]] || asked="[$asked]"
    printf 'http://%s:%s' "$asked" "$2" # NOSONAR: the server has no TLS, and this asks this very machine
}

# Asks this machine, never through a proxy, for so many seconds at most.
ask() {
    local seconds=$1 url=$2
    curl --noproxy '*' -sS --fail-with-body --max-time "$seconds" "$url"
}

check_health() {
    local url
    url=$(server_url "$1" "$2")
    for _ in $(seq 1 40); do
        ask 2 "$url/health" >/dev/null 2>&1 && return 0
        sleep 0.25
    done
    fail "le service est installé mais /health ne répond pas ; consultez journalctl -u flow-server."
}

# A text of the server's for the terminal, which a control character in a name would command.
printable() {
    local text=$1 LC_ALL=C.UTF-8
    printf '%s' "${text//[[:cntrl:]]/?}"
}

# The only proof that the service, in its sandbox and as its own account, reads the folder.
check_videos() {
    local url answer="" read=0
    url=$(server_url "$1" "$2")
    # The server gives up after 30 seconds, which the first reading of a large folder on a slow
    # disk may pass: what it read stays in memory, and the next one is faster. A dead network
    # mount must not hold the installer for ever either.
    for _ in 1 2 3 4; do
        if answer=$(ask 40 "$url/videos" 2>&1); then
            read=1
            break
        fi
        [[ $answer == *"does not answer"* ]] || break
    done
    if (( ! read )) && [[ $answer == *flow.db* ]]; then
        fail "le service est installé, mais sa base de progression est illisible : $(printable "$answer")
Mettez /var/lib/flow/flow.db de côté, puis relancez « sudo systemctl restart flow-server »."
    fi
    (( read )) \
        || fail "le service est installé avec le dossier $media, mais ne le lit pas : $answer
Corrigez les droits du dossier ou l’accès à celui-ci (compte $FLOW_USER), ou relancez avec --media."
    # Not a failure: one subfolder closed to this account must not refuse a good installation.
    if [[ $answer == *'"skipped":["'* ]]; then
        answer=${answer##*'"skipped":'}
        printf 'Flow : attention, sous-dossiers de %s illisibles pour le compte %s, ou vidés de leurs vidéos : %s\n' \
            "$media" "$FLOW_USER" "$(printable "${answer%\}}")" >&2
    fi
}

install_server() {
    port=${port:-8482}
    install_package flow-server
    id -u "$FLOW_USER" >/dev/null 2>&1 \
        || as_root useradd --system --no-create-home --shell /usr/sbin/nologin "$FLOW_USER"
    render_server_env "$host" "$port" "$media" > "$FLOW_TMP/server.env"
    render_server_unit "$media" > "$FLOW_TMP/flow-server.service"
    as_root install -D -m 0644 "$FLOW_TMP/server.env" "$FLOW_ENV"
    as_root install -D -m 0644 "$FLOW_TMP/flow-server.service" "$FLOW_UNIT"
    if [[ -d /run/systemd/system ]]; then
        as_root systemctl daemon-reload
        as_root systemctl enable flow-server.service
        as_root systemctl restart flow-server.service
        check_health "$host" "$port"
        [[ -z $media ]] || check_videos "$host" "$port"
        printf 'Flow : serveur démarré sur %s\n' "$(server_url "$host" "$port")"
    else
        printf 'Flow : pas de systemd ici ; lancez « FLOW_DATA=<dossier absolu> flow-server serve » vous-même.\n'
    fi
}

main() {
    FLOW_VERSION=$(tr -d '[:space:]' < "$FLOW_ROOT/VERSION" 2>/dev/null || true)
    parse_arguments "$@"
    command -v apt-get >/dev/null || fail "cette version s’installe avec apt (Debian, Ubuntu)."
    # Before a long build: what is refused stops everything with nothing changed.
    if [[ $component != client ]]; then
        [[ ! -d /run/systemd/system ]] || need_curl "vérifier que le serveur répond"
        choose_host
        choose_port
        choose_media
    fi
    FLOW_TMP=$(mktemp -d /tmp/flow-install.XXXXXX)
    trap 'rm -rf -- "$FLOW_TMP"' EXIT
    obtain_packages
    # apt reads a package file as its own user, which mktemp's 0700 would shut out.
    chmod 0755 "$FLOW_TMP"

    [[ $component == client ]] || install_server
    [[ $component == server ]] || install_package flow-desktop "$(this_release)"
}

# Sourced by the tests, which call the functions one by one.
if [[ -z ${BASH_SOURCE[0]:-} || ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi
