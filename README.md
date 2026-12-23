# POCO F4 (`munch`) 24/7 Home Server + POCO Panel

Kumpulan skrip otomatisasi, konfigurasi Docker, panduan lengkap, dan aplikasi kontrol web (**POCO Panel**) untuk mengubah **Xiaomi POCO F4 (`munch`, UBL)** menjadi **Home Server Linux ARM64 24/7 setara Mini PC** yang menjalankan:

- **LineageOS 23.2 Official Vanilla (tanpa GApps)** + **`Ki-Kernel` (AOSP)** (*Hardware Bypass Charging 45%–55%*, ZRAM ZSTD 3 GiB, Google BBRv3, WireGuard, & dukungan Docker/Droidspaces)
- **Ubuntu 24.04 LTS ARM64 (`Droidspaces-OSS`)** dengan **`systemd` asli (PID 1)** & *Run at Boot*
- **Docker Engine + Docker Compose**: **`9Router`** (AI Gateway + Auto-Fallback + Token Saver), **`Uptime Kuma`** (Monitoring), serta profile opsional **`hosting`** (**`Caddy` Reverse Proxy + `Cloudflare Tunnel`** terisolasi di network `public-edge` untuk hosting website publik)
- **Hermes Agent (`hermes-gateway`)** + **`Hermes WebUI`** (antarmuka web 3-panel ala Antigravity dengan riwayat percakapan yang bisa diklik kembali)
- **POCO Panel** (`panel/`) — Web Control Panel ringan (FastAPI + Vanilla PWA) untuk memantau & mengontrol suhu, Bypass Charging, Ki-Profile, layanan `systemd`, Docker, log, dan backup dari HP utama
- **Tailscale Serve HTTPS** — Akses aman dari luar jaringan Wi-Fi (4G/5G) tanpa beli domain dan tanpa port forwarding router

---

## Struktur Repositori

```text
poco-f4-homeserver/
├── android/
│   └── 99-poco-server.sh           # Boot script Android: Bypass Charging 45-55%, ZRAM ZSTD 3GB, Anti-Doze, WakeLock
├── docs/
│   ├── flashing_poco_f4_munch.md   # Panduan step-by-step flashing LineageOS 23.2 Vanilla + Ki-Kernel
│   └── setup_server_poco_f4.md     # Panduan lengkap setup Ubuntu, Docker, 9Router, Hermes, POCO Panel, & Tailscale
├── panel/                          # POCO Panel — Web Control Center (FastAPI + Vanilla PWA)
│   ├── app.py
│   ├── system_drivers.py
│   ├── static/                     # HTML, CSS, JS, PWA manifest & icon
│   ├── tests/test_api.py           # 51 automated pytest tests
│   ├── install-panel.sh            # One-click installer di Ubuntu Droidspaces
│   ├── poco-panel.service
│   └── README.md
└── ubuntu/
    ├── .env.example                # Template password 9Router & CLOUDFLARE_TUNNEL_TOKEN
    ├── setup-ubuntu.sh             # Installer otomatis Ubuntu 24.04 (OpenSSH, iptables-legacy, Docker, Tailscale)
    ├── docker-compose.yml          # Stack 9Router + Uptime Kuma (+ profile 'hosting': Caddy & Cloudflare Tunnel)
    ├── caddy/Caddyfile             # Konfigurasi reverse proxy & static hosting Caddy
    ├── sites/default/index.html    # Halaman uji default untuk Caddy + Cloudflare Tunnel
    ├── hermes-webui.service        # Unit systemd Hermes WebUI
    └── scripts/
        ├── battery-watchdog.sh     # Cron alert suhu >= 40°C & mati lampu ke Telegram
        ├── backup-homeserver.sh    # Cron backup harian ~/.hermes & SQLite 9Router (+ rclone)
        └── docker-maintenance.sh   # Cron prune mingguan Docker
```

---

## Alur Pemakaian Cepat

1. **Flashing ROM & Kernel:** Ikuti [docs/flashing_poco_f4_munch.md](docs/flashing_poco_f4_munch.md) dari PC.
2. **Setup Server di POCO F4:** Setelah Ubuntu 24.04 (`Droidspaces`) menyala, clone repositori ini langsung di dalam POCO F4 lalu ikuti [docs/setup_server_poco_f4.md](docs/setup_server_poco_f4.md):
   ```bash
   git clone https://github.com/Zakkkk223/poco-f4-homeserver.git ~/poco-f4-homeserver
   ```
3. **Jalankan Stack Docker:**
   ```bash
   cd ~/poco-f4-homeserver/ubuntu
   cp -n .env.example .env && chmod 600 .env
   # Mode standar (9Router + Uptime Kuma):
   docker compose up -d
   # Mode dengan hosting publik (isi CLOUDFLARE_TUNNEL_TOKEN di .env dulu):
   docker compose --profile hosting up -d
   ```
4. **Jalankan POCO Panel (Mode Demo di PC atau Live di POCO F4):** Lihat [panel/README.md](panel/README.md).
   ```bash
   cd ~/poco-f4-homeserver/panel
   ./install-panel.sh
   ```
5. **Akses dari HP Utama (di Rumah maupun 4G/5G via Tailscale):**
   - **Hermes WebUI (Chat & Riwayat Percakapan):** `https://poco-server.<tailnet-anda>.ts.net`
   - **POCO Panel (Kontrol Hardware & Server):** `https://poco-server.<tailnet-anda>.ts.net:7443`
   - **9Router Dashboard:** `https://poco-server.<tailnet-anda>.ts.net:8443/dashboard`
   - **Uptime Kuma:** `https://poco-server.<tailnet-anda>.ts.net:9443`
