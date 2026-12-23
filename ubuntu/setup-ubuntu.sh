#!/usr/bin/env bash
# ==============================================================================
# POCO F4 (munch) Home Server Setup Script — Ubuntu 24.04 (Droidspaces)
# Jalankan sebagai root DI DALAM terminal Droidspaces Ubuntu 24.04:
#   bash setup-ubuntu.sh
# ==============================================================================
set -euo pipefail

SERVER_USER="${SERVER_USER:-server}"
SSH_PORT="${SSH_PORT:-2222}"

if [ "$(id -u)" -ne 0 ]; then
    echo "Harap jalankan skrip ini sebagai root di dalam Ubuntu Droidspaces."
    exit 1
fi

echo "==> [1/7] Update sistem & install paket dasar server..."
export DEBIAN_FRONTEND=noninteractive
apt-get update && apt-get upgrade -y
apt-get install -y \
    sudo git curl wget nano htop btop jq tmux ca-certificates gnupg \
    openssh-server iptables python3 python3-venv sqlite3 cron rclone tzdata

echo "==> [2/7] Set zona waktu Asia/Jakarta (WIB)..."
ln -snf /usr/share/zoneinfo/Asia/Jakarta /etc/localtime
echo "Asia/Jakarta" > /etc/timezone

echo "==> [3/7] Membuat user non-root '${SERVER_USER}'..."
if ! id "${SERVER_USER}" >/dev/null 2>&1; then
    useradd -m -s /bin/bash -G sudo "${SERVER_USER}"
    echo "Masukkan password untuk user '${SERVER_USER}':"
    passwd "${SERVER_USER}"
fi

echo "==> [4/7] Konfigurasi OpenSSH Server di port ${SSH_PORT}..."
mkdir -p /etc/ssh/sshd_config.d
cat > /etc/ssh/sshd_config.d/99-poco-homeserver.conf <<EOF
Port ${SSH_PORT}
PermitRootLogin no
PubkeyAuthentication yes
# Setelah sukses ssh-copy-id dari PC, ubah baris di bawah menjadi 'no' lalu restart ssh:
PasswordAuthentication yes
ClientAliveInterval 60
ClientAliveCountMax 3
EOF
systemctl enable --now ssh

echo "==> [5/7] Alihkan iptables ke iptables-legacy (WAJIB untuk kernel Android 4.19)..."
update-alternatives --set iptables /usr/sbin/iptables-legacy
update-alternatives --set ip6tables /usr/sbin/ip6tables-legacy

echo "==> [6/7] Install Docker Engine + Log Rotation..."
if ! command -v docker >/dev/null 2>&1; then
    curl -fsSL https://get.docker.com | sh
fi
usermod -aG docker "${SERVER_USER}"

mkdir -p /etc/docker
cat > /etc/docker/daemon.json <<'EOF'
{
  "log-driver": "json-file",
  "log-opts": {
    "max-size": "10m",
    "max-file": "3"
  },
  "dns": ["1.1.1.1", "8.8.8.8"]
}
EOF
systemctl enable --now docker
systemctl restart docker

echo "==> [7/7] Install Tailscale VPN..."
if ! command -v tailscale >/dev/null 2>&1; then
    curl -fsSL https://tailscale.com/install.sh | sh
fi
systemctl enable --now tailscaled
systemctl enable --now cron

echo ""
echo "======================================================================"
echo "SELESAI! Langkah berikutnya:"
echo "1. Login Tailscale:   sudo tailscale up --hostname=poco-server"
echo "2. Verifikasi Docker: su - ${SERVER_USER} -c 'docker run --rm hello-world'"
echo "3. Masuk lewat SSH dari PC (port ${SSH_PORT}) sebagai '${SERVER_USER}'."
echo "======================================================================"
