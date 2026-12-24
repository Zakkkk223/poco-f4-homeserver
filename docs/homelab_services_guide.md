# Panduan Layanan Homelab Harian di POCO F4 Home Server

Profile Docker **`homelab`** di [ubuntu/docker-compose.yml](../ubuntu/docker-compose.yml) menyediakan tiga layanan harian super ringan yang native ARM64 dan sangat berguna untuk seluruh perangkat di rumah:

1. **AdGuard Home** — Pemblokir iklan & *tracker* tingkat DNS untuk seluruh Wi-Fi rumah (HP, Smart TV, laptop).
2. **Vaultwarden** — Password Manager pribadi berbasis Rust (100% kompatibel dengan aplikasi resmi **Bitwarden** di Android, iOS, Desktop, & ekstensi browser).
3. **Stirling PDF** — Suite 50+ alat olah PDF lokal privat (gabung, pisah, kompres, tanda tangan, konversi, OCR) tanpa pernah mengunggah dokumen sensitif ke situs pihak ketiga.

---

## Persiapan & Aktivasi Profile `homelab`

Di sesi SSH `server@poco-server`:

```bash
cd ~/poco-f4-homeserver/ubuntu
cp -n .env.example .env && chmod 600 .env
nano .env
```

Pastikan variabel berikut sudah disesuaikan dengan domain Tailscale Anda:
```env
VAULTWARDEN_SIGNUPS_ALLOWED=true
VAULTWARDEN_DOMAIN=https://poco-server.<tailnet-anda>.ts.net:8243
```

> [!WARNING]
> **Sebelum menyalakan `adguardhome`**, pastikan port **53** di Ubuntu tidak dipakai oleh `systemd-resolved` (lihat Bagian 1A di bawah). Jika port 53 masih terpakai, container `adguardhome` akan gagal start dengan error `bind: address already in use`.

Jalankan seluruh layanan homelab:
```bash
docker compose --profile homelab up -d
docker ps --filter name='adguardhome|vaultwarden|stirling-pdf'
```

Atau jalankan semua stack sekaligus (Core + Hosting + Automation + Homelab):
```bash
docker compose --profile hosting --profile automation --profile homelab up -d
```

---

## 1. AdGuard Home (DNS Ad-Blocker Seluruh Rumah)

### A. Bebaskan Port 53 dari `systemd-resolved` (Jika Bentrok)
Cek terlebih dahulu apakah port 53 sedang digunakan:
```bash
sudo ss -tulpn | grep ':53 ' || echo "Port 53 bebas!"
```

Jika terlihat `systemd-resolved` memakai `127.0.0.53:53`, matikan *stub listener*-nya secara aman:
```bash
sudo mkdir -p /etc/systemd/resolved.conf.d
sudo tee /etc/systemd/resolved.conf.d/adguardhome.conf >/dev/null <<'EOF'
[Resolve]
DNS=1.1.1.1 8.8.8.8
DNSStubListener=no
EOF

sudo ln -sf /run/systemd/resolve/resolv.conf /etc/resolv.conf
sudo systemctl reload-or-restart systemd-resolved

# Verifikasi port 53 sudah kosong
sudo ss -tulpn | grep ':53 ' || echo "Port 53 sekarang bebas!"
```

### B. Wizard Setup Awal & Tailscale Serve (`:3443`)
1. Dari PC, buat SSH tunnel sementara untuk membuka wizard setup pertama kali (`port 3000`):
   ```bash
   ssh -p 2222 -L 3000:127.0.0.1:3000 server@poco-server
   ```
2. Buka `http://localhost:3000` di browser PC:
   - **Admin Web Interface:** biarkan port **`80`** (karena di Docker sudah dipetakan ke `127.0.0.1:3080`).
   - **DNS Server:** biarkan port **`53`** (`All interfaces`).
   - Buat username & password admin AdGuard Home yang kuat → klik **Finish**.
3. Ekspos dashboard AdGuard Home lewat Tailscale Serve HTTPS (port `3443`):
   ```bash
   sudo tailscale serve --bg --https=3443 http://127.0.0.1:3080
   ```
   Akses dashboard kapan saja di `https://poco-server.<tailnet-anda>.ts.net:3443`.

### C. Arahkan DNS Router Wi-Fi Rumah ke POCO F4
1. Pastikan POCO F4 sudah mendapat **DHCP Reservation / Static IP** di router Wi-Fi rumah (misal `192.168.1.50`).
2. Masuk ke halaman admin router Wi-Fi rumah → menu **LAN / DHCP Settings**.
3. Isi **Primary DNS** dengan IP statis POCO F4 (`192.168.1.50`).
4. **Tips:** Untuk **Secondary DNS**, biarkan kosong atau isi DNS fallback (misal `1.1.1.1`) jika Anda ingin internet tetap jalan saat POCO F4 sedang reboot *(catatan: beberapa router akan menyeimbangkan trafik ke Secondary DNS sehingga sebagian iklan bisa lolos jika diisi)*.
5. Rekomendasi **Filters → DNS blocklists** yang ringan untuk POCO F4:
   - *AdGuard DNS filter* (bawaan)
   - *OISD Blocklist Small* (`https://small.oisd.nl/`)

---

## 2. Vaultwarden (Password Manager Pribadi)

Vaultwarden ditulis dalam Rust (~25–45 MB RAM) dan **mewajibkan HTTPS** agar Web Crypto API di browser dan aplikasi Bitwarden bisa login.

