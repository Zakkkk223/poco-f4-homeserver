# Panduan Lengkap Setup Home Server POCO F4 (`munch`) — All-in-One Optimasi Software

Panduan ini adalah lanjutan langsung setelah Anda selesai melakukan flashing **LineageOS 23.2 Official Vanilla + `Ki-Kernel`** sesuai [flashing_poco_f4_munch.md](flashing_poco_f4_munch.md).

## Daftar Optimasi Software yang Sudah Terintegrasi

| Lapisan | Optimasi yang Dimasukkan | Manfaat |
| :--- | :--- | :--- |
| **Android & Kernel (`Ki-Kernel`)** | **Hardware Bypass Charging (45%–55%)**, matikan Fast Charge, CPU `Balanced`, **ZRAM ZSTD 3 GiB**, WakeLock, Anti-Doze, Anti-Phantom Process Killer, layar AMOLED redup/cepat mati | Aman dicolok 24/7 tanpa baterai kembung, berfungsi sebagai Mini UPS, anti *OOM Killer*, dan server tidak pernah tidur. |
| **Linux & Jaringan (`Droidspaces`)** | **Ubuntu 24.04 LTS ARM64 (`systemd` PID 1)**, `Run at Boot`, **OpenSSH Key-Only** (port `2222`), zona waktu WIB, **Tailscale Serve HTTPS** (`443`, `7443`, `8443`, `9443` + opsional `5443`, `3443`, `8243`, `8043`) | 100% setara VPS/Mini PC, aman diakses dari 4G/5G di luar rumah tanpa buka port router. |
| **Docker, AI Ecosystem & Homelab** | `iptables-legacy` (wajib kernel 4.19), **Docker Log Rotation** (`10MB x 3`), **Auto-Prune Mingguan**, **`9Router`** + **`Uptime Kuma`** (`ai-net`), plus profile opsional **`hosting`** (`Caddy` + `Cloudflare Tunnel`), **`automation`** (`n8n`), & **`homelab`** (`AdGuard Home`, `Vaultwarden`, `Stirling PDF`) | Storage UFS tidak penuh oleh log/image lama, serta layanan AI & homelab aktif modular sesuai kebutuhan RAM. |
| **AI Agent & WebUI** | **Hermes Agent (`hermes-gateway`)** + **`Hermes WebUI` ala Antigravity** (3-panel, riwayat chat bisa diklik kembali, penjelajah workspace & terminal) via `systemd` | Pengalaman kontrol agent seperti Antigravity di browser HP utama (PWA *Add to Home Screen*) & laptop. |
| **Web Control Panel (`POCO Panel v2.1`)** | **POCO Panel v2.1** (**Rust / Axum single binary** ~6–12 MB RAM + Embedded PWA di `127.0.0.1:7777`, HTTPS Tailscale `:7443`): **Grafik 24 Jam**, **Tab Berkas (File Manager bawaan)**, **Web Terminal PTY**, **Tab Hosting (`Caddyfile`)**, & **Auto-Update GitHub** | Pantau tren CPU/RAM/ZRAM/suhu 24 jam, kontrol *Bypass Charging* & `Ki-Profile`, kelola systemd/Docker/Hosting, jelajahi & unggah berkas tanpa container FileBrowser terpisah, terminal langsung, dan backup dari browser HP/PC. |
| **Maintenance Otomatis** | **Watchdog Suhu & Mati Lampu -> Alert Telegram** (tiap 10 menit) + **Backup Harian SQLite (`9Router`, `Vaultwarden`, `n8n`), `AdGuard Home`, & `~/.hermes`** via `rclone` (retensi 7 hari) | Langsung tahu jika HP kepanasan/mati listrik, dan seluruh memori agent, kredensial, serta database aman dari kerusakan storage. |

---

## Tahap 1: Pasang Skrip Boot & Optimasi Android (`99-poco-server.sh`)

Skrip ini berjalan otomatis setiap kali POCO F4 boot (mendukung **KernelSU / ReSukiSU** maupun **Magisk**).

