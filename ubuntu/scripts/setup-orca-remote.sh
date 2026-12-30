#!/usr/bin/env bash
# ==============================================================================
# Setup Idempoten Orca Remote Server (Tanpa Tailscale) — POCO F4 Home Server
# Ubuntu 24.04 LTS ARM64 (Droidspaces)
#
# Mode yang didukung:
#   - docker-caddy (Default / Mode A): Cloudflare Tunnel + Docker Caddy -> docker0:6768
#   - cf-tcp       (Mode B Docker)   : Cloudflare Access Zero Trust + TCP Tunnel -> docker0:6768
#   - local        (Mode B Host/SSH) : Bind loopback 127.0.0.1:6768 (cloudflared host / SSH -L)
#
# Contoh pemakaian:
#   bash setup-orca-remote.sh --domain orca-7k9x.domainanda.com
#   bash setup-orca-remote.sh --mode cf-tcp
#   bash setup-orca-remote.sh --mode local
# ==============================================================================
set -euo pipefail

MODE="docker-caddy"
ORCA_PORT="${ORCA_PORT:-6768}"
ORCA_BIND_HOST="${ORCA_BIND_HOST:-}"
ORCA_PAIRING_ADDRESS="${ORCA_PAIRING_ADDRESS:-}"
ORCA_BIN="${ORCA_BIN:-}"
SERVER_USER="${SERVER_USER:-}"
RECLAIM_STALE_LOCK=0
NO_START=0

SERVICE_NAME="orca-server.service"
SERVICE_DEST="/etc/systemd/system/${SERVICE_NAME}"

usage() {
    cat <<'EOF'
Pemakaian:
  setup-orca-remote.sh [opsi]

Opsi:
  --domain <host-atau-url>     Domain/URL publik Orca untuk Mode A (wajib di --mode docker-caddy).
                               Skema https:// otomatis ditambahkan jika Anda memberi hostname polos.
                               Contoh: --domain orca-7k9x.domainanda.com
  --pairing-address <url>      Alias eksplisit untuk --domain (misal https://... atau wss://...).
  --mode <mode>                Mode jaringan:
                                 docker-caddy (default) : Cloudflare Tunnel + Caddy Docker (Mode A)
                                 cf-tcp                 : Cloudflare Access TCP via Docker cloudflared (Mode B)
                                 local                  : Loopback 127.0.0.1 (cloudflared host / SSH tunnel)
  --bind <ipv4>                Override IP bind host (127.0.0.1 atau IP privat RFC1918; 0.0.0.0 ditolak).
  --port <port>                Port TCP lokal Orca (default: 6768; port admin/homelab lain ditolak).
  --orca-bin <path>            Path absolut biner orca-ide (opsional; otomatis terdeteksi & diverifikasi).
  --user <username>            User Linux pemilik daemon Orca (default: user saat ini atau 'server').
  --reclaim-stale-lock         Jalankan 'orca-ide serve --reclaim-stale-lock --yes' sebelum start
                               (berguna untuk pemulihan setelah mati lampu / hard reboot).
  --no-start                   Hanya tulis env & systemd unit tanpa menyalakan/restart layanan.
  -h, --help                   Tampilkan bantuan ini.

Contoh:
  # Mode A (Cloudflare Tunnel + Caddy tanpa Tailscale):
  bash ubuntu/scripts/setup-orca-remote.sh --domain orca-7k9x.domainanda.com

  # Mode B (Zero Trust Cloudflare Access + cloudflared access tcp via Docker cloudflared):
  bash ubuntu/scripts/setup-orca-remote.sh --mode cf-tcp

  # Mode B / lokal (host-native cloudflared atau SSH tunnel ke 127.0.0.1:6768):
  bash ubuntu/scripts/setup-orca-remote.sh --mode local
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --domain|--pairing-address)
            [ "$#" -ge 2 ] || { echo "Error: opsi $1 memerlukan nilai." >&2; exit 1; }
            ORCA_PAIRING_ADDRESS="$2"
            shift 2
            ;;
        --mode)
            [ "$#" -ge 2 ] || { echo "Error: opsi --mode memerlukan nilai." >&2; exit 1; }
            MODE="$2"
            shift 2
            ;;
        --bind)
            [ "$#" -ge 2 ] || { echo "Error: opsi --bind memerlukan alamat IPv4." >&2; exit 1; }
            ORCA_BIND_HOST="$2"
            shift 2
            ;;
        --port)
            [ "$#" -ge 2 ] || { echo "Error: opsi --port memerlukan nomor port." >&2; exit 1; }
            ORCA_PORT="$2"
            shift 2
            ;;
        --orca-bin)
            [ "$#" -ge 2 ] || { echo "Error: opsi --orca-bin memerlukan path biner." >&2; exit 1; }
            ORCA_BIN="$2"
            shift 2
            ;;
        --user)
            [ "$#" -ge 2 ] || { echo "Error: opsi --user memerlukan nama user Linux." >&2; exit 1; }
            SERVER_USER="$2"
            shift 2
            ;;
        --reclaim-stale-lock)
            RECLAIM_STALE_LOCK=1
            shift
            ;;
        --no-start)
            NO_START=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Error: opsi tidak dikenal: '$1'" >&2
            echo "Jalankan dengan --help untuk melihat daftar opsi." >&2
            exit 1
            ;;
    esac
