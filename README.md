# POCO F4 (`munch`) 24/7 Home Server + POCO Panel v2

Kumpulan skrip otomatisasi, konfigurasi Docker, panduan lengkap, dan aplikasi kontrol web (**POCO Panel v2**) untuk mengubah **Xiaomi POCO F4 (`munch`, UBL)** menjadi **Home Server Linux ARM64 24/7 setara Mini PC** yang menjalankan:

- **LineageOS 23.2 Official Vanilla (tanpa GApps)** + **`Ki-Kernel` (AOSP)** (*Hardware Bypass Charging 45%–55%*, ZRAM ZSTD 3 GiB, Google BBRv3, WireGuard, & dukungan Docker/Droidspaces)
- **Ubuntu 24.04 LTS ARM64 (`Droidspaces-OSS`)** dengan **`systemd` asli (PID 1)** & *Run at Boot*
- **Docker Engine + Docker Compose Multi-Profile**:
  - **Default Core:** **`9Router`** (AI Gateway + Auto-Fallback + Token Saver) & **`Uptime Kuma`** (Monitoring) pada network `ai-net`
  - **Profile `hosting`:** **`Caddy` Reverse Proxy + `Cloudflare Tunnel`** terisolasi di network `public-edge` untuk hosting website publik
  - **Profile `automation` (AI Ecosystem):** **`n8n`** terhubung langsung ke `http://9router:20128/v1` + 2 template workflow JSON siap pakai, sinkronisasi **Obsidian Second Brain** (`obsidian-sync.sh`), dan **Voice-to-Agent Whisper** (`voice-transcribe.sh`)
  - **Profile `homelab` (Layanan Harian):** **`AdGuard Home`** (DNS Ad-Blocker rumah), **`Vaultwarden`** (Password Manager Rust), & **`Stirling PDF`** (Suite olah PDF privat)
- **Hermes Agent (`hermes-gateway`)** + **`Hermes WebUI`** (antarmuka web 3-panel ala Antigravity dengan riwayat percakapan yang bisa diklik kembali)
- **POCO Panel v2.1** (`panel/`) — Web Control Panel ringan berbasis **Rust (`Axum`) single binary (~6–12 MB RAM)** dengan frontend PWA tertanam langsung: **Grafik Historis 24 Jam (SVG)**, **Tab Berkas (File Manager bawaan tanpa container Docker FileBrowser terpisah)**, **Web Terminal Interaktif (WebSocket PTY)**, **Tab Hosting (Editor `Caddyfile` & Cloudflare Tunnel)**, **Auto-Update Binary dari GitHub**, Quick Launch Hub lengkap, dan GitHub Actions CI (`aarch64` & `x86_64`)
- **Orca Remote Server (Tanpa Tailscale)** — Akses workspace & agen **Orca** dari mana saja (4G/5G / beda jaringan) melalui **Cloudflare Tunnel + Caddy (`wss://` + NaCl E2EE)** atau **Cloudflare Access Zero Trust (`cloudflared access tcp`)** tanpa port forwarding router
- **Tailscale Serve HTTPS** — Akses aman seluruh layanan dari luar jaringan Wi-Fi (4G/5G) tanpa beli domain dan tanpa port forwarding router

---

## Struktur Repositori

```text
poco-f4-homeserver/
├── .github/workflows/
│   └── build-panel.yml                 # CI otomatis: cargo test + build binary aarch64 (POCO F4) & x86_64
├── android/
│   └── 99-poco-server.sh               # Boot script Android: Bypass Charging 45-55%, ZRAM ZSTD 3GB, Anti-Doze, WakeLock
├── docs/
│   ├── flashing_poco_f4_munch.md       # Panduan step-by-step flashing LineageOS 23.2 Vanilla + Ki-Kernel
│   ├── setup_server_poco_f4.md         # Panduan lengkap setup Ubuntu, Docker, 9Router, Hermes, POCO Panel, & Tailscale
│   ├── ai_ecosystem_guide.md           # Panduan AI Ecosystem: n8n + 9Router, Obsidian Second Brain, & Voice-to-Agent
│   ├── homelab_services_guide.md       # Panduan Homelab: AdGuard Home, Vaultwarden, Stirling PDF, & estimasi RAM 8GB
│   └── setup_orca_remote.md            # Panduan akses Orca Remote Server dari mana saja tanpa Tailscale (Cloudflare Tunnel)
├── panel/                              # POCO Panel v2.1 — Web Control Center (Rust / Axum Single Binary + Embedded PWA)
│   ├── Cargo.toml
│   ├── .cargo/config.toml              # Konfigurasi linker cross-compile aarch64-unknown-linux-gnu
│   ├── src/                            # main.rs, lib.rs, models.rs, drivers.rs, files.rs (File Manager), metrics.rs (24h), pty.rs (Web Terminal)
│   ├── static/                         # HTML, CSS, JS, PWA manifest & icon (tertanam otomatis saat compile)
│   ├── tests/api_tests.rs              # Integration tests Rust (keamanan, allowlist, auth, File Manager, WS PTY, API v2.1)
│   ├── install-panel.sh                # One-click installer binary Rust di Ubuntu Droidspaces
│   ├── poco-panel.service
│   └── README.md
└── ubuntu/
    ├── .env.example                    # Template variabel 9Router, Cloudflare Tunnel, n8n, & Vaultwarden
    ├── setup-ubuntu.sh                 # Installer otomatis Ubuntu 24.04 (OpenSSH, iptables-legacy, Docker, Tailscale)
    ├── docker-compose.yml              # Stack Core + profiles: 'hosting', 'automation' (n8n), 'homelab'
    ├── caddy/Caddyfile                 # Konfigurasi reverse proxy & static hosting Caddy
    ├── sites/default/index.html        # Halaman uji default untuk Caddy + Cloudflare Tunnel
    ├── hermes-webui.service            # Unit systemd Hermes WebUI
    ├── orca-server.service             # Unit systemd Orca Remote Server (headless, --no-pairing, --refuse-public)
    ├── n8n-workflows/
    │   ├── morning-briefing-9router.json   # Workflow n8n: Briefing pagi 07:00 WIB via 9Router -> Telegram
    │   └── website-health-alert.json       # Workflow n8n: Monitor HTTP tiap 15 menit -> Alert Telegram
    └── scripts/
        ├── battery-watchdog.sh         # Cron alert suhu >= 40°C & mati lampu ke Telegram
        ├── backup-homeserver.sh        # Cron backup harian ~/.hermes, 9Router, Vaultwarden, n8n, & AdGuard (+ rclone)
        ├── docker-maintenance.sh       # Cron prune mingguan Docker
        ├── obsidian-sync.sh            # Cron sinkronisasi Git dua arah aman untuk Obsidian vault ~/second-brain
        ├── setup-orca-remote.sh        # Setup idempoten Orca Remote Server tanpa Tailscale (Cloudflare Tunnel / Zero Trust)
        └── voice-transcribe.sh         # Helper Groq/OpenAI Whisper voice-to-text untuk Hermes Agent
```

