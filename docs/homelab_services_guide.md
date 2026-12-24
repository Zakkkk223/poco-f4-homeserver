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

### B. Varian `ultra-lite` & Batas Memori *Userspace*
[ubuntu/docker-compose.yml](../ubuntu/docker-compose.yml) menggunakan image **`docker.stirlingpdf.com/stirlingtools/stirling-pdf:latest-ultra-lite`** (~1,06 GB, tanpa LibreOffice/OCR berat) dengan pembatasan heap JVM di level *userspace* (`JAVA_TOOL_OPTIONS=-Xmx384m`), sehingga jauh lebih ringan dan stabil (~370 MiB aktif) dibandingkan image penuh. Jika jarang digunakan harian, Anda tetap bisa mematikannya sewaktu-waktu dari tab **Layanan** di **POCO Panel** (atau via CLI `docker stop stirling-pdf`) dan menyalakannya lagi hanya saat diperlukan.

> [!CAUTION]
> **Aturan Wajib Kernel `4.19.325-Ki-kernel-v1.6`:** Jangan pernah menetapkan `deploy.resources.limits.memory` (atau `--memory`) pada container Docker di POCO F4 dengan kernel ini. Batas cgroup memory reclaim dapat memicu bug kernel `shrink_node_memcg` (*NULL pointer dereference* → *kernel panic reboot loop*). Pastikan seluruh container berjalan dengan `Memory=0` di cgroup dan gunakan limit *userspace* (`NODE_OPTIONS=--max-old-space-size=512`, `JAVA_TOOL_OPTIONS=-Xmx384m`).

---

## 4. Tabel Penggunaan RAM Terverifikasi di POCO F4 (8 GB RAM + 3 GiB ZRAM ZSTD)

Dengan kombinasi **8 GB LPDDR5** + **3 GiB ZRAM ZSTD (`Ki-Kernel`)**, seluruh 8 container Docker + 2 layanan `systemd` berjalan stabil bersamaan dan masih menyisakan **~3,7 GiB RAM bebas**:

| Komponen / Layanan | Profile Docker | RAM Terukur Stabil | Batas *Userspace* (Cgroup `Memory=0`) | Catatan |
| :--- | :--- | ---: | :--- | :--- |
| **Android LineageOS 23.2 Vanilla** | Host Android | ~1.300 MiB | — | Tanpa GApps, layar mati, Anti-Doze aktif |
| **Ubuntu 24.04 (`Droidspaces`) + `systemd` + `dockerd` + `tailscaled`** | Host Linux | ~320 MiB | — | Runtime dasar container & VPN |
| **POCO Panel** (`Rust / Axum`) | `systemd` | ~10 MiB | — | Single binary, termasuk Web Terminal, Berkas, & 24h metrics |
| **Hermes Agent (`gateway`) + `Hermes WebUI`** | `systemd` | ~200 MiB | — | AI Agent workspace & Telegram gateway |
| **`9Router`** | Default | ~61 MiB | — | AI Gateway + Auto-Fallback + Token Saver |
| **`Uptime Kuma`** | Default | ~95 MiB | — | Monitoring layanan 24/7 |
| **`Caddy` + `cloudflared`** | `hosting` | ~27 MiB | — | Reverse proxy (~10 MiB) + Cloudflare Tunnel (~17 MiB) |
| **`n8n`** | `automation` | ~364 MiB | `NODE_OPTIONS=--max-old-space-size=512` | Workflow automation (`ai-net` -> `9Router`) |
| **`AdGuard Home`** | `homelab` | ~39 MiB | — | DNS Ad-Blocker jaringan rumah (port `53` + `:3080`) |
| **`Vaultwarden`** | `homelab` | ~62 MiB | — | Password Manager Rust (`IP_HEADER=CF-Connecting-IP`) |
| **`Stirling PDF` (`ultra-lite`)** | `homelab` | ~374 MiB | `JAVA_TOOL_OPTIONS=-Xmx384m` | Alat olah PDF lokal ringan |
| **TOTAL FULL STACK (Semua 8 Container + 2 Systemd Aktif)** | Semua Profile | **~3,7 GiB terpakai** | — | **Sisa ~3,7 GiB RAM fisik bebas + 3 GiB ZRAM!** |

> [!TIP]
> Pantau tren penggunaan RAM, CPU, dan suhu baterai secara real-time maupun historis **24 Jam** langsung dari tab **Ringkasan** di **POCO Panel**.