### A. Aktifkan HTTPS Tailscale Serve (`:8243`)
```bash
sudo tailscale serve --bg --https=8243 http://127.0.0.1:8222
```

### B. Buat Akun & Kunci Pendaftaran (WAJIB!)
1. Buka `https://poco-server.<tailnet-anda>.ts.net:8243` dari browser HP/PC (Tailscale aktif).
2. Klik **Create Account** dan buat akun utama Anda dengan **Master Password** yang sangat kuat & mudah Anda ingat (catat cadangannya di tempat aman offline!).
3. **SEGERA MATIKAN PENDAFTARAN PUBLIK** agar tidak ada pihak lain yang bisa membuat akun:
   ```bash
   cd ~/poco-f4-homeserver/ubuntu
   sed -i 's/^VAULTWARDEN_SIGNUPS_ALLOWED=.*/VAULTWARDEN_SIGNUPS_ALLOWED=false/' .env
   docker compose --profile homelab up -d vaultwarden
   ```
4. Pasang aplikasi resmi **Bitwarden** di HP Android/iOS & ekstensi browser PC → di layar login pilih **Self-hosted** → masukkan Server URL:
   ```text
   https://poco-server.<tailnet-anda>.ts.net:8243
   ```

> [!IMPORTANT]
> Database Vaultwarden (`vaultwarden-data/db.sqlite3`), kunci RSA, dan lampirannya otomatis di-snapshot dengan aman oleh skrip harian [backup-homeserver.sh](../ubuntu/scripts/backup-homeserver.sh). Sangat disarankan mengaktifkan upload `rclone` ke Google Drive agar brankas sandi Anda punya salinan offsite.

---

## 3. Stirling PDF (Alat Olah PDF Lokal Privat)

Stirling PDF menyediakan 50+ fitur pengolahan PDF (*merge, split, compress, rotate, watermark, sign, convert image/PDF, redact*) yang diproses 100% lokal di POCO F4.

### A. Aktifkan HTTPS Tailscale Serve (`:8043`)
```bash
sudo tailscale serve --bg --https=8043 http://127.0.0.1:8082
```
Buka `https://poco-server.<tailnet-anda>.ts.net:8043` dari browser HP/PC saat butuh mengolah dokumen PDF.

### B. Tips Hemat RAM
Stirling PDF memakai runtime Java sehingga saat idle memakan ~180–280 MB RAM (dibatasi limit Docker `384M`). Jika jarang digunakan harian, Anda bisa mematikannya sewaktu-waktu langsung dari tab **Layanan** di **POCO Panel** (atau via CLI `docker stop stirling-pdf`) dan menyalakannya lagi hanya saat diperlukan.

---

## 4. Tabel Estimasi Total Penggunaan RAM di POCO F4 (8 GB RAM + 3 GiB ZRAM ZSTD)

Dengan kombinasi **8 GB LPDDR5** + **3 GiB ZRAM ZSTD (`Ki-Kernel`)**, kapasitas memori efektif POCO F4 sangat lega bahkan bila seluruh layanan dinyalakan bersamaan:

| Komponen / Layanan | Profile Docker | Estimasi RAM Idle | Batas Limit (`deploy`) | Catatan |
| :--- | :--- | ---: | ---: | :--- |
| **Android LineageOS 23.2 Vanilla** | Host Android | ~1.300 MB | — | Tanpa GApps, layar mati, Anti-Doze aktif |
| **Ubuntu 24.04 (`Droidspaces`) + `systemd` + `dockerd` + `tailscaled`** | Host Linux | ~320 MB | — | Runtime dasar container & VPN |
| **POCO Panel v2** (`Rust / Axum`) | `systemd` | ~10 MB | — | Single binary, termasuk Web Terminal & 24h metrics |
| **Hermes Agent (`gateway`) + `Hermes WebUI`** | `systemd` | ~220 MB | — | AI Agent workspace & Telegram gateway |
| **`9Router`** | Default | ~350 MB | `1024M` | AI Gateway + Auto-Fallback + Token Saver |
| **`Uptime Kuma`** | Default | ~110 MB | `256M` | Monitoring layanan 24/7 |
| **`Caddy` + `cloudflared`** | `hosting` | ~65 MB | `128M` + `128M` | Reverse proxy + Cloudflare Tunnel (`public-edge`) |
| **`n8n`** | `automation` | ~210 MB | `384M` | Workflow automation (`ai-net` -> `9Router`) |
| **`AdGuard Home`** | `homelab` | ~55 MB | `128M` | DNS Ad-Blocker jaringan rumah |
| **`Vaultwarden`** | `homelab` | ~35 MB | `96M` | Password Manager Rust native |
| **`Stirling PDF`** | `homelab` | ~220 MB | `384M` | Alat olah PDF lokal (opsional nyalakan saat perlu) |
| **TOTAL (Core + Hosting)** | Default + `hosting` | **~2.375 MB (~2,4 GB)** | — | **Sisa > 5,4 GB RAM bebas!** |
| **TOTAL FULL STACK (Semua Aktif)** | Semua Profile | **~2.895 MB (~2,9 GB)** | — | **Masih tersisa ~5 GB RAM fisik + 3 GiB ZRAM!** |

> [!TIP]
> Pantau tren penggunaan RAM, CPU, dan suhu baterai secara real-time maupun historis **24 Jam** langsung dari tab **Ringkasan** di **POCO Panel** (`https://poco-server.<tailnet-anda>.ts.net:7443`).