---

## Alur Pemakaian Cepat

1. **Flashing ROM & Kernel:** Ikuti [docs/flashing_poco_f4_munch.md](docs/flashing_poco_f4_munch.md) dari PC.
2. **Setup Server di POCO F4:** Setelah Ubuntu 24.04 (`Droidspaces`) menyala, clone repositori ini langsung di dalam POCO F4 lalu ikuti [docs/setup_server_poco_f4.md](docs/setup_server_poco_f4.md):
   ```bash
   git clone https://github.com/Zakkkk223/poco-f4-homeserver.git ~/poco-f4-homeserver
   ```
3. **Jalankan Stack Docker (Pilih Profile Sesuai Kebutuhan):**
   ```bash
   cd ~/poco-f4-homeserver/ubuntu
   cp -n .env.example .env && chmod 600 .env

   # Mode standar (9Router + Uptime Kuma):
   docker compose up -d

   # Mode hosting publik (isi CLOUDFLARE_TUNNEL_TOKEN di .env):
   docker compose --profile hosting up -d

   # Mode AI Automation (n8n terhubung ke 9Router via ai-net):
   docker compose --profile automation up -d

   # Mode Homelab (AdGuard Home + Vaultwarden + Stirling PDF):
   docker compose --profile homelab up -d

   # Atau aktifkan semua profile sekaligus:
   docker compose --profile hosting --profile automation --profile homelab up -d
   ```
   Lihat panduan lanjutan di [docs/ai_ecosystem_guide.md](docs/ai_ecosystem_guide.md) dan [docs/homelab_services_guide.md](docs/homelab_services_guide.md).
4. **Jalankan POCO Panel v2.1 (Mode Demo di PC atau Live di POCO F4):** Lihat [panel/README.md](panel/README.md).
   ```bash
   cd ~/poco-f4-homeserver/panel
   ./install-panel.sh
   ```
5. **Peta Port HTTPS Privat via Tailscale Serve (Akses dari Rumah maupun 4G/5G):**

   | Port Tailscale HTTPS | Layanan | Target Lokal | Profile / Unit |
   | :--- | :--- | :--- | :--- |
   | `:443` (default) | **Hermes WebUI** (Chat & Riwayat Percakapan) | `127.0.0.1:8787` | `systemd` (`hermes-webui`) |
   | `:7443` | **POCO Panel v2.1** (Kontrol Hardware, Hosting, Berkas, Terminal) | `127.0.0.1:7777` | `systemd` (`poco-panel`) |
   | `:8443` | **9Router Dashboard** (`/dashboard`) | `127.0.0.1:20128` | Docker default |
   | `:9443` | **Uptime Kuma** (Monitoring 24/7) | `127.0.0.1:3001` | Docker default |
   | `:5443` | **n8n** (AI Workflow Automation) | `127.0.0.1:5678` | Docker `--profile automation` |
   | `:3443` | **AdGuard Home** (DNS Ad-Blocker) | `127.0.0.1:3080` | Docker `--profile homelab` |
   | `:8243` | **Vaultwarden** (Password Manager) | `127.0.0.1:8222` | Docker `--profile homelab` |
   | `:8043` | **Stirling PDF** (Alat Olah PDF Privat) | `127.0.0.1:8082` | Docker `--profile homelab` |
6. **Akses Orca Remote Server dari Mana Saja (Tanpa Tailscale):** Ikuti [docs/setup_orca_remote.md](docs/setup_orca_remote.md) dan jalankan:
   ```bash
   cd ~/poco-f4-homeserver
   bash ubuntu/scripts/setup-orca-remote.sh --domain orca-7k9x.domainanda.com
   ```