done

case "${MODE}" in
    docker-caddy|cf-tcp|local) ;;
    *)
        echo "Error: --mode tidak valid: '${MODE}'. Pilih: docker-caddy, cf-tcp, atau local." >&2
        exit 1
        ;;
esac

if [ "$(id -u)" -eq 0 ]; then
    SERVER_USER="${SERVER_USER:-${SUDO_USER:-server}}"
    SUDO=""
else
    SERVER_USER="${SERVER_USER:-$(id -un)}"
    SUDO="sudo"
fi

if ! id "${SERVER_USER}" >/dev/null 2>&1; then
    echo "Error: user Linux '${SERVER_USER}' tidak ditemukan di sistem." >&2
    exit 1
fi

SERVER_GROUP="$(id -gn "${SERVER_USER}")"
SERVER_HOME="$(getent passwd "${SERVER_USER}" | cut -d: -f6)"
if [ -z "${SERVER_HOME}" ] || [ ! -d "${SERVER_HOME}" ]; then
    echo "Error: direktori home untuk user '${SERVER_USER}' tidak ditemukan." >&2
    exit 1
fi

run_as_server() {
    if [ "$(id -un)" = "${SERVER_USER}" ]; then
        "$@"
    else
        sudo -u "${SERVER_USER}" -H "$@"
    fi
}

if [ -n "${SUDO}" ] && ! command -v sudo >/dev/null 2>&1; then
    echo "Error: perintah 'sudo' tidak ditemukan. Jalankan sebagai root atau pasang sudo." >&2
    exit 1
fi

for cmd in curl systemctl install awk grep; do
    if ! command -v "${cmd}" >/dev/null 2>&1; then
        echo "Error: perintah '${cmd}' tidak ditemukan. Pastikan paket dasar Ubuntu sudah terpasang." >&2
        exit 1
    fi
done

# ------------------------------------------------------------------------------
# Validasi Port (bebas konflik dengan FORBIDDEN_CADDY_PORTS & layanan POCO F4)
# ------------------------------------------------------------------------------
if ! [[ "${ORCA_PORT}" =~ ^[0-9]+$ ]] || [ "${ORCA_PORT}" -lt 1024 ] || [ "${ORCA_PORT}" -gt 65535 ]; then
    echo "Error: --port harus berupa angka antara 1024 dan 65535 (diterima: '${ORCA_PORT}')." >&2
    exit 1
fi

case "${ORCA_PORT}" in
    7777|8787|20128|3001|5678|8222|3000|3080|8082|2222|1455)
        echo "Error: port ${ORCA_PORT} bentrok dengan layanan privat POCO F4 / FORBIDDEN_CADDY_PORTS." >&2
        echo "Gunakan port bawaan Orca 6768 (atau port bebas lainnya)." >&2
        exit 1
        ;;
esac

# ------------------------------------------------------------------------------
# Validasi & Normalisasi --pairing-address / --domain
# ------------------------------------------------------------------------------
strip_trailing_slashes() {
    local v="$1"
    while [[ "${v}" == */ ]]; do
        v="${v%/}"
    done
    printf '%s' "${v}"
}

has_unsafe_chars() {
    printf '%s' "$1" | grep -qE '[[:space:]"'"'"'\\$`;&|<>]'
}

ORCA_PAIRING_ADDRESS="$(strip_trailing_slashes "${ORCA_PAIRING_ADDRESS}")"