Simpan file [99-poco-server.sh](../android/99-poco-server.sh) di PC Anda dengan isi berikut:

```sh
#!/system/bin/sh
# Lokasi di POCO F4: /data/adb/service.d/99-poco-server.sh

while [ "$(getprop sys.boot_completed)" != "1" ]; do
    sleep 2
done
sleep 12

# 1. Tahan CPU WakeLock & matikan penghemat daya agresif Android
echo "poco_homeserver" > /sys/power/wake_lock
dumpsys deviceidle disable
settings put global app_standby_enabled 0
device_config set_sync_disabled_for_tests persistent
device_config put activity_manager max_phantom_processes 2147483647
settings put global settings_enable_monitor_phantom_procs false
settings put global wifi_sleep_policy 2

# 2. Lindungi layar AMOLED (redup minimal & cepat mati)
settings put system screen_brightness 1
settings put system screen_off_timeout 15000

# 3. Tuning Ki-Kernel untuk operasi 24/7 yang dingin & stabil
[ -f /proc/fast_charge ] && echo 0 > /proc/fast_charge
[ -f /proc/ki_profile ] && echo 1 > /proc/ki_profile

# 4. ZRAM ZSTD 3 GiB (cegah OOM saat menjalankan Docker + WebUI + 9Router)
if [ -b /dev/block/zram0 ] && [ -d /sys/block/zram0 ]; then
    swapoff /dev/block/zram0 2>/dev/null
    echo 1 > /sys/block/zram0/reset 2>/dev/null
    if grep -q "zstd" /sys/block/zram0/comp_algorithm 2>/dev/null; then
        echo "zstd" > /sys/block/zram0/comp_algorithm 2>/dev/null
    elif grep -q "lz4" /sys/block/zram0/comp_algorithm 2>/dev/null; then
        echo "lz4" > /sys/block/zram0/comp_algorithm 2>/dev/null
    fi
    echo 3221225472 > /sys/block/zram0/disksize 2>/dev/null
    mkswap /dev/block/zram0 >/dev/null 2>&1
    swapon -p 100 /dev/block/zram0 >/dev/null 2>&1
    echo 80 > /proc/sys/vm/swappiness 2>/dev/null
fi

# 5. Daemon penjaga baterai 45%-55% via Hardware Bypass Charging Ki-Kernel
(
    while true; do
        CAP=$(cat /sys/class/power_supply/battery/capacity 2>/dev/null || echo 50)
        TEMP=$(cat /sys/class/power_supply/battery/temp 2>/dev/null || echo 300)

        if [ "$TEMP" -ge 400 ] || [ "$CAP" -ge 55 ]; then
            [ -f /proc/bypass_charging ] && echo 1 > /proc/bypass_charging
        elif [ "$CAP" -le 45 ] && [ "$TEMP" -lt 370 ]; then
            [ -f /proc/bypass_charging ] && echo 0 > /proc/bypass_charging
        fi
        sleep 60
    done
) &
```

### Push & Aktifkan ke POCO F4 dari PC:
```bash
adb push 99-poco-server.sh /sdcard/99-poco-server.sh
adb shell "su -c 'mkdir -p /data/adb/service.d && mv /sdcard/99-poco-server.sh /data/adb/service.d/99-poco-server.sh && chmod 755 /data/adb/service.d/99-poco-server.sh'"

# Jalankan pertama kali sekarang juga tanpa menunggu reboot
adb shell "su -c 'sh /data/adb/service.d/99-poco-server.sh &'"

# Verifikasi ZRAM & Bypass Charging
adb shell "su -c 'free -h && cat /proc/bypass_charging'"
```

> [!TIP]
> Atur juga **DHCP Reservation (Static IP)** di halaman admin router Wi-Fi rumah untuk MAC Address POCO F4 (misalnya `192.168.1.50`) agar alamat IP lokalnya selalu tetap.

---

## Tahap 2: Install `Droidspaces-OSS` & Container Ubuntu 24.04 LTS

