#!/usr/bin/env bash
# ==============================================================================
# POCO Panel Installer — Ubuntu 24.04 (Droidspaces) on POCO F4 (munch)
# Idempotent setup script. Run as user 'server' inside Ubuntu 24.04:
#   cd ~/poco-panel && bash install-panel.sh
# ==============================================================================
set -euo pipefail

PANEL_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
POCO_PANEL_HOST="${POCO_PANEL_HOST:-127.0.0.1}"
POCO_PANEL_PORT="${POCO_PANEL_PORT:-7777}"
SERVICE_NAME="poco-panel.service"
SERVICE_DEST="/etc/systemd/system/${SERVICE_NAME}"
SUDOERS_DEST="/etc/sudoers.d/poco-panel"

if [ "$(id -u)" -eq 0 ]; then
    SERVER_USER="${SERVER_USER:-${SUDO_USER:-server}}"
    SUDO=""
else
    SERVER_USER="${SERVER_USER:-$(id -un)}"
    SUDO="sudo"
fi

if ! id "${SERVER_USER}" >/dev/null 2>&1; then
    echo "Error: user '${SERVER_USER}' tidak ditemukan di sistem." >&2
    exit 1
fi

SERVER_HOME="$(getent passwd "${SERVER_USER}" | cut -d: -f6)"
if [ -z "${SERVER_HOME}" ]; then
    SERVER_HOME="/home/${SERVER_USER}"
fi

run_as_server() {
    if [ "$(id -un)" = "${SERVER_USER}" ]; then
        "$@"
    else
        sudo -u "${SERVER_USER}" -H "$@"
    fi
}

for cmd in python3 curl systemctl visudo; do
    if ! command -v "${cmd}" >/dev/null 2>&1; then
        echo "Error: perintah '${cmd}' tidak ditemukan. Pastikan Ubuntu setup dasar sudah dijalankan." >&2
        exit 1
    fi
done

if [ ! -f "${PANEL_DIR}/requirements.txt" ] || [ ! -f "${PANEL_DIR}/app.py" ]; then
    echo "Error: file app.py atau requirements.txt tidak ditemukan di ${PANEL_DIR}." >&2
    exit 1
fi

echo "==> [1/5] Menyiapkan Python virtual environment di ${PANEL_DIR}/.venv ..."
if ! python3 -m venv --help >/dev/null 2>&1; then
    echo "    Menginstall paket python3-venv..."
    ${SUDO} apt-get update
    ${SUDO} apt-get install -y python3-venv
fi

if [ ! -x "${PANEL_DIR}/.venv/bin/python" ]; then
    run_as_server python3 -m venv "${PANEL_DIR}/.venv"
fi

run_as_server "${PANEL_DIR}/.venv/bin/pip" install --upgrade pip --quiet
run_as_server "${PANEL_DIR}/.venv/bin/pip" install -r "${PANEL_DIR}/requirements.txt"

run_as_server mkdir -p "${SERVER_HOME}/.config" "${SERVER_HOME}/logs" "${SERVER_HOME}/backups"

# Izinkan user membaca journald untuk viewer log systemd tanpa akses sudo luas
if getent group systemd-journal >/dev/null 2>&1; then
    ${SUDO} usermod -aG systemd-journal "${SERVER_USER}" || true
fi

echo "==> [2/5] Memasang systemd unit ${SERVICE_DEST} ..."
TMP_SERVICE="$(mktemp)"
TMP_SUDOERS="$(mktemp)"
trap 'rm -f "${TMP_SERVICE}" "${TMP_SUDOERS}"' EXIT

