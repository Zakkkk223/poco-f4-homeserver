#!/usr/bin/env bash
# ==============================================================================
# Sinkronisasi Dua Arah Aman (Conflict-Safe) untuk Obsidian Vault (Second Brain)
# Lokasi vault default: ~/second-brain (dapat diubah lewat env VAULT_DIR)
#
# Jalankan via cron setiap 15 menit:
#   */15 * * * * /home/server/scripts/obsidian-sync.sh >> /home/server/logs/obsidian-sync.log 2>&1
# ==============================================================================
set -euo pipefail

VAULT_DIR="${VAULT_DIR:-${HOME}/second-brain}"
REMOTE_NAME="${GIT_REMOTE:-origin}"
LOCK_FILE="/tmp/poco-obsidian-sync.lock"

# Keluar aman jika vault belum diinisialisasi sebagai repositori Git
if [ ! -d "${VAULT_DIR}" ] || [ ! -d "${VAULT_DIR}/.git" ]; then
    echo "[$(date)] Vault '${VAULT_DIR}' belum diinisialisasi sebagai repo Git; melewati sinkronisasi."
    exit 0
fi

# Cegah tumpang tindih eksekusi cron secara bersamaan
if command -v flock >/dev/null 2>&1; then
    exec 9>"${LOCK_FILE}"
    if ! flock -n 9; then
        echo "[$(date)] Sinkronisasi Obsidian lain sedang berjalan; melewati siklus ini."
        exit 0
    fi
fi

cd "${VAULT_DIR}"

# Pastikan identitas Git lokal tersedia untuk auto-commit dari cron
if ! git config user.name >/dev/null 2>&1; then
    git config user.name "POCO F4 Home Server"
fi
if ! git config user.email >/dev/null 2>&1; then
    git config user.email "poco-server@local"
fi

# Tentukan branch aktif
BRANCH="$(git symbolic-ref --short HEAD 2>/dev/null || true)"
if [ -z "${BRANCH}" ]; then
    echo "[$(date)] HEAD dalam kondisi detached di '${VAULT_DIR}'; sinkronisasi dibatalkan demi keamanan."
    exit 1
fi

# 1. Commit perubahan lokal (catatan baru dari Hermes Agent / pengguna) sebelum pull
if [ -n "$(git status --porcelain)" ]; then
    git add -A
    git commit -m "auto-sync: poco-server $(date '+%Y-%m-%d %H:%M')"
    echo "[$(date)] Perubahan lokal di-commit ke branch '${BRANCH}'."
fi

# 2. Keluar aman jika remote belum dikonfigurasi
if ! git remote get-url "${REMOTE_NAME}" >/dev/null 2>&1; then
    echo "[$(date)] Remote '${REMOTE_NAME}' belum disetel; perubahan hanya tersimpan lokal."
    exit 0
fi

# 3. Tarik perubahan remote secara aman (rebase + autostash)
if ! git pull --rebase --autostash "${REMOTE_NAME}" "${BRANCH}"; then
    CONFLICT_BRANCH="sync-conflict-$(date +%Y%m%d-%H%M%S)"
    echo "[$(date)] PERINGATAN: Terjadi konflik saat rebase! Menyimpan kondisi aman..." >&2
    git rebase --abort >/dev/null 2>&1 || true
    # Simpan commit lokal pada branch cadangan agar tidak ada catatan yang hilang
    git branch "${CONFLICT_BRANCH}" HEAD >/dev/null 2>&1 || true
    echo "[$(date)] Catatan lokal diamankan di branch '${CONFLICT_BRANCH}'. Silakan selesaikan konflik manual." >&2
    exit 1
fi

# 4. Push ke remote hanya jika branch lokal lebih maju dari remote
UPSTREAM="${REMOTE_NAME}/${BRANCH}"
if git rev-parse --verify "${UPSTREAM}" >/dev/null 2>&1; then
    AHEAD_COUNT="$(git rev-list --count "${UPSTREAM}..HEAD")"
    if [ "${AHEAD_COUNT}" -gt 0 ]; then
        git push "${REMOTE_NAME}" "${BRANCH}"
        echo "[$(date)] Berhasil push ${AHEAD_COUNT} commit ke ${UPSTREAM}."
    fi
else
    git push -u "${REMOTE_NAME}" "${BRANCH}"
    echo "[$(date)] Berhasil push awal branch '${BRANCH}' ke '${REMOTE_NAME}'."
fi