1. Buka aplikasi **Droidspaces** yang sudah dipasang di POCO F4 -> berikan izin **Root** -> biarkan aplikasi memasang backend -> **Reboot**.
2. Verifikasi dukungan kernel dari PC:
   ```bash
   adb shell "su -c '/data/local/Droidspaces/bin/droidspaces check'"
   ```
3. Di aplikasi **Droidspaces**:
   - Buka tab **Containers** -> tap `+` -> **Repository** -> pilih **Ubuntu 24.04 (Noble) ARM64** -> Download & Install.
   - Masuk ke **Container Settings** untuk Ubuntu 24.04 tersebut, lalu aktifkan:
     - **Run at Boot**: `ON`
     - **Allow Sandboxing**: `ON`
   - Tap **Start**, lalu buka **Panel -> Terminal** untuk masuk sebagai `root` Ubuntu.

---

## Tahap 3: Setup Otomatis Ubuntu, Docker (Log Rotation), OpenSSH & Tailscale

Di dalam terminal root **Ubuntu 24.04 (Droidspaces)**, buat dan jalankan skrip [setup-ubuntu.sh](../ubuntu/setup-ubuntu.sh):

```bash
cat <<'SCRIPT' > /root/setup-ubuntu.sh
#!/usr/bin/env bash
set -euo pipefail

SERVER_USER="${SERVER_USER:-server}"
SSH_PORT="${SSH_PORT:-2222}"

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
PasswordAuthentication yes
ClientAliveInterval 60
ClientAliveCountMax 3
EOF
systemctl enable --now ssh

echo "==> [5/7] Alihkan iptables ke iptables-legacy (WAJIB kernel Android 4.19)..."
update-alternatives --set iptables /usr/sbin/iptables-legacy
update-alternatives --set ip6tables /usr/sbin/ip6tables-legacy

echo "==> [6/7] Install Docker Engine + Log Rotation (max 10MB x 3)..."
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

echo "==> [7/7] Install Tailscale VPN & aktifkan Cron..."
if ! command -v tailscale >/dev/null 2>&1; then
    curl -fsSL https://tailscale.com/install.sh | sh
fi
systemctl enable --now tailscaled
systemctl enable --now cron

echo "SELESAI! Lanjut login Tailscale dengan: tailscale up --hostname=poco-server"
SCRIPT

chmod +x /root/setup-ubuntu.sh
bash /root/setup-ubuntu.sh
```

### Login Tailscale & Pengerasan SSH (Key-Only)
1. Masih di terminal Ubuntu Droidspaces, hubungkan ke Tailscale:
   ```bash
   tailscale up --hostname=poco-server
   ```
   Buka URL login Tailscale yang muncul, lalu aktifkan **MagicDNS** dan **HTTPS Certificates** di https://login.tailscale.com/admin/dns.
2. **Mulai sekarang, lepas kabel USB & kerjakan semuanya dari PC via SSH!**
   Di terminal PC Anda (pastikan Tailscale sudah aktif di PC):
   ```bash
   # Buat SSH key di PC jika belum punya
   ssh-keygen -t ed25519 -C "pc-to-poco-server"

   # Salin SSH key ke POCO F4
   ssh-copy-id -p 2222 server@poco-server

   # Login SSH tanpa password
   ssh -p 2222 server@poco-server
   ```
3. **Matikan login password SSH** (di dalam sesi SSH `server@poco-server`):
   ```bash
   sudo sed -i 's/PasswordAuthentication yes/PasswordAuthentication no/' /etc/ssh/sshd_config.d/99-poco-homeserver.conf
   sudo systemctl restart ssh
   ```
4. **Verifikasi Docker berjalan native:**
   ```bash
   docker run --rm hello-world
   ```

---

## Tahap 4: Deploy Stack Docker (`9Router` + `Uptime Kuma`)

Di dalam sesi SSH `server@poco-server`:

```bash
mkdir -p ~/stacks/homeserver/9router-data ~/stacks/homeserver/uptime-kuma-data
cd ~/stacks/homeserver
```

