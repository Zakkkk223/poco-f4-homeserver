# POCO Panel — Web Control Center untuk POCO F4 (`munch`) Home Server

**POCO Panel** adalah panel kontrol web (*Progressive Web App*) yang ringan dan *self-hosted* berbasis **FastAPI** + **Vanilla HTML/CSS/JS** (tanpa *build step* Node/npm). Panel ini berjalan di dalam container **Ubuntu 24.04 (Droidspaces)** pada port lokal `127.0.0.1:7777` untuk memantau dan mengontrol seluruh komponen home server POCO F4 Anda dari HP utama maupun laptop.

---

## Fitur Utama

1. **Ringkasan & Akses Cepat (*Quick Launch Hub*)**
   - Telemetri langsung (auto-refresh 3 detik): CPU, Load Average, RAM, ZRAM (algoritma & pemakaian), Storage UFS, trafik jaringan, IP Tailscale/Wi-Fi, uptime, dan versi kernel.
   - Tautan cepat (*Quick Launch*) ke **Hermes WebUI**, **9Router Dashboard**, dan **Uptime Kuma** dengan editor URL Tailnet bawaan.
2. **Daya & Kernel (`Ki-Kernel`)**
   - Pantauan baterai & suhu real-time (kapasitas %, status `Bypass / Charging / Discharging`, suhu °C, tegangan mV, arus mA).
   - Kontrol langsung node `Ki-Kernel`: **Hardware Bypass Charging** (`/proc/bypass_charging`), **Fast Charge** (`/proc/fast_charge`), dan **Ki-Profile** (`0` Hemat Daya, `1` Seimbang, `2` Performa pada `/proc/ki_profile`).
   - Pengaturan batas penjaga baterai (*Power Guard*) serta konfigurasi **Alert Telegram** (`~/.config/poco-watchdog.env`).
3. **Layanan Systemd & Container Docker**
   - Status & kontrol `Start` / `Restart` / `Stop` untuk 6 layanan systemd utama (`hermes-webui`, `hermes-gateway`, `docker`, `tailscaled`, `ssh`, `cron`) dan container Docker (`9router`, `uptime-kuma`, dll.).
   - Tombol satu klik untuk **Update Stack Docker** dan **Bersihkan Cache Docker** (*prune*).
4. **Backup, Log Langsung & Pemeliharaan**
   - Daftar arsip backup `~/backups/poco-homeserver-*.tar.gz`, status `rclone`, serta tombol **Backup Sekarang**.
   - **Live Log Viewer** untuk `hermes-webui`, `hermes-gateway`, `9router`, `uptime-kuma`, `backup`, `docker-maintenance`, dan `poco-panel`.
   - Utilitas cepat: **Hermes Doctor**, **Update Hermes**, dan **Reboot Server** (dengan modal konfirmasi eksplisit).

---

## Menjalankan Mode Demo di PC (Pratinjau / Pengembangan)

Mode demo mensimulasikan telemetri POCO F4 (Snapdragon 870 8GB/256GB) di memori sehingga seluruh tombol, sakelar, log, dan aksi dapat dicoba tanpa perangkat Android:

```bash
cd poco-f4-homeserver/panel
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt

POCO_PANEL_DEMO=1 .venv/bin/uvicorn app:app --host 127.0.0.1 --port 7777
```

Buka browser di PC ke `http://127.0.0.1:7777`. Indikator **Mode Demo** akan tampil di header panel.

---

## Deploy di POCO F4 (Ubuntu 24.04 Droidspaces)

1. **Salin folder `panel/` dari PC ke POCO F4** (pastikan Tailscale & SSH port `2222` sudah aktif):
   ```bash
   scp -P 2222 -r poco-f4-homeserver/panel server@poco-server:~/poco-panel
   ```
2. **Masuk lewat SSH dan jalankan skrip instalasi idempoten**:
   ```bash
   ssh -p 2222 server@poco-server
   cd ~/poco-panel
   chmod +x install-panel.sh
   bash install-panel.sh
   ```
   Skrip `install-panel.sh` akan otomatis:
   - Membuat virtual environment `.venv` dan menginstall dependensi dari `requirements.txt`.
   - Memasang unit systemd `/etc/systemd/system/poco-panel.service` (`127.0.0.1:7777`, user `server`).
   - Membuat aturan sudoers terbatas `/etc/sudoers.d/poco-panel` (divalidasi dengan `visudo -cf`).
   - Mengaktifkan & menjalankan `poco-panel.service`, lalu mengecek `http://127.0.0.1:7777/api/health`.

3. **Verifikasi manual (opsional)**:
   ```bash
   sudo systemctl status poco-panel --no-pager
   curl -fsS http://127.0.0.1:7777/api/health
   ```

---

## Ekspos HTTPS Privat via Tailscale Serve

Ekspos POCO Panel secara aman melalui HTTPS privat pada port `7443` (sehingga tidak bentrok dengan Hermes WebUI `:443`, 9Router `:8443`, dan Uptime Kuma `:9443`):

```bash
sudo tailscale serve --bg --https=7443 http://127.0.0.1:7777
tailscale serve status
```

Setelah aktif, buka di browser HP utama atau laptop (dengan Tailscale menyala):

```text
https://poco-server.<tailnet>.ts.net:7443
```

> **Tip PWA:** Di browser HP utama (Chrome/Safari), pilih **Add to Home Screen** agar POCO Panel dapat dibuka layaknya aplikasi native layar penuh.

---

## Catatan Keamanan

- **Bind Lokal Saja (`127.0.0.1:7777`):** Panel tidak pernah mendengarkan antarmuka publik/Wi-Fi. Seluruh akses jarak jauh dienkripsi end-to-end melalui **Tailscale Serve HTTPS** (hanya perangkat di Tailnet Anda yang bisa membuka).
- **Sudoers Berbasis Allowlist Ketat:** `/etc/sudoers.d/poco-panel` *tidak* memberikan `NOPASSWD: ALL`. Hak akses `server` hanya dibatasi pada `systemctl start|stop|restart` untuk 6 unit allowlisted (`hermes-webui`, `hermes-gateway`, `docker`, `tailscaled`, `ssh`, `cron`), baca/tulis `/proc/bypass_charging`, `/proc/fast_charge`, `/proc/ki_profile`, dan perintah `reboot`.
- **Anti Command Injection:** Backend menjalankan perintah dengan argumen terpisah (`shell=False`), validasi allowlist ketat untuk unit/sumber log/aksi, serta konfirmasi eksplisit (`{"confirm": true}`) sebelum `reboot`.
- **Kredensial Telegram Aman:** Token bot Telegram disimpan di `~/.config/poco-watchdog.env` (`chmod 600`) dan tidak pernah dikembalikan oleh endpoint `GET /api/power/config`.
- **Proteksi Password Opsional:** Jika ingin lapisan login tambahan di atas Tailscale, buat file `/home/server/.config/poco-panel.env` (`chmod 600`):
  ```bash
  printf 'POCO_PANEL_PASSWORD="GantiDenganPasswordKuatAnda"\n' > ~/.config/poco-panel.env
  chmod 600 ~/.config/poco-panel.env
  sudo systemctl restart poco-panel
  ```
