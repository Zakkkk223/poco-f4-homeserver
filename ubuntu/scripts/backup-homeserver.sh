#!/usr/bin/env bash
# ==============================================================================
# Backup Otomatis Harian POCO F4 Home Server:
#   - Hermes Agent (~/.hermes)
#   - Database 9Router (SQLite)
#   - Vaultwarden (db.sqlite3 + kunci RSA & lampiran jika aktif)
#   - n8n (database.sqlite + config jika aktif)
#   - AdGuard Home (AdGuardHome.yaml jika aktif)
#
# Jalankan via cron setiap hari jam 03:00 WIB:
#   0 3 * * * /home/server/scripts/backup-homeserver.sh >> /home/server/logs/backup.log 2>&1
# ==============================================================================
set -euo pipefail

BACKUP_DIR="${HOME}/backups"
STAMP="$(date +%Y%m%d-%H%M%S)"
WORK_DIR="${BACKUP_DIR}/tmp-${STAMP}"
ARCHIVE="${BACKUP_DIR}/poco-homeserver-${STAMP}.tar.gz"
RCLONE_REMOTE="${RCLONE_REMOTE:-gdrive:poco-f4-backups}" # Sesuaikan nama remote rclone
KEEP_DAYS=7

mkdir -p "${BACKUP_DIR}" "${WORK_DIR}"
trap 'rm -rf "${WORK_DIR}"' EXIT

snapshot_sqlite() {
    local src="$1"
    local dst="$2"
    if command -v sqlite3 >/dev/null 2>&1; then
        sqlite3 "${src}" ".backup '${dst}'"
    else
        cp -a "${src}" "${dst}"
    fi
}

find_stack_path() {
    local rel_path="$1"
    local candidates=()
    if [ -n "${STACK_DIR:-}" ]; then
        candidates+=("${STACK_DIR}/${rel_path}")
    fi
    candidates+=(
        "${HOME}/poco-f4-homeserver/ubuntu/${rel_path}"
        "${HOME}/stacks/homeserver/${rel_path}"
    )
    local candidate
    for candidate in "${candidates[@]}"; do
        if [ -e "${candidate}" ]; then
            printf '%s\n' "${candidate}"
            return 0
        fi
    done
    return 1
}

echo "[$(date)] Memulai backup POCO F4 Home Server..."

# 1. Backup aman SQLite 9Router (mencegah database korup saat container aktif)
if ROUTER_DATA_DIR="$(find_stack_path "9router-data")"; then
    ROUTER_DB="${ROUTER_DATA_DIR}/db/data.sqlite"
    if [ -f "${ROUTER_DB}" ]; then
        snapshot_sqlite "${ROUTER_DB}" "${WORK_DIR}/9router-data.sqlite"
        echo " - Database SQLite 9Router berhasil di-snapshot (${ROUTER_DB})."
    else
        cp -a "${ROUTER_DATA_DIR}" "${WORK_DIR}/9router-data"
        echo " - Direktori 9router-data berhasil disalin (${ROUTER_DATA_DIR})."
    fi
fi

# 2. Salin data Hermes Agent (riwayat chat, MEMORY.md, SOUL.md, skills, config)
if [ -d "${HOME}/.hermes" ]; then
    tar -cf - -C "${HOME}" --exclude='.hermes/logs/*' .hermes | tar -xf - -C "${WORK_DIR}"
    echo " - Data ~/.hermes berhasil disalin."
fi

# 3. Backup aman SQLite Vaultwarden (jika profile homelab aktif)
if VW_DB="$(find_stack_path "vaultwarden-data/db.sqlite3")"; then
    mkdir -p "${WORK_DIR}/vaultwarden"
    snapshot_sqlite "${VW_DB}" "${WORK_DIR}/vaultwarden/db.sqlite3"
    VW_DIR="$(dirname "${VW_DB}")"
    for extra in config.json rsa_key.pem rsa_key.pub.pem rsa_key.der rsa_key.pub.der; do
        [ -f "${VW_DIR}/${extra}" ] && cp -a "${VW_DIR}/${extra}" "${WORK_DIR}/vaultwarden/"
    done
    [ -d "${VW_DIR}/attachments" ] && cp -a "${VW_DIR}/attachments" "${WORK_DIR}/vaultwarden/"
    echo " - Database SQLite Vaultwarden berhasil di-snapshot (${VW_DB})."
fi

# 4. Backup aman SQLite n8n (jika profile automation aktif)
if N8N_DB="$(find_stack_path "n8n-data/database.sqlite")"; then
    mkdir -p "${WORK_DIR}/n8n"
    snapshot_sqlite "${N8N_DB}" "${WORK_DIR}/n8n/database.sqlite"
    N8N_DIR="$(dirname "${N8N_DB}")"
    [ -f "${N8N_DIR}/config" ] && cp -a "${N8N_DIR}/config" "${WORK_DIR}/n8n/"
    echo " - Database SQLite n8n berhasil di-snapshot (${N8N_DB})."
fi

# 5. Backup konfigurasi AdGuard Home (jika profile homelab aktif)
if ADGUARD_CONF="$(find_stack_path "adguard/conf/AdGuardHome.yaml")"; then
    mkdir -p "${WORK_DIR}/adguard"
    cp -a "${ADGUARD_CONF}" "${WORK_DIR}/adguard/AdGuardHome.yaml"
    echo " - Konfigurasi AdGuard Home berhasil disalin (${ADGUARD_CONF})."
fi

# 6. Kompres menjadi satu arsip
tar -czf "${ARCHIVE}" -C "${WORK_DIR}" .
echo " - Arsip dibuat: ${ARCHIVE} ($(du -h "${ARCHIVE}" | cut -f1))"

# 7. Upload ke cloud storage jika remote rclone sudah dikonfigurasi
REMOTE_NAME="${RCLONE_REMOTE%%:*}"
if command -v rclone >/dev/null 2>&1 && rclone listremotes 2>/dev/null | grep -q "^${REMOTE_NAME}:$"; then
    rclone copy "${ARCHIVE}" "${RCLONE_REMOTE}" --transfers 1
    rclone delete "${RCLONE_REMOTE}" --min-age "${KEEP_DAYS}d"
    echo " - Upload rclone ke '${RCLONE_REMOTE}' selesai."
else
    echo " - Remote rclone '${REMOTE_NAME}:' belum dikonfigurasi; backup tersimpan lokal di ${BACKUP_DIR}."
fi

# 8. Bersihkan arsip lokal lebih lama dari KEEP_DAYS hari
find "${BACKUP_DIR}" -maxdepth 1 -name 'poco-homeserver-*.tar.gz' -mtime +"${KEEP_DAYS}" -delete
echo "[$(date)] Backup selesai."