if [ -f "${PANEL_DIR}/poco-panel.service" ]; then
    sed \
        -e "s|^User=.*|User=${SERVER_USER}|" \
        -e "s|/home/server/poco-panel|${PANEL_DIR}|g" \
        -e "s|/home/server|${SERVER_HOME}|g" \
        -e "s|POCO_PANEL_HOST=127.0.0.1|POCO_PANEL_HOST=${POCO_PANEL_HOST}|g" \
        -e "s|POCO_PANEL_PORT=7777|POCO_PANEL_PORT=${POCO_PANEL_PORT}|g" \
        -e "s|--host 127.0.0.1 --port 7777|--host ${POCO_PANEL_HOST} --port ${POCO_PANEL_PORT}|g" \
        "${PANEL_DIR}/poco-panel.service" > "${TMP_SERVICE}"
else
    cat > "${TMP_SERVICE}" <<EOF
[Unit]
Description=POCO Panel (Web Control Center for POCO F4 Home Server)
After=network-online.target docker.service
Wants=network-online.target

[Service]
Type=simple
User=${SERVER_USER}
WorkingDirectory=${PANEL_DIR}
Environment="HOME=${SERVER_HOME}"
Environment="PATH=${PANEL_DIR}/.venv/bin:${SERVER_HOME}/.local/bin:/usr/local/bin:/usr/bin:/bin"
Environment="POCO_PANEL_HOST=${POCO_PANEL_HOST}"
Environment="POCO_PANEL_PORT=${POCO_PANEL_PORT}"
EnvironmentFile=-${SERVER_HOME}/.config/poco-panel.env
ExecStart=${PANEL_DIR}/.venv/bin/uvicorn app:app --host ${POCO_PANEL_HOST} --port ${POCO_PANEL_PORT}
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF
fi

${SUDO} install -m 0644 -o root -g root "${TMP_SERVICE}" "${SERVICE_DEST}"

echo "==> [3/5] Mengonfigurasi sudoers terbatas di ${SUDOERS_DEST} ..."
SYSTEMCTL_BIN="$(command -v systemctl)"
TEE_BIN="$(command -v tee)"
CAT_BIN="$(command -v cat)"
REBOOT_BIN="$(command -v reboot || echo /usr/sbin/reboot)"

cat > "${TMP_SUDOERS}" <<EOF
# Scoped passwordless sudoers drop-in for POCO Panel
# Managed by install-panel.sh — strictly allowlisted commands only (NO broad ALL).

Cmnd_Alias POCO_PANEL_SYSTEMCTL = \\
    ${SYSTEMCTL_BIN} start hermes-webui, ${SYSTEMCTL_BIN} stop hermes-webui, ${SYSTEMCTL_BIN} restart hermes-webui, \\
    ${SYSTEMCTL_BIN} start hermes-webui.service, ${SYSTEMCTL_BIN} stop hermes-webui.service, ${SYSTEMCTL_BIN} restart hermes-webui.service, \\
    ${SYSTEMCTL_BIN} start hermes-gateway, ${SYSTEMCTL_BIN} stop hermes-gateway, ${SYSTEMCTL_BIN} restart hermes-gateway, \\
    ${SYSTEMCTL_BIN} start hermes-gateway.service, ${SYSTEMCTL_BIN} stop hermes-gateway.service, ${SYSTEMCTL_BIN} restart hermes-gateway.service, \\
    ${SYSTEMCTL_BIN} start docker, ${SYSTEMCTL_BIN} stop docker, ${SYSTEMCTL_BIN} restart docker, \\
    ${SYSTEMCTL_BIN} start docker.service, ${SYSTEMCTL_BIN} stop docker.service, ${SYSTEMCTL_BIN} restart docker.service, \\
    ${SYSTEMCTL_BIN} start tailscaled, ${SYSTEMCTL_BIN} stop tailscaled, ${SYSTEMCTL_BIN} restart tailscaled, \\
    ${SYSTEMCTL_BIN} start tailscaled.service, ${SYSTEMCTL_BIN} stop tailscaled.service, ${SYSTEMCTL_BIN} restart tailscaled.service, \\
    ${SYSTEMCTL_BIN} start ssh, ${SYSTEMCTL_BIN} stop ssh, ${SYSTEMCTL_BIN} restart ssh, \\
    ${SYSTEMCTL_BIN} start ssh.service, ${SYSTEMCTL_BIN} stop ssh.service, ${SYSTEMCTL_BIN} restart ssh.service, \\
    ${SYSTEMCTL_BIN} start cron, ${SYSTEMCTL_BIN} stop cron, ${SYSTEMCTL_BIN} restart cron, \\
    ${SYSTEMCTL_BIN} start cron.service, ${SYSTEMCTL_BIN} stop cron.service, ${SYSTEMCTL_BIN} restart cron.service

