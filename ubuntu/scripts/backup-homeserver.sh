#!/usr/bin/env bash
# ==============================================================================
# Backup Otomatis Harian: Hermes Agent (~/.hermes) & Database 9Router (SQLite)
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

echo "[$(date)] Memulai backup POCO F4 Home Server..."

# 1. Backup aman SQLite 9Router (mencegah database korup saat container aktif)
ROUTER_DATA_DIR=""
for candidate in "${HOME}/poco-f4-homeserver/ubuntu/9router-data" "${HOME}/stacks/homeserver/9router-data"; do
    if [ -d "${candidate}" ]; then
        ROUTER_DATA_DIR="${candidate}"
        break
    fi
done

if [ -n "${ROUTER_DATA_DIR}" ]; then
    ROUTER_DB="${ROUTER_DATA_DIR}/db/data.sqlite"
    if [ -f "${ROUTER_DB}" ]; then
        sqlite3 "${ROUTER_DB}" ".backup '${WORK_DIR}/9router-data.sqlite'"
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

# 3. Kompres menjadi satu arsip
tar -czf "${ARCHIVE}" -C "${WORK_DIR}" .
echo " - Arsip dibuat: ${ARCHIVE} ($(du -h "${ARCHIVE}" | cut -f1))"

# 4. Upload ke cloud storage jika remote rclone sudah dikonfigurasi
REMOTE_NAME="${RCLONE_REMOTE%%:*}"
if command -v rclone >/dev/null 2>&1 && rclone listremotes 2>/dev/null | grep -q "^${REMOTE_NAME}:$"; then
    rclone copy "${ARCHIVE}" "${RCLONE_REMOTE}" --transfers 1
    rclone delete "${RCLONE_REMOTE}" --min-age "${KEEP_DAYS}d"
    echo " - Upload rclone ke '${RCLONE_REMOTE}' selesai."
else
    echo " - Remote rclone '${REMOTE_NAME}:' belum dikonfigurasi; backup tersimpan lokal di ${BACKUP_DIR}."
fi

# 5. Bersihkan arsip lokal lebih lama dari KEEP_DAYS hari
find "${BACKUP_DIR}" -maxdepth 1 -name 'poco-homeserver-*.tar.gz' -mtime +"${KEEP_DAYS}" -delete
echo "[$(date)] Backup selesai."
