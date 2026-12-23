#!/usr/bin/env bash
# ==============================================================================
# Pemeliharaan Mingguan Docker (Cegah Storage UFS Penuh)
# Jalankan via cron setiap Minggu jam 04:00 WIB:
#   0 4 * * 0 /home/server/scripts/docker-maintenance.sh >> /home/server/logs/docker-maintenance.log 2>&1
# ==============================================================================
set -euo pipefail

echo "[$(date)] Membersihkan image dan cache Docker yang tidak terpakai..."
docker image prune -f
docker builder prune -f --keep-storage=500MB
df -h /
echo "[$(date)] Pemeliharaan Docker selesai."
