# POCO Panel v3.2 — Web Control Center (Rust / Axum)

Panel kontrol web ringan (*self-hosted*, **1 file binary Rust tunggal** dengan frontend PWA tertanam langsung di dalam binary, pemakaian RAM **~6–12 MB**, tema **Dark & Light Precision Technical Grid**) untuk **POCO F4 (`munch`) Home Server** (`LineageOS 23.2` + `Ki-Kernel` + `Droidspaces` Ubuntu 24.04 + Docker + `9Router` + `Hermes Agent & WebUI` + `AI Ecosystem` + `Homelab Services` + `Tailscale` / `Cloudflare Tunnel`).

---

## Fitur Utama (v3.2)

- **Ringkasan Real-Time, Grafik Persisten 7 Hari & Pusat Event:** Pemantauan CPU, RAM, ZRAM (`zstd`), Storage UFS, Jaringan, status daya/suhu, lengkap dengan **Grafik SVG Interaktif (`1J` / `6J` / `24J` / `7H`)** yang mendukung hover kursor (PC) & sentuh-geser (*scrubbing* di HP), tersimpan persisten di `~/.config/poco-metrics-history.json`, serta **Lonceng Pusat Event & Notifikasi** (deteksi reboot, suhu tinggi, baterai *discharging*, backup, Docker, & audit login).
- **Quick Launch Hub Lengkap:** Akses satu klik ke seluruh layanan — **Hermes WebUI**, **9Router**, **Uptime Kuma**, **n8n**, **AdGuard Home**, **Vaultwarden**, dan **Stirling PDF** — baik lewat Tailscale Serve maupun domain Cloudflare kustom.
- **Daya & Kernel (`Ki-Kernel`):** Saklar **Hardware Bypass Charging** (`/proc/bypass_charging`), **Fast Charge** (`/proc/fast_charge`), pemilih **Ki-Profile** (`0` Hemat Daya, `1` Seimbang, `2` Performa), serta konfigurasi batas cas & alert Telegram (`~/.config/poco-watchdog.env` `chmod 600`).
- **Layanan, Docker Update/Prune & Mini `htop`:** Kontrol `start / stop / restart`, **Perbarui Container (Pull & Recreate)** per layanan, **Bersihkan Cache/Image (`docker prune`)**, serta **Monitor Resource (`htop` mini)** untuk **CPU/RAM per Container** (dengan indikator **`Aman (Mem=0)`** anti-bug kernel 4.19 `shrink_node_memcg`) dan **Top 12 Proses**.
- **Tab Hosting (`Caddy` + `Cloudflare Tunnel`), Statistik Pengunjung & Wizard Website 1 Klik:** Pantau status `caddy`/`cloudflared`, **Statistik Pengunjung Website** (total kunjungan, pengunjung unik, negara via `Cf-Ipcountry`, IP asli `Cf-Connecting-Ip`, perangkat/browser, manusia vs bot, halaman terpopuler, referer, grafik tren ganda interaktif `24J`/`7H`/`30H`, serta aktivasi log JSON Caddy 1 klik), **Editor `Caddyfile`** anti-port privat, **Reload Caddy**, serta **Wizard "+ Tambah Website Baru"** (`.zip` / `index.html` + mode SPA).
- **Tab Berkas (Built-in File Manager):** Penjelajah berkas langsung di dalam binary Rust (**tanpa container Docker FileBrowser tambahan**): *drag & drop* berkas maupun **seluruh folder**, tombol **Unggah Folder**, **Kompres ke `.zip`** & **Ekstrak `.zip`/`.tar.gz`/`.tar`** (dengan proteksi Zip-Slip & zip-bomb), editor teks (`Ctrl+S`), pratinjau gambar, serta proteksi *path traversal* & blokir berkas sensitif.
- **Tab Terminal (Web Terminal Interaktif):** Sesi terminal interaktif berbasis **WebSocket PTY** (`/api/terminal/ws`) dengan proteksi anti-CSWSH, riwayat perintah, dan tombol bantu mobile.
- **Sistem, Log Streaming, Cron Visual, Port & Keamanan:** **Live Tail Log (SSE)** real-time dengan *Pause/Resume*, filter kata kunci, & **Unduh Log**; **Inspeksi Isi & Unduh Arsip Backup**; **Manajer Jadwal Cron Visual** (tambah/edit pakai preset, toggle, & jalankan langsung); **Inspector Port Aktif (`ss`)**; **Manajemen Sesi Login & Audit Akses** (cabut sesi / keluar semua perangkat); serta **Auto-Update Binary POCO Panel** 1 klik dari GitHub Releases.
- **PWA Ready (7 Tab Responsif + Light/Dark Theme):** Tampilan Precision Technical Grid dengan *hamburger drawer* untuk mobile (`390px`, 0px *horizontal overflow*), 100% berjalan offline di dalam binary Rust.

