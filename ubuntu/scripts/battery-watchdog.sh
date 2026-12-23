#!/usr/bin/env bash
# ==============================================================================
# Watchdog Suhu & Status Listrik POCO F4 -> Alert Telegram Otomatis
# Jalankan via cron setiap 10 menit:
#   */10 * * * * /home/server/scripts/battery-watchdog.sh
# ==============================================================================
set -euo pipefail

# Isi kredensial bot Telegram Anda di ~/.config/poco-watchdog.env:
#   TELEGRAM_BOT_TOKEN="123456:ABC-DEF..."
#   TELEGRAM_CHAT_ID="987654321"
ENV_FILE="${HOME}/.config/poco-watchdog.env"
[ -f "${ENV_FILE}" ] && source "${ENV_FILE}"

if [ -z "${TELEGRAM_BOT_TOKEN:-}" ] || [ -z "${TELEGRAM_CHAT_ID:-}" ]; then
    exit 0
fi

BAT_DIR="/sys/class/power_supply/battery"
[ -d "${BAT_DIR}" ] || exit 0

CAP=$(cat "${BAT_DIR}/capacity" 2>/dev/null || echo "0")
STATUS=$(cat "${BAT_DIR}/status" 2>/dev/null || echo "Unknown")
TEMP_RAW=$(cat "${BAT_DIR}/temp" 2>/dev/null || echo "0")
TEMP_C=$(awk "BEGIN { printf \"%.1f\", ${TEMP_RAW}/10 }")

STATE_FILE="/tmp/poco_watchdog_last_alert"
NOW=$(date +%s)
COOLDOWN=1800 # Anti-spam: kirim ulang alert maksimal setiap 30 menit

MAX_TEMP_C="${MAX_TEMP_C:-40}"
MAX_TEMP_RAW=$((MAX_TEMP_C * 10))

ALERTS=()
if [ "${TEMP_RAW}" -ge "${MAX_TEMP_RAW}" ]; then
    ALERTS+=("Suhu baterai tinggi: ${TEMP_C}°C (>= ${MAX_TEMP_C}.0°C)")
fi
if [ "${STATUS}" = "Discharging" ]; then
    ALERTS+=("Charger terlepas / mati lampu! Mode UPS aktif (Baterai: ${CAP}%)")
fi
if [ "${CAP}" -le 20 ]; then
    ALERTS+=("Baterai kritis: ${CAP}% — server akan segera mati jika listrik belum menyala")
fi

if [ "${#ALERTS[@]}" -gt 0 ]; then
    LAST=0
    [ -f "${STATE_FILE}" ] && LAST=$(cat "${STATE_FILE}" 2>/dev/null || echo 0)
    if [ $((NOW - LAST)) -ge "${COOLDOWN}" ]; then
        MSG="[POCO F4 Home Server Alert]%0A"
        for item in "${ALERTS[@]}"; do
            MSG+="- ${item}%0A"
        done
        MSG+="Status: ${STATUS} | Baterai: ${CAP}% | Suhu: ${TEMP_C}°C"

        curl -fsS -X POST "https://api.telegram.org/bot${TELEGRAM_BOT_TOKEN}/sendMessage" \
            -d "chat_id=${TELEGRAM_CHAT_ID}" \
            -d "text=${MSG}" >/dev/null 2>&1 || true
        echo "${NOW}" > "${STATE_FILE}"
    fi
else
    # Reset cooldown saat kondisi kembali normal
    rm -f "${STATE_FILE}"
fi
