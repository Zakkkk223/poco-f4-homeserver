# POCO Panel v2 — Web Control Center (Rust / Axum)

Panel kontrol web ringan (*self-hosted*, **1 file binary Rust tunggal** dengan frontend PWA tertanam langsung di dalam binary, pemakaian RAM **~6–12 MB**) untuk **POCO F4 (`munch`) Home Server** (`LineageOS 23.2` + `Ki-Kernel` + `Droidspaces` Ubuntu 24.04 + Docker + `9Router` + `Hermes Agent & WebUI` + `AI Ecosystem` + `Homelab Services` + `Tailscale`).

---

## Fitur Utama (v2.1)

- **Ringkasan Real-Time & Grafik Historis 24 Jam:** Pemantauan CPU, RAM, ZRAM (`zstd`), Storage UFS, Jaringan, status daya/suhu, lengkap dengan **Grafik SVG Tren 24 Jam** (`1J` / `6J` / `24J` tanpa library eksternal, tersimpan di `~/.config/poco-metrics-history.json`) untuk **Suhu Baterai (°C)**, **CPU (%)**, dan **RAM (%)**.
- **Quick Launch Hub Lengkap:** Akses satu klik ke seluruh layanan Tailscale Serve — **Hermes WebUI** (`:443`), **9Router** (`:8443`), **Uptime Kuma** (`:9443`), serta layanan **AI & Homelab** (**n8n** `:5443`, **AdGuard Home** `:3443`, **Vaultwarden** `:8243`, **Stirling PDF** `:8043`) dengan fitur *Auto-fill Tailnet*.
- **Daya & Kernel (`Ki-Kernel`):** Saklar **Hardware Bypass Charging** (`/proc/bypass_charging`), **Fast Charge** (`/proc/fast_charge`), pemilih **Ki-Profile** (`0` Hemat Daya, `1` Seimbang, `2` Performa), serta konfigurasi batas cas & alert Telegram (`~/.config/poco-watchdog.env` `chmod 600`).
- **Layanan & Docker:** Kontrol `start / stop / restart` dan log cepat untuk unit `systemd` ter-allowlist serta seluruh container Docker (`9router`, `uptime-kuma`, `caddy`, `cloudflared`, `n8n`, `adguardhome`, `vaultwarden`, `stirling-pdf`), plus **Update Stack** & **Docker Prune**.
- **Tab Hosting (`Caddy` + `Cloudflare Tunnel`):** Pantau status `caddy`, `cloudflared`, dan daftar folder situs statis `ubuntu/sites/`, aktifkan/hentikan stack hosting satu klik, **Editor `Caddyfile`** langsung dari browser dengan backup otomatis (`Caddyfile.bak`) dan proteksi anti-ekspose port privat (`7777`, `8787`, `20128`, `3001`, `5678`, `8222`, `3000`), serta **Reload Caddy** tanpa downtime.
- **Tab Berkas (Built-in File Manager — v2.1):** Penjelajah berkas langsung di dalam binary Rust (**tanpa container Docker FileBrowser tambahan**): *drag & drop* multi-file upload dengan bilah progres langsung, *breadcrumb* & pintasan direktori (`Home`, `stacks`, `backups`, `scripts`), pencarian & pengurutan, buat folder/berkas baru, ubah nama/pindah, hapus tunggal & massal (*multi-select*), pratinjau gambar, serta editor teks/kode (`Ctrl+S`) dengan proteksi anti-*path traversal* & blokir berkas sensitif.
- **Tab Terminal (Web Terminal Interaktif):** Sesi terminal interaktif berbasis **WebSocket PTY** (`/api/terminal/ws`) yang membuka `/bin/bash -l` asli di POCO F4 (atau shell simulasi realistis pada mode demo), lengkap dengan riwayat perintah (`ArrowUp`/`ArrowDown`) dan *quick-command chips*.
- **Sistem (Backup, Log & Auto-Update):** Daftar arsip `~/backups/`, tombol **Backup Sekarang**, **Live Log Viewer** (`hermes-webui`, `hermes-gateway`, `9router`, `uptime-kuma`, `caddy`, `cloudflared`, `n8n`, `adguardhome`, `vaultwarden`, `stirling-pdf`, `backup`, `docker-maintenance`, `poco-panel`), **Hermes Doctor**, **Update Hermes**, **Auto-Update Binary POCO Panel** langsung dari GitHub Releases (dengan verifikasi header ELF & modal konfirmasi), serta **Reboot** aman.
- **PWA Ready (7 Tab Responsif):** Tampilan dark graphite presisi untuk desktop & mobile (`390px` tanpa *horizontal overflow*), 100% berjalan offline di dalam binary Rust, siap di-*Add to Home Screen* di HP utama.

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
