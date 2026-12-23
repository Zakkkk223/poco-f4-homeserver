# POCO Panel — Web Control Center (Rust / Axum)

Panel kontrol web ringan (*self-hosted*, **1 file binary Rust tunggal** dengan frontend PWA tertanam langsung di dalam binary, pemakaian RAM **~6–12 MB**) untuk **POCO F4 (`munch`) Home Server** (`LineageOS 23.2` + `Ki-Kernel` + `Droidspaces` Ubuntu 24.04 + Docker + `9Router` + `Hermes Agent & WebUI` + `Tailscale`).

---

## Fitur Utama

- **Ringkasan Real-Time:** CPU, RAM, ZRAM (`zstd`), Storage UFS, Jaringan, status daya/suhu, serta **Akses Cepat** ke *Hermes WebUI* (`:443`), *9Router Dashboard* (`:8443`), dan *Uptime Kuma* (`:9443`).
- **Daya & Kernel (`Ki-Kernel`):** Saklar **Hardware Bypass Charging** (`/proc/bypass_charging`), **Fast Charge** (`/proc/fast_charge`), pemilih **Ki-Profile** (`0` Hemat Daya, `1` Seimbang, `2` Performa), serta konfigurasi batas cas & alert Telegram (`~/.config/poco-watchdog.env` `chmod 600`).
- **Layanan & Docker:** Kontrol `start / stop / restart` dan log cepat untuk 6 unit `systemd` ter-allowlist serta seluruh container Docker (`9router`, `uptime-kuma`, `caddy`, `cloudflared`), plus **Update Stack** & **Docker Prune**.
- **Backup & Log:** Daftar arsip `~/backups/`, tombol **Backup Sekarang**, **Live Log Viewer** (`hermes-webui`, `hermes-gateway`, `9router`, `uptime-kuma`, `caddy`, `cloudflared`, `backup`, `docker-maintenance`, `poco-panel`), **Hermes Doctor**, **Update Hermes**, dan **Reboot** dengan modal konfirmasi.
- **PWA Ready:** Tampilan dark graphite responsif desktop & mobile, siap di-*Add to Home Screen* di HP utama.

---

## 1. Uji Coba Cepat di PC (Mode Demo)

```bash
cd panel
POCO_PANEL_DEMO=1 cargo run
# Buka di browser: http://127.0.0.1:7777
```

Jalankan suite pengujian otomatis:
```bash
cargo test
```

---

## 2. Cross-Compile untuk POCO F4 (`aarch64`)

### Opsi A: Otomatis lewat GitHub Actions (Paling Praktis)
Setiap push ke branch `main`, workflow `.github/workflows/build-panel.yml` otomatis menjalankan `cargo test` dan mengompilasi artefak siap pakai **`poco-panel-linux-aarch64`** (bisa langsung diunduh dari tab **Actions** di GitHub).

### Opsi B: Cross-Compile dari PC Linux (Ubuntu/Debian/WSL2)
```bash
rustup target add aarch64-unknown-linux-gnu
sudo apt-get install -y gcc-aarch64-linux-gnu

cd panel
cargo build --release --target aarch64-unknown-linux-gnu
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

- Default hanya bind di `127.0.0.1:7777` (jangan pernah buka port `7777` ke publik lewat Cloudflare Tunnel/router).
- Seluruh eksekusi perintah menggunakan `Command::new(...)` tanpa shell (`shell=False`) dengan *allowlist* ketat dan file `/etc/sudoers.d/poco-panel` terbatas (divalidasi `visudo -cf`).
- Password login opsional dapat diaktifkan di `~/.config/poco-panel.env`:
  ```bash
  printf 'POCO_PANEL_PASSWORD="PasswordKuatAnda"\n' > ~/.config/poco-panel.env
  chmod 600 ~/.config/poco-panel.env
  sudo systemctl restart poco-panel
  ```
- Jika ingin mengedit file `static/` di disk tanpa recompile binary, set `POCO_PANEL_STATIC_DIR=/path/ke/static`.