---

## 1. Uji Coba Cepat di PC (Mode Demo)

```bash
cd panel
POCO_PANEL_DEMO=1 cargo run
# Buka di browser: http://127.0.0.1:7777
```

Jalankan suite pengujian otomatis:
```bash
cargo test --locked
```

---

## 2. Cross-Compile untuk POCO F4 (`aarch64`)

### Opsi A: Otomatis lewat GitHub Actions (Paling Praktis)
Setiap push ke branch `main`, workflow `.github/workflows/build-panel.yml` otomatis menjalankan `cargo test` dan mengompilasi artefak siap pakai **`poco-panel-linux-aarch64`** (bisa langsung diunduh dari tab **Actions** atau di-update langsung lewat tab **Sistem → Auto-Update** saat release tersedia).

### Opsi B: Cross-Compile dari PC Linux (Ubuntu/Debian/WSL2)
```bash
rustup target add aarch64-unknown-linux-gnu
sudo apt-get install -y gcc-aarch64-linux-gnu

cd panel
cargo build --release --locked --target aarch64-unknown-linux-gnu
# Hasil binary siap kirim ke POCO F4:
# target/aarch64-unknown-linux-gnu/release/poco-panel
```

---

## 3. Deploy di POCO F4 (Ubuntu 24.04 Droidspaces)

1. Salin binary `poco-panel` (hasil `aarch64` dari GitHub Actions atau cross-compile) ke `~/poco-f4-homeserver/panel/poco-panel`, **atau** biarkan `install-panel.sh` mengompilasinya langsung di POCO F4 jika `cargo` sudah terpasang.
2. Jalankan installer:
   ```bash
   cd ~/poco-f4-homeserver/panel
   chmod +x install-panel.sh
   ./install-panel.sh
   ```
3. Ekspos HTTPS privat lewat Tailscale Serve:
   ```bash
   sudo tailscale serve --bg --https=7443 http://127.0.0.1:7777
   tailscale serve status
   ```
   Akses dari HP utama / laptop (Tailscale aktif): `https://poco-server.<tailnet-anda>.ts.net:7443`

---

## Keamanan

- Default hanya bind di `127.0.0.1:7777` (jangan pernah buka port `7777` ke publik lewat Cloudflare Tunnel/router; editor `Caddyfile` di Tab Hosting juga memblokir otomatis semua upaya proxy ke port privat).
- Seluruh eksekusi perintah sistem menggunakan `Command::new(...)` tanpa shell (`shell=False`) dengan *allowlist* ketat dan file `/etc/sudoers.d/poco-panel` terbatas (divalidasi `visudo -cf`).
- WebSocket Terminal (`/api/terminal/ws`) dan seluruh endpoint API terlindungi oleh autentikasi token jika `POCO_PANEL_PASSWORD` diaktifkan di `~/.config/poco-panel.env`:
  ```bash
  printf 'POCO_PANEL_PASSWORD="PasswordKuatAnda"\n' > ~/.config/poco-panel.env
  chmod 600 ~/.config/poco-panel.env
  sudo systemctl restart poco-panel
  ```
- Jika ingin mengedit file `static/` di disk tanpa recompile binary, set `POCO_PANEL_STATIC_DIR=/path/ke/static`.