if [ "${MODE}" = "docker-caddy" ]; then
    if [ -z "${ORCA_PAIRING_ADDRESS}" ]; then
        echo "Error: --domain wajib diisi untuk --mode docker-caddy." >&2
        echo "Contoh: bash ubuntu/scripts/setup-orca-remote.sh --domain orca-7k9x.domainanda.com" >&2
        exit 1
    fi
    if has_unsafe_chars "${ORCA_PAIRING_ADDRESS}"; then
        echo "Error: --domain mengandung spasi atau karakter tidak aman." >&2
        exit 1
    fi
    if [[ "${ORCA_PAIRING_ADDRESS}" != *"://"* ]]; then
        ORCA_PAIRING_ADDRESS="https://${ORCA_PAIRING_ADDRESS}"
    fi
    if [[ "${ORCA_PAIRING_ADDRESS}" != https://* && "${ORCA_PAIRING_ADDRESS}" != wss://* ]]; then
        echo "Error: --domain / --pairing-address untuk Mode A WAJIB menggunakan skema https:// atau wss://." >&2
        echo "Tanpa https:// atau wss://, Orca akan mengiklankan ws://...:6768 yang gagal melalui Cloudflare Tunnel." >&2
        exit 1
    fi
    PAIR_HOST="${ORCA_PAIRING_ADDRESS#*://}"
    PAIR_HOST="${PAIR_HOST%%/*}"
    PAIR_HOST="${PAIR_HOST%%:*}"
    if [ -z "${PAIR_HOST}" ] || [[ "${PAIR_HOST}" != *.* ]]; then
        echo "Error: hostname pada --domain tidak valid: '${ORCA_PAIRING_ADDRESS}'." >&2
        exit 1
    fi
    case "${PAIR_HOST}" in
        *.domainanda.com|domainanda.com|localhost|127.0.0.1|0.0.0.0)
            echo "Error: ganti '${PAIR_HOST}' dengan subdomain Cloudflare asli milik Anda." >&2
            exit 1
            ;;
    esac
else
    if [ -z "${ORCA_PAIRING_ADDRESS}" ]; then
        ORCA_PAIRING_ADDRESS="ws://127.0.0.1:${ORCA_PORT}"
    else
        if has_unsafe_chars "${ORCA_PAIRING_ADDRESS}"; then
            echo "Error: --pairing-address mengandung spasi atau karakter tidak aman." >&2
            exit 1
        fi
        if [[ "${ORCA_PAIRING_ADDRESS}" != *"://"* ]]; then
            if [[ "${ORCA_PAIRING_ADDRESS}" == 127.0.0.1* || "${ORCA_PAIRING_ADDRESS}" == localhost* ]]; then
                ORCA_PAIRING_ADDRESS="ws://${ORCA_PAIRING_ADDRESS}"
            else
                ORCA_PAIRING_ADDRESS="https://${ORCA_PAIRING_ADDRESS}"
            fi
        fi
        if [[ "${ORCA_PAIRING_ADDRESS}" != ws://* && "${ORCA_PAIRING_ADDRESS}" != wss://* && "${ORCA_PAIRING_ADDRESS}" != https://* ]]; then
            echo "Error: --pairing-address harus diawali ws://, wss://, atau https://." >&2
            exit 1
        fi
        PAIR_HOST="${ORCA_PAIRING_ADDRESS#*://}"
        PAIR_HOST="${PAIR_HOST%%/*}"
        PAIR_HOST="${PAIR_HOST%%:*}"
        case "${PAIR_HOST}" in
            ""|"*"|0.0.0.0|"::"|"[::]"|*.domainanda.com|domainanda.com)
                echo "Error: hostname pada --pairing-address tidak valid atau wildcard: '${ORCA_PAIRING_ADDRESS}'." >&2
                exit 1
                ;;
        esac
    fi
fi

# ------------------------------------------------------------------------------
# [1/5] Deteksi & Verifikasi Biner Orca (ANTI GNOME /usr/bin/orca!)
# ------------------------------------------------------------------------------
echo "==> [1/5] Mendeteksi dan memverifikasi biner Orca Remote Server ..."

normalize_abs_path() {
    local p="$1"
    if [[ "${p}" == /* ]]; then
        printf '%s' "${p}"
    else
        local dir base
        dir="$(cd "$(dirname "${p}")" 2>/dev/null && pwd)" || return 1
        base="$(basename "${p}")"
        printf '%s/%s' "${dir}" "${base}"
    fi
}

verify_orca_binary() {
    local candidate="$1"
    local allow_usr_bin_orca="${2:-0}"
    [ -n "${candidate}" ] || return 1
    [ -x "${candidate}" ] || return 1

    local abs_path real_path
    abs_path="$(normalize_abs_path "${candidate}")" || return 1
    real_path="$(readlink -f "${abs_path}" 2>/dev/null || printf '%s' "${abs_path}")"

    if [ "${allow_usr_bin_orca}" -ne 1 ] && { [ "${abs_path}" = "/usr/bin/orca" ] || [ "${real_path}" = "/usr/bin/orca" ]; }; then
        return 1
    fi

    local help_out=""
    if command -v timeout >/dev/null 2>&1; then
        help_out="$(run_as_server timeout 5 "${abs_path}" serve --help </dev/null 2>&1 || true)"
    else
        help_out="$(run_as_server "${abs_path}" serve --help </dev/null 2>&1 || true)"
    fi

    if printf '%s\n' "${help_out}" | grep -q -- '--pairing-address'; then
        printf '%s' "${abs_path}"
        return 0
    fi
    return 1
}

DETECTED_BIN=""
if [ -n "${ORCA_BIN}" ]; then
    if ! DETECTED_BIN="$(verify_orca_binary "${ORCA_BIN}" 1)"; then
        echo "Error: biner '${ORCA_BIN}' tidak lolos verifikasi ('serve --help' tidak memiliki --pairing-address)." >&2
        echo "Pastikan menunjuk ke biner Orca ('orca-ide'), bukan screen reader GNOME (/usr/bin/orca)." >&2
        exit 1
    fi
else
    CANDIDATES=()
    CLEAN_PATH="${SERVER_HOME}/.local/bin:/usr/local/bin:/usr/bin:/bin"
    USER_ORCA_IDE="$(run_as_server env "PATH=${CLEAN_PATH}" bash -c 'command -v orca-ide 2>/dev/null || true' || true)"
    [ -n "${USER_ORCA_IDE}" ] && CANDIDATES+=("${USER_ORCA_IDE}")
    CMD_ORCA_IDE="$(command -v orca-ide 2>/dev/null || true)"
    [ -n "${CMD_ORCA_IDE}" ] && CANDIDATES+=("${CMD_ORCA_IDE}")

    CANDIDATES+=(
        "/usr/local/bin/orca-ide"
        "/opt/orca/resources/bin/orca-ide"
        "/opt/orca/bin/orca-ide"
        "/opt/orca/orca-ide"
        "${SERVER_HOME}/.local/bin/orca-ide"
        "${SERVER_HOME}/orca/orca-ide"
        "/usr/local/bin/orca"
        "/opt/orca/resources/bin/orca"
        "/opt/orca/bin/orca"
        "${SERVER_HOME}/.local/bin/orca"
        "${SERVER_HOME}/orca/orca"
    )

    USER_ORCA_BARE="$(run_as_server env "PATH=${CLEAN_PATH}" bash -c 'command -v orca 2>/dev/null || true' || true)"
    [ -n "${USER_ORCA_BARE}" ] && CANDIDATES+=("${USER_ORCA_BARE}")

    for cand in "${CANDIDATES[@]}"; do
        if DETECTED_BIN="$(verify_orca_binary "${cand}" 0)"; then
            break
        fi
    done
fi

if [ -z "${DETECTED_BIN}" ]; then
    echo "Error: biner Orca ('orca-ide') tidak ditemukan atau gagal verifikasi." >&2
    echo "Lokasi yang dicari: PATH, /usr/local/bin/orca-ide, /opt/orca/*, ${SERVER_HOME}/.local/bin/orca-ide." >&2
    echo "Jika Orca terpasang di lokasi kustom, jalankan ulang dengan: --orca-bin /path/lengkap/ke/orca-ide" >&2
    exit 1
fi

if has_unsafe_chars "${DETECTED_BIN}"; then
    echo "Error: path biner Orca mengandung spasi/karakter tidak aman untuk systemd ExecStart: '${DETECTED_BIN}'." >&2
    echo "Buat symlink di /usr/local/bin/orca-ide terlebih dahulu lalu jalankan ulang skrip ini." >&2
    exit 1
fi

ORCA_BIN="${DETECTED_BIN}"
echo "    Biner Orca terverifikasi: ${ORCA_BIN}"

# ------------------------------------------------------------------------------
# [2/5] Deteksi & Validasi Alamat Bind Host (Anti-0.0.0.0 / Anti-LAN Leak)
# ------------------------------------------------------------------------------
echo "==> [2/5] Menentukan alamat bind lokal aman untuk mode '${MODE}' ..."

is_valid_ipv4() {
    local ip="$1"
    [[ "${ip}" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})$ ]] || return 1
    local o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}" o3="${BASH_REMATCH[3]}" o4="${BASH_REMATCH[4]}"
    [ "${o1}" -le 255 ] && [ "${o2}" -le 255 ] && [ "${o3}" -le 255 ] && [ "${o4}" -le 255 ]
}

is_private_or_loopback_ipv4() {
    local ip="$1"
    is_valid_ipv4 "${ip}" || return 1
    local o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}"
    if [ "${o1}" -eq 127 ] && [ "${ip}" = "127.0.0.1" ]; then
        return 0
    fi
    if [ "${o1}" -eq 10 ]; then
        return 0
    fi
    if [ "${o1}" -eq 172 ] && [ "${o2}" -ge 16 ] && [ "${o2}" -le 31 ]; then
        return 0
    fi
    if [ "${o1}" -eq 192 ] && [ "${o2}" -eq 168 ]; then
        return 0
    fi
    return 1
}

container_host_gateway_ip() {
    local cname="$1"
    command -v docker >/dev/null 2>&1 || return 1
    docker ps --format '{{.Names}}' 2>/dev/null | grep -qx "${cname}" || return 1
    local ip=""
    ip="$(docker exec "${cname}" awk '$0 ~ /(^|[[:space:]])host\.docker\.internal([[:space:]]|$)/ {print $1; exit}' /etc/hosts 2>/dev/null || true)"
    if [ -n "${ip}" ] && is_valid_ipv4 "${ip}"; then
        printf '%s' "${ip}"
        return 0
    fi
    return 1
}

container_has_host_gateway() {
    local cname="$1"
    command -v docker >/dev/null 2>&1 || return 1
    docker inspect -f '{{range .HostConfig.ExtraHosts}}{{println .}}{{end}}' "${cname}" 2>/dev/null | grep -q '^host\.docker\.internal:'
}

container_bridge_iface() {
    local cname="$1"
    command -v docker >/dev/null 2>&1 || return 1
    local net_id=""
    net_id="$(docker inspect -f '{{range $k, $v := .NetworkSettings.Networks}}{{printf "%s %s\n" $k $v.NetworkID}}{{end}}' "${cname}" 2>/dev/null \
        | awk '$1 ~ /public-edge$/ {print $2; found=1; exit} NR==1 {first=$2} END {if (!found && first != "") print first}' || true)"
    if [ "${#net_id}" -ge 12 ]; then
        printf 'br-%s' "${net_id:0:12}"
        return 0
    fi
    return 1
}

detect_docker_gateway_ip() {
    local ip=""
    if [ "${MODE}" = "docker-caddy" ]; then
        ip="$(container_host_gateway_ip "caddy" || true)"
    fi

    if [ -z "${ip}" ] && command -v docker >/dev/null 2>&1; then
        ip="$(docker network inspect bridge -f '{{(index .IPAM.Config 0).Gateway}}' 2>/dev/null || true)"
    fi

    if [ -z "${ip}" ] && command -v ip >/dev/null 2>&1; then
        ip="$(ip -4 -o addr show dev docker0 2>/dev/null | awk '{split($4, a, "/"); print a[1]; exit}' || true)"
    fi

    if [ -n "${ip}" ] && is_valid_ipv4 "${ip}"; then
        printf '%s' "${ip}"
    else
        printf '%s' "172.17.0.1"
    fi
}

if [ -z "${ORCA_BIND_HOST}" ]; then
    if [ "${MODE}" = "local" ]; then
        ORCA_BIND_HOST="127.0.0.1"
    else
        ORCA_BIND_HOST="$(detect_docker_gateway_ip)"
    fi
fi

if [ "${ORCA_BIND_HOST}" = "0.0.0.0" ] || [ "${ORCA_BIND_HOST}" = "::" ] || [ "${ORCA_BIND_HOST}" = "*" ]; then
    echo "Error: ditolak demi keamanan! Jangan bind Orca ke '${ORCA_BIND_HOST}' (terekspos ke LAN Wi-Fi)." >&2
    echo "Gunakan gateway Docker (172.17.0.1) untuk Mode A/cf-tcp atau 127.0.0.1 untuk --mode local." >&2
    exit 1
fi

if ! is_private_or_loopback_ipv4 "${ORCA_BIND_HOST}"; then
    echo "Error: --bind '${ORCA_BIND_HOST}' bukan alamat loopback (127.0.0.1) atau IPv4 privat RFC1918 yang valid." >&2
    exit 1
fi

if { [ "${MODE}" = "docker-caddy" ] || [ "${MODE}" = "cf-tcp" ]; } && [ "${ORCA_BIND_HOST}" = "127.0.0.1" ]; then
    echo "Error: --bind 127.0.0.1 tidak dapat dijangkau dari container Docker via host.docker.internal." >&2
    echo "Hilangkan --bind agar otomatis memakai gateway docker0 (172.17.0.1), atau pakai --mode local jika cloudflared berjalan native di host." >&2
    exit 1
fi

if [[ "${ORCA_BIND_HOST}" != "127.0.0.1" && "${ORCA_BIND_HOST}" != 172.* ]]; then
    echo "    PERINGATAN: --bind ${ORCA_BIND_HOST} dapat diakses perangkat di subnet tersebut. Disarankan memakai IP gateway docker0 (172.17.0.1) atau 127.0.0.1." >&2
fi

echo "    Bind host       : ${ORCA_BIND_HOST}:${ORCA_PORT}"
echo "    Pairing address : ${ORCA_PAIRING_ADDRESS}"

# ------------------------------------------------------------------------------
# [3/5] Tulis Konfigurasi ~/.config/orca-server.env (chmod 600)
# ------------------------------------------------------------------------------
echo "==> [3/5] Menulis konfigurasi aman ~/.config/orca-server.env (chmod 600) ..."

ENV_FILE="${SERVER_HOME}/.config/orca-server.env"
ORCA_DATA_DIR="${SERVER_HOME}/.config/orca"

run_as_server mkdir -p "${SERVER_HOME}/.config"
run_as_server install -d -m 0700 "${ORCA_DATA_DIR}"

umask 077
TMP_ENV="$(mktemp)"
TMP_SERVICE="$(mktemp)"
trap 'rm -f "${TMP_ENV}" "${TMP_SERVICE}"' EXIT

cat > "${TMP_ENV}" <<EOF
# Dikelola otomatis oleh setup-orca-remote.sh (chmod 600)
# Mode: ${MODE}
# Catatan: ORCA_USER_DATA_PATH sengaja tidak disetel agar daemon & CLI interaktif
# berbagi direktori bawaan ${ORCA_DATA_DIR}.
ORCA_PORT=${ORCA_PORT}
ORCA_BIND_HOST=${ORCA_BIND_HOST}
ORCA_PAIRING_ADDRESS=${ORCA_PAIRING_ADDRESS}
EOF

${SUDO} install -m 0600 -o "${SERVER_USER}" -g "${SERVER_GROUP}" "${TMP_ENV}" "${ENV_FILE}"
echo "    Tersimpan: ${ENV_FILE} (0600, ${SERVER_USER}:${SERVER_GROUP})"

# ------------------------------------------------------------------------------
# [4/5] Pasang Unit systemd /etc/systemd/system/orca-server.service
# ------------------------------------------------------------------------------
echo "==> [4/5] Memasang systemd unit ${SERVICE_DEST} ..."

DOCKER_DEP=""
if [ "${MODE}" = "docker-caddy" ] || [ "${MODE}" = "cf-tcp" ]; then
    DOCKER_DEP=" docker.service"
fi

cat > "${TMP_SERVICE}" <<EOF
[Unit]
Description=Orca Remote Server (Headless Workspace & Agent Daemon)
After=network-online.target${DOCKER_DEP}
Wants=network-online.target${DOCKER_DEP}
StartLimitIntervalSec=900
StartLimitBurst=5

[Service]
Type=simple
User=${SERVER_USER}
Group=${SERVER_GROUP}
WorkingDirectory=${SERVER_HOME}
Environment="HOME=${SERVER_HOME}"
Environment="PATH=${SERVER_HOME}/.local/bin:/usr/local/bin:/usr/bin:/bin"
Environment="ORCA_PORT=${ORCA_PORT}"
Environment="ORCA_BIND_HOST=${ORCA_BIND_HOST}"
EnvironmentFile=${ENV_FILE}
ExecStart=${ORCA_BIN} serve --supervise --no-pairing --port \${ORCA_PORT} --bind \${ORCA_BIND_HOST} --pairing-address \${ORCA_PAIRING_ADDRESS} --refuse-public
Restart=on-failure
RestartSec=10
TimeoutStopSec=90
KillMode=process
TasksMax=infinity

[Install]
WantedBy=multi-user.target
EOF

${SUDO} install -m 0644 -o root -g root "${TMP_SERVICE}" "${SERVICE_DEST}"
${SUDO} systemctl daemon-reload
${SUDO} systemctl enable "${SERVICE_NAME}" >/dev/null

if [ "${NO_START}" -eq 1 ]; then
    echo "==> [5/5] --no-start aktif: layanan tidak dinyalakan sekarang."
    echo "    Jalankan manual saat siap: sudo systemctl restart ${SERVICE_NAME}"
    exit 0
fi

if [ "${RECLAIM_STALE_LOCK}" -eq 1 ]; then
    echo "    Membersihkan stale lock sebelum start (--reclaim-stale-lock) ..."
    ${SUDO} systemctl stop "${SERVICE_NAME}" >/dev/null 2>&1 || true
    RECLAIM_RC=0
    run_as_server "${ORCA_BIN}" serve --reclaim-stale-lock --yes || RECLAIM_RC=$?
    case "${RECLAIM_RC}" in
        0)
            echo "    Stale lock berhasil dibersihkan."
            ;;
        4)
            echo "    Tidak ada stale lock yang perlu dibersihkan (exit 4 — lanjut start)."
            ;;
        *)
            echo "Error: '--reclaim-stale-lock' gagal dengan kode keluar ${RECLAIM_RC}." >&2
            exit "${RECLAIM_RC}"
            ;;
    esac
fi

# ------------------------------------------------------------------------------
# [5/5] Nyalakan Layanan & Verifikasi Listener + Konektivitas Container
# ------------------------------------------------------------------------------
echo "==> [5/5] Menyalakan ${SERVICE_NAME} dan memverifikasi listener ${ORCA_BIND_HOST}:${ORCA_PORT} ..."
${SUDO} systemctl restart "${SERVICE_NAME}"

LISTEN_OK=0
HTTP_CODE=""
for _ in $(seq 1 15); do
    if ${SUDO} systemctl is-active --quiet "${SERVICE_NAME}"; then
        HTTP_CODE="$(curl --noproxy '*' -sS --max-time 2 -o /dev/null -w '%{http_code}' "http://${ORCA_BIND_HOST}:${ORCA_PORT}/" 2>/dev/null || true)"
        if [[ "${HTTP_CODE}" =~ ^[1-5][0-9]{2}$ ]]; then
            LISTEN_OK=1
            break
        fi
    fi
    sleep 1
done

if [ "${LISTEN_OK}" -ne 1 ]; then
    echo "Error: ${SERVICE_NAME} tidak merespons di ${ORCA_BIND_HOST}:${ORCA_PORT} setelah 15 detik." >&2
    echo "Jika POCO F4 baru mengalami mati lampu / hard reboot, coba ulangi dengan --reclaim-stale-lock." >&2
    ${SUDO} journalctl -u "${SERVICE_NAME}" -n 30 --no-pager >&2 || true
    exit 1
fi

echo "    Listener Orca aktif di ${ORCA_BIND_HOST}:${ORCA_PORT} (HTTP status ${HTTP_CODE} — normal untuk WS endpoint)."

# Cek konektivitas container Docker (non-fatal jika profile hosting belum dinyalakan)
if [ "${MODE}" = "docker-caddy" ]; then
    if command -v docker >/dev/null 2>&1 && docker ps --format '{{.Names}}' 2>/dev/null | grep -qx 'caddy'; then
        CADDY_GW="$(container_host_gateway_ip "caddy" || true)"
        if [ -n "${CADDY_GW}" ] && [ "${CADDY_GW}" != "${ORCA_BIND_HOST}" ]; then
            echo "    PERINGATAN: host.docker.internal di container caddy = ${CADDY_GW}, berbeda dengan ORCA_BIND_HOST = ${ORCA_BIND_HOST}!" >&2
            echo "    Jalankan ulang skrip ini dengan: --bind ${CADDY_GW}" >&2
        elif docker exec caddy sh -c "command -v nc >/dev/null 2>&1" 2>/dev/null; then
            if docker exec caddy nc -z -w 2 host.docker.internal "${ORCA_PORT}" >/dev/null 2>&1; then
                echo "    Konektivitas container caddy -> host.docker.internal:${ORCA_PORT}: OK"
            else
                BRIDGE_IFACE="$(container_bridge_iface "caddy" || echo "br-<12-hex-id-public-edge>")"
                echo "    PERINGATAN: container caddy gagal menjangkau host.docker.internal:${ORCA_PORT}." >&2
                echo "    Jika UFW/firewall aktif, izinkan HANYA interface bridge public-edge (${BRIDGE_IFACE}) ke ${ORCA_BIND_HOST}:${ORCA_PORT} (JANGAN wlan0):" >&2
                echo "      sudo ufw allow in on ${BRIDGE_IFACE} to ${ORCA_BIND_HOST} port ${ORCA_PORT} proto tcp" >&2
                echo "    (Catatan: jika network 'public-edge' dibuat ulang, cek ulang nama interface br-<id>.)" >&2
            fi
        fi
    else
        echo "    Info: container 'caddy' belum berjalan. Nyalakan profile hosting:"
        echo "      cd ~/poco-f4-homeserver/ubuntu && docker compose --profile hosting up -d"
    fi
elif [ "${MODE}" = "cf-tcp" ]; then
    if command -v docker >/dev/null 2>&1 && docker ps --format '{{.Names}}' 2>/dev/null | grep -qx 'cloudflared'; then
        if container_has_host_gateway "cloudflared"; then
            echo "    Mapping extra_hosts host.docker.internal pada container cloudflared: OK"
        else
            echo "    PERINGATAN: host.docker.internal belum terdaftar di container cloudflared." >&2
            echo "    Perbarui container dengan: cd ~/poco-f4-homeserver/ubuntu && docker compose --profile hosting up -d" >&2
        fi
    else
        echo "    Info: container 'cloudflared' belum berjalan. Nyalakan profile hosting:"
        echo "      cd ~/poco-f4-homeserver/ubuntu && docker compose --profile hosting up -d"
    fi
fi

echo ""
echo "======================================================================"
echo "Orca Remote Server AKTIF (${SERVICE_NAME})"
echo "  Mode            : ${MODE}"
echo "  Bind lokal      : ${ORCA_BIND_HOST}:${ORCA_PORT} (--refuse-public, --no-pairing)"
echo "  Pairing address : ${ORCA_PAIRING_ADDRESS}"
echo "  Konfigurasi     : ${ENV_FILE} (chmod 600)"
echo ""
if [ "${MODE}" = "docker-caddy" ]; then
    echo "Langkah selanjutnya (Mode A — Cloudflare Tunnel + Caddy tanpa Tailscale):"
    echo "  1. Aktifkan blok Orca di ubuntu/caddy/Caddyfile lalu reload Caddy:"
    echo "       docker exec caddy caddy reload --config /etc/caddy/Caddyfile"
    echo "  2. Di Cloudflare Tunnel -> Public Hostname -> Service HTTP -> caddy:80"
    echo "     (Aktifkan WebSockets, pasang WAF Geo/Rate-Limit, matikan Bot Fight/JS Challenge,"
    echo "      dan JANGAN pasang Cloudflare Access web login interaktif di Mode A)."
    echo "  3. Buat link pairing on-demand (WAJIB sertakan --address eksplisit!):"
    echo "       ${ORCA_BIN} pair --address ${ORCA_PAIRING_ADDRESS}"
    echo "     (Tambahkan --rotate untuk membatalkan link lama yang belum terpakai)"
elif [ "${MODE}" = "local" ] && [[ "${ORCA_PAIRING_ADDRESS}" == https://* || "${ORCA_PAIRING_ADDRESS}" == wss://* ]]; then
    echo "Langkah selanjutnya (Mode A — Host-Native Cloudflare Tunnel ke 127.0.0.1:${ORCA_PORT}):"
    echo "  1. Pastikan Cloudflare Tunnel mengarahkan Public Hostname Anda ke: http://127.0.0.1:${ORCA_PORT}"
    echo "     (WebSockets ON, WAF Geo/Rate-Limit aktif, tanpa Cloudflare Access web login interaktif)."
    echo "  2. Buat link pairing on-demand (WAJIB sertakan --address eksplisit!):"
    echo "       ${ORCA_BIN} pair --address ${ORCA_PAIRING_ADDRESS}"
    echo "     (Tambahkan --rotate untuk membatalkan link lama yang belum terpakai)"
else
    echo "Langkah selanjutnya (Mode B — Cloudflare Access Zero Trust TCP):"
    echo "  1. Di Cloudflare Tunnel -> Public Hostname -> Service TCP -> host.docker.internal:${ORCA_PORT}"
    echo "     (atau 127.0.0.1:${ORCA_PORT} untuk --mode local), lalu lindungi dengan Cloudflare Access."
    echo "  2. Di laptop/PC klien, buka proxy Zero Trust:"
    echo "       cloudflared access tcp --hostname orca-zt.<domainanda> --url 127.0.0.1:${ORCA_PORT}"
    echo "  3. Buat link pairing on-demand di POCO F4:"
    echo "       ${ORCA_BIN} pair --address ${ORCA_PAIRING_ADDRESS}"
fi
echo ""
echo "Koneksi dari klien Orca (dari mana saja / 4G / 5G tanpa Tailscale):"
echo "  - Desktop GUI : Settings -> Remote Orca Servers -> Add Server -> tempel orca://pair?code=..."
echo "  - Orca CLI    : orca environment add --name poco-f4 --pairing-code 'orca://pair?code=...'"
echo "                  orca status --environment poco-f4 --json"
echo ""
echo "Manajemen & pencabutan akses perangkat di POCO F4:"
echo "  ${ORCA_BIN} pair devices"
echo "  ${ORCA_BIN} pair revoke <device-id>"
echo "======================================================================"