Buat file [docker-compose.yml](../ubuntu/docker-compose.yml) *(ganti `INITIAL_PASSWORD` sebelum menjalankan)*:

```bash
cat <<'EOF' > ~/stacks/homeserver/docker-compose.yml
services:
  9router:
    image: decolua/9router:latest
    container_name: 9router
    restart: unless-stopped
    ports:
      - "127.0.0.1:20128:20128"
      - "127.0.0.1:1455:1455"
    volumes:
      - ./9router-data:/app/data
    environment:
      - PORT=20128
      - HOSTNAME=0.0.0.0
      - INITIAL_PASSWORD=GantiDenganPasswordKuatAnda123!

  uptime-kuma:
    image: louislam/uptime-kuma:1
    container_name: uptime-kuma
    restart: unless-stopped
    ports:
      - "127.0.0.1:3001:3001"
    volumes:
      - ./uptime-kuma-data:/app/data
EOF

docker compose up -d
docker ps
```

> [!CAUTION]
> **Aturan Wajib Kernel `4.19.325-Ki-kernel-v1.6`:** Jangan pernah menetapkan `deploy.resources.limits.memory` (atau `--memory`) pada container Docker di kernel ini. Ketika container menyentuh batas cgroup memorinya, kernel 4.19 dapat mengalami *NULL pointer dereference* di `shrink_node_memcg` dan memicu *kernel panic reboot loop*. Gunakan pembatasan memori di level aplikasi/*userspace* (`NODE_OPTIONS`, `JAVA_TOOL_OPTIONS`) saja.

*(Jika Anda meng-clone repositori `poco-f4-homeserver`, cukup salin langsung folder `ubuntu/` ke `~/stacks/homeserver/`, buat file `.env` dari `.env.example`, lalu jalankan `docker compose up -d`).*

### Konfigurasi Awal `9Router` (Lewat Browser PC via SSH Tunnel)
Buka jendela terminal baru di PC lalu buat SSH tunnel agar login OAuth provider berjalan mulus di `localhost`:
```bash
ssh -p 2222 -L 20128:127.0.0.1:20128 -L 1455:127.0.0.1:1455 server@poco-server
```
Lalu buka browser PC ke `http://localhost:20128/dashboard`:
1. Login dengan `INITIAL_PASSWORD`.
2. **Menu `Providers`:** Sambungkan provider AI Anda (OAuth maupun API Key).
3. **Menu `Combos`:** Buat combo fallback (misal bernama `hermes-auto`), susun model prioritas dari atas ke bawah *(pastikan context window minimal **64K token**)*.
4. **Menu `Endpoint & Key`:** Buat API Key baru khusus Hermes Agent dan salin.

### Tahap 4B (Opsional): Hosting Website Publik via `Caddy` + `Cloudflare Tunnel`
File [docker-compose.yml](../ubuntu/docker-compose.yml) sudah menyertakan layanan **`caddy`** (Reverse Proxy ringan ~20 MB RAM) dan **`cloudflared`** (Cloudflare Tunnel) di bawah profile `hosting` pada jaringan terisolasi `public-edge` sehingga **tidak tercampur dengan layanan privat** (`9Router`, `Hermes WebUI`, `POCO Panel`).

1. **Buat Tunnel di Cloudflare Zero Trust:**
   - Buka https://one.dash.cloudflare.com -> **Networks -> Tunnels -> Create a tunnel -> Cloudflared**.
   - Salin **Tunnel Token** yang diberikan.
   - Pada tab **Public Hostname**, arahkan domain Anda (misal `web.domainanda.com`) ke Service Type `HTTP` dengan URL **`caddy:80`**.
2. **Isi Token di `.env` & Jalankan Profile `hosting`:**
   ```bash
   cd ~/poco-f4-homeserver/ubuntu
   cp -n .env.example .env && chmod 600 .env
   nano .env   # Isi NINEROUTER_INITIAL_PASSWORD & CLOUDFLARE_TUNNEL_TOKEN

   # Jalankan seluruh stack termasuk Caddy + Cloudflare Tunnel
   docker compose --profile hosting up -d
   ```
3. **Atur Routing Domain di [caddy/Caddyfile](../ubuntu/caddy/Caddyfile)** *(atau langsung edit melalui Tab **Hosting** di **POCO Panel v2**)*:
   - Taruh file web statis Anda di `ubuntu/sites/<nama-web>/` atau arahkan `reverse_proxy` ke container aplikasi publik Anda di network `public-edge`.
   - Reload Caddy tanpa downtime: `docker exec caddy caddy reload --config /etc/caddy/Caddyfile`.
   - **Peringatan Keamanan:** Jangan pernah mengarahkan `Caddyfile` ke port privat `7777` (POCO Panel), `8787` (Hermes WebUI), `20128` (9Router), `3001` (Uptime Kuma), `5678` (n8n), `3000/3080` (AdGuard Home), `8222` (Vaultwarden), atau `8082` (Stirling PDF).

### Tahap 4C (Opsional): Aktifkan AI Ecosystem (`automation`) & Layanan Homelab (`homelab`)
Anda dapat menyalakan layanan tambahan secara modular kapan saja melalui profile Docker di [ubuntu/docker-compose.yml](../ubuntu/docker-compose.yml):
- **AI Ecosystem (`--profile automation`):** `n8n` (terhubung langsung ke `http://9router:20128/v1` via network `ai-net`), template workflow Telegram, **Obsidian Second Brain** (`obsidian-sync.sh`), dan **Voice-to-Agent Whisper** (`voice-transcribe.sh`). Ikuti panduan lengkap di [ai_ecosystem_guide.md](ai_ecosystem_guide.md).
- **Layanan Homelab Harian (`--profile homelab`):** `AdGuard Home` (DNS Ad-Blocker jaringan rumah), `Vaultwarden` (Password Manager Rust), dan `Stirling PDF` (Suite olah PDF lokal privat) lengkap dengan tabel estimasi RAM 8 GB. Ikuti panduan lengkap di [homelab_services_guide.md](homelab_services_guide.md).

---

## Tahap 5: Install Hermes Agent + `Hermes WebUI` (Ala Antigravity) via `systemd`

Kembali ke sesi SSH `server@poco-server`:

### 1. Install Hermes Agent & Sambungkan ke `9Router`
```bash
curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash
source ~/.bashrc
hermes model
```
Di wizard `hermes model`:
- Pilih **Custom endpoint (OpenAI-compatible)**
- **Base URL:** `http://127.0.0.1:20128/v1`
- **API Key:** API Key yang dibuat di dashboard 9Router
- **API Mode:** `Auto-detect` (atau `chat_completions`)
- **Model ID:** `hermes-auto` *(nama combo 9Router Anda)*

Aktifkan service background `hermes-gateway` (untuk cron jobs, scheduled tasks, dan opsional bot Telegram):
```bash
sudo hermes gateway install --system
sudo hermes gateway start --system
```

### 2. Install `Hermes WebUI` (`nesquena/hermes-webui`) & Daftarkan ke `systemd`
```bash
mkdir -p ~/workspace
curl -fsSL https://get-hermes.ai/install.sh | bash

# Hentikan proses tes sementara jika menyala, agar dikelola penuh oleh systemd
[ -x ~/hermes-webui/ctl.sh ] && ~/hermes-webui/ctl.sh stop || true
```

Buat file unit [hermes-webui.service](../ubuntu/hermes-webui.service):
```bash
sudo tee /etc/systemd/system/hermes-webui.service >/dev/null <<'EOF'
[Unit]
Description=Hermes WebUI (Antigravity-style Agent Web Workspace)
After=network-online.target docker.service hermes-gateway.service
Wants=network-online.target

[Service]
Type=simple
User=server
WorkingDirectory=/home/server/hermes-webui
Environment="HOME=/home/server"
Environment="PATH=/home/server/.local/bin:/usr/local/bin:/usr/bin:/bin"
Environment="HERMES_WEBUI_HOST=127.0.0.1"
Environment="HERMES_WEBUI_PORT=8787"
ExecStart=/usr/bin/python3 /home/server/hermes-webui/bootstrap.py --foreground --no-browser
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF

sudo systemctl daemon-reload
sudo systemctl enable --now hermes-webui
sudo systemctl status hermes-webui
```

---

## Tahap 5B: Pasang `POCO Panel v2.1` (Rust / Axum Web Control Center di `127.0.0.1:7777`)

**POCO Panel v2.1** adalah panel kontrol web super ringan berbasis **Rust (`Axum`) single binary (~6–12 MB RAM)** dengan frontend PWA tertanam langsung (7 tab responsif desktop & mobile): **Ringkasan + Grafik Historis 24 Jam (SVG)**, **Daya & Kernel (`Ki-Kernel`)**, **Layanan (`systemd` & Docker)**, **Tab Hosting (Editor `Caddyfile` & Cloudflare Tunnel)**, **Tab Berkas (File Manager bawaan tanpa container Docker FileBrowser terpisah)**, **Web Terminal Interaktif (WebSocket PTY)**, serta **Sistem (Backup, Live Log, & Auto-Update Binary dari GitHub)**. Lihat detail lengkap di [panel/README.md](../panel/README.md).

1. **Siapkan binary `aarch64` di POCO F4 (pilih salah satu):**
   - **Cara Paling Cepat (Tanpa Install Rust di HP):** Unduh artefak `poco-panel-linux-aarch64` dari tab **GitHub Actions** repositori Anda, lalu simpan sebagai `~/poco-f4-homeserver/panel/poco-panel` (`chmod +x`).
   - **Atau Compile Langsung di POCO F4:** Install Rust (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y`), lalu `install-panel.sh` akan otomatis menjalankan `cargo build --release`.
2. **Jalankan installer idempoten di sesi SSH `server@poco-server`** (lihat [install-panel.sh](../panel/install-panel.sh) & [poco-panel.service](../panel/poco-panel.service)):
   ```bash
   cd ~/poco-f4-homeserver/panel
   chmod +x install-panel.sh
   bash install-panel.sh
   ```
   Installer otomatis memasang binary tunggal `poco-panel`, membuat `/etc/systemd/system/poco-panel.service` pada `127.0.0.1:7777`, menambahkan aturan sudoers terbatas `/etc/sudoers.d/poco-panel` (divalidasi `visudo -cf`), mengaktifkan `poco-panel.service`, dan memverifikasi `http://127.0.0.1:7777/api/health`.
3. **Ekspos via Tailscale Serve HTTPS (port `7443`):**
   ```bash
   sudo tailscale serve --bg --https=7443 http://127.0.0.1:7777
   ```
   Akses panel dari HP utama atau PC (Tailscale aktif) di `https://poco-server.<tailnet-anda>.ts.net:7443` *(opsional: tambahkan proteksi password lewat `~/.config/poco-panel.env` dengan `POCO_PANEL_PASSWORD="..."` dan `chmod 600`)*.

---

## Tahap 6: Ekspos HTTPS Privat via `Tailscale Serve` (Akses dari Luar Wi-Fi)

Jalankan di sesi SSH `server@poco-server`:

```bash
# --- Layanan Inti (Wajib) ---
# Port 443  (HTTPS utama) -> Hermes WebUI (ala Antigravity)
sudo tailscale serve --bg --https=443 http://127.0.0.1:8787

# Port 7443 (HTTPS) -> POCO Panel v2 (Web Control Center Home Server)
sudo tailscale serve --bg --https=7443 http://127.0.0.1:7777

# Port 8443 (HTTPS) -> Dashboard 9Router
sudo tailscale serve --bg --https=8443 http://127.0.0.1:20128

# Port 9443 (HTTPS) -> Dashboard Monitoring Uptime Kuma
sudo tailscale serve --bg --https=9443 http://127.0.0.1:3001

# --- Layanan Opsional (Aktifkan sesuai profile Docker yang dijalankan) ---
# Port 5443 (HTTPS) -> n8n (--profile automation)
sudo tailscale serve --bg --https=5443 http://127.0.0.1:5678

# Port 3443 (HTTPS) -> AdGuard Home (--profile homelab)
sudo tailscale serve --bg --https=3443 http://127.0.0.1:3080

# Port 8243 (HTTPS) -> Vaultwarden (--profile homelab)
sudo tailscale serve --bg --https=8243 http://127.0.0.1:8222

# Port 8043 (HTTPS) -> Stirling PDF (--profile homelab)
sudo tailscale serve --bg --https=8043 http://127.0.0.1:8082

# Lihat seluruh URL HTTPS aktif Anda
tailscale serve status
```

| Port Tailscale HTTPS | Layanan | Target Lokal | Profile / Unit |
| :--- | :--- | :--- | :--- |
| `:443` | **Hermes WebUI** | `127.0.0.1:8787` | `systemd` (`hermes-webui`) |
| `:7443` | **POCO Panel v2** | `127.0.0.1:7777` | `systemd` (`poco-panel`) |
| `:8443` | **9Router Dashboard** | `127.0.0.1:20128` | Docker default |
| `:9443` | **Uptime Kuma** | `127.0.0.1:3001` | Docker default |
| `:5443` | **n8n** | `127.0.0.1:5678` | Docker `--profile automation` |
| `:3443` | **AdGuard Home** | `127.0.0.1:3080` | Docker `--profile homelab` |
| `:8243` | **Vaultwarden** | `127.0.0.1:8222` | Docker `--profile homelab` |
| `:8043` | **Stirling PDF** | `127.0.0.1:8082` | Docker `--profile homelab` |

**Di HP Utama Anda (4G/5G / Luar Rumah):**
1. Install aplikasi **Tailscale** dan login akun yang sama.
2. Buka browser ke `https://poco-server.<tailnet-anda>.ts.net` -> pilih **Add to Home Screen** agar muncul sebagai aplikasi full-screen!
3. Buka `https://poco-server.<tailnet-anda>.ts.net:9443` untuk membuat monitor HTTP di **Uptime Kuma** untuk:
   - `9Router`: `http://9router:20128/api/health` *(terhubung langsung via network `ai-net`)*
   - `Hermes WebUI`: tambahkan monitor HTTPS ke URL Tailscale WebUI Anda.

---

## Tahap 7: Aktifkan Otomatisasi 24/7 (Watchdog Suhu + Backup Harian + Prune Docker)

Di sesi SSH `server@poco-server`, siapkan folder skrip & log:
```bash
mkdir -p ~/scripts ~/logs ~/.config ~/backups
```

### 1. Pasang Watchdog Suhu & Deteksi Mati Lampu -> Alert Telegram
Buat file kredensial bot Telegram (dari `@BotFather` & `@userinfobot`):
```bash
cat <<'EOF' > ~/.config/poco-watchdog.env
TELEGRAM_BOT_TOKEN="ISI_TOKEN_BOT_TELEGRAM_ANDA"
TELEGRAM_CHAT_ID="ISI_NUMERIC_CHAT_ID_ANDA"
EOF
chmod 600 ~/.config/poco-watchdog.env
```

Pasang skrip [battery-watchdog.sh](../ubuntu/scripts/battery-watchdog.sh):
```bash
cat <<'EOF' > ~/scripts/battery-watchdog.sh
#!/usr/bin/env bash
set -euo pipefail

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
COOLDOWN=1800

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
    rm -f "${STATE_FILE}"
fi
EOF
```

### 2. Pasang Skrip Backup Harian (`~/.hermes`, `9Router`, `Vaultwarden`, `n8n`, `AdGuard Home` + `rclone`)
Salin skrip lengkap [backup-homeserver.sh](../ubuntu/scripts/backup-homeserver.sh) langsung dari repositori (otomatis melakukan snapshot aman SQLite untuk `9Router`, `Vaultwarden`, dan `n8n`, serta menyalin `~/.hermes` dan `AdGuardHome.yaml` bila tersedia):
```bash
cp ~/poco-f4-homeserver/ubuntu/scripts/backup-homeserver.sh ~/scripts/backup-homeserver.sh
chmod +x ~/scripts/backup-homeserver.sh
```
*(Opsional untuk upload otomatis ke Google Drive: jalankan `rclone config`, buat remote bernama `gdrive` -> pilih Google Drive. Untuk otomatisasi tambahan **Obsidian Second Brain** dan **Voice-to-Agent**, lihat [ai_ecosystem_guide.md](ai_ecosystem_guide.md)).*

### 3. Pasang Skrip Pemeliharaan Mingguan Docker
Pasang skrip [docker-maintenance.sh](../ubuntu/scripts/docker-maintenance.sh):
```bash
cp ~/poco-f4-homeserver/ubuntu/scripts/docker-maintenance.sh ~/scripts/docker-maintenance.sh
chmod +x ~/scripts/docker-maintenance.sh
```

### 4. Beri Izin Eksekusi & Daftarkan ke `cron`
```bash
chmod +x ~/scripts/*.sh

(crontab -l 2>/dev/null; cat <<'EOF'
# Cek suhu & status listrik setiap 10 menit
*/10 * * * * /home/server/scripts/battery-watchdog.sh
# Backup otomatis ~/.hermes, SQLite 9Router/Vaultwarden/n8n, & AdGuard Home setiap hari jam 03:00 WIB
0 3 * * * /home/server/scripts/backup-homeserver.sh >> /home/server/logs/backup.log 2>&1
# Bersihkan cache & image Docker lama setiap Minggu jam 04:00 WIB
0 4 * * 0 /home/server/scripts/docker-maintenance.sh >> /home/server/logs/docker-maintenance.log 2>&1
EOF
) | crontab -