Cmnd_Alias POCO_PANEL_PROC = \\
    ${CAT_BIN} /proc/bypass_charging, ${TEE_BIN} /proc/bypass_charging, \\
    ${CAT_BIN} /proc/fast_charge, ${TEE_BIN} /proc/fast_charge, \\
    ${CAT_BIN} /proc/ki_profile, ${TEE_BIN} /proc/ki_profile

Cmnd_Alias POCO_PANEL_REBOOT = \\
    ${REBOOT_BIN}, ${SYSTEMCTL_BIN} reboot

${SERVER_USER} ALL=(root) NOPASSWD: POCO_PANEL_SYSTEMCTL, POCO_PANEL_PROC, POCO_PANEL_REBOOT
EOF

${SUDO} visudo -cf "${TMP_SUDOERS}"
${SUDO} install -m 0440 -o root -g root "${TMP_SUDOERS}" "${SUDOERS_DEST}"
${SUDO} visudo -cf "${SUDOERS_DEST}"

echo "==> [4/5] Mengaktifkan dan menjalankan ${SERVICE_NAME} ..."
${SUDO} systemctl daemon-reload
${SUDO} systemctl enable "${SERVICE_NAME}"
${SUDO} systemctl restart "${SERVICE_NAME}"

echo "==> [5/5] Memverifikasi endpoint kesehatan http://${POCO_PANEL_HOST}:${POCO_PANEL_PORT}/api/health ..."
HEALTH_OK=0
HEALTH_RESPONSE=""
for _ in $(seq 1 15); do
    if HEALTH_RESPONSE="$(curl -fsS "http://${POCO_PANEL_HOST}:${POCO_PANEL_PORT}/api/health" 2>/dev/null)"; then
        HEALTH_OK=1
        break
    fi
    sleep 1
done

if [ "${HEALTH_OK}" -ne 1 ]; then
    echo "Error: POCO Panel tidak merespons di http://${POCO_PANEL_HOST}:${POCO_PANEL_PORT}/api/health" >&2
    ${SUDO} journalctl -u "${SERVICE_NAME}" -n 30 --no-pager >&2 || true
    exit 1
fi

echo "    Health check OK: ${HEALTH_RESPONSE}"
echo ""
echo "======================================================================"
echo "POCO Panel berhasil terpasang dan aktif di http://${POCO_PANEL_HOST}:${POCO_PANEL_PORT}"
echo ""
echo "Langkah selanjutnya — ekspos HTTPS privat lewat Tailscale Serve:"
echo "  sudo tailscale serve --bg --https=7443 http://${POCO_PANEL_HOST}:${POCO_PANEL_PORT}"
echo "  tailscale serve status"
echo ""
echo "Akses dari HP / PC (Tailscale aktif):"
echo "  https://poco-server.<tailnet-anda>.ts.net:7443"
echo ""
echo "(Opsional) Tambah proteksi password panel:"
echo "  printf 'POCO_PANEL_PASSWORD=\"PasswordKuatAnda\"\\n' > ${SERVER_HOME}/.config/poco-panel.env"
echo "  chmod 600 ${SERVER_HOME}/.config/poco-panel.env"
echo "  sudo systemctl restart poco-panel"
echo "======================================================================"