crontab -l
```

---

## Tahap 8: Checklist Verifikasi Akhir

Jalankan seluruh pengujian ini setelah selesai setup untuk memastikan home server 100% setara Mini PC:

```bash
# 1. Cek seluruh layanan systemd aktif
sudo systemctl status ssh docker tailscaled cron hermes-gateway hermes-webui poco-panel --no-pager

# 2. Cek container Docker sehat
docker ps

# 3. Cek endpoint lokal
curl -fsS http://127.0.0.1:20128/api/health && echo " -> 9Router OK"
curl -fsS http://127.0.0.1:8787/health && echo " -> Hermes WebUI OK"
curl -fsS http://127.0.0.1:7777/api/health && echo " -> POCO Panel OK"

# 4. Cek mapping HTTPS Tailscale Serve
tailscale serve status

# 5. Tes backup manual sekali
~/scripts/backup-homeserver.sh && ls -lh ~/backups/

# 6. Cek kesehatan Hermes Agent
hermes doctor
```

**Tes Lapangan Wajib:**
- [ ] **Tes Riwayat Chat:** Buat 2 sesi berbeda di **Hermes WebUI**, klik kembali sesi pertama -> riwayat muncul utuh dan bisa dilanjutkan.
- [ ] **Tes POCO Panel v2.1:** Buka `https://poco-server.<tailnet>.ts.net:7443` -> pastikan telemetri & **Grafik 24 Jam** tampil, sakelar *Bypass Charging* & `Ki-Profile` merespons, Tab **Hosting** memuat `Caddyfile`, Tab **Berkas** menampilkan direktori & unggah berkas bekerja, dan Tab **Terminal** tersambung via WebSocket.
- [ ] **Tes Luar Wi-Fi (4G/5G):** Matikan Wi-Fi di HP utama, nyalakan Tailscale, buka `https://poco-server.<tailnet>.ts.net` -> kirim pesan ke Hermes Agent.
- [ ] **Tes Cold Reboot:** Reboot POCO F4, biarkan layar mati 2 menit tanpa disentuh -> pastikan WebUI, POCO Panel, 9Router, ZRAM, dan Bypass Charging semuanya otomatis aktif kembali!
