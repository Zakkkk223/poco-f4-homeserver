# Panduan Akses Orca Remote Server dari Mana Saja (Tanpa Tailscale)

Panduan ini menjelaskan cara mengakses **Orca** yang sudah terpasang di **POCO F4 Home Server (Ubuntu 24.04 LTS ARM64 / Droidspaces)** dari luar jaringan rumah (4G/5G, Wi-Fi kantor/kafe, beda jaringan) **tanpa Tailscale** dan **tanpa membuka port router (Port Forwarding)**, memanfaatkan **Cloudflare Tunnel** dan **Caddy** yang sudah tersedia di repositori ini.

---

## Ringkasan Arsitektur & Pilihan Mode

Daemon headless Orca berjalan pada satu listener HTTP + WebSocket di port TCP bawaan **`6768`**. Seluruh RPC, proses pairing, streaming terminal PTY, dan kontrol agen berjalan melalui **WebSocket** (`ws://` lokal → `wss://` di balik TLS Cloudflare) yang dilindungi langsung oleh protokol kriptografi bawaan Orca:
- **NaCl `box` End-to-End Encryption (E2EE)** yang di-pin ke public key server (`publicKeyB64`).
- **Tiket pairing sekali pakai** (*single-use pairing ticket*) yang ditukar menjadi kunci perangkat yang dapat dicabut (*revocable per-device key*).
- **Proteksi anti-abuse bawaan:** koneksi WebSocket yang tidak terautentikasi diputus otomatis dalam **10 detik**, batas maksimal **64 socket unauthenticated** per alamat IP, dan request HTTP biasa mengembalikan `404` (nol endpoint RPC tanpa autentikasi).

Pilih salah satu mode di bawah sesuai kebutuhan Anda:

| Mode | Jalur Koneksi | Kebutuhan Klien | Cocok Untuk |
| :--- | :--- | :--- | :--- |
| **Mode A (Utama — Direkomendasikan)** | Klien (`wss://`) → **Cloudflare Edge (TLS + WAF Geo/Rate-Limit)** → Docker `cloudflared` → Docker `caddy:80` → `172.17.0.1:6768` (`orca-ide`) | **Tanpa daemon tambahan** di PC/laptop klien (langsung Orca Desktop / CLI) | Akses harian dari mana saja (4G/5G/Wi-Fi) dengan setup paling praktis & E2EE penuh |
| **Mode B (Opsional Paranoid Zero-Trust)** | Klien (`ws://127.0.0.1:6768`) → `cloudflared access tcp` (**Cloudflare Access OTP/SSO**) → Docker `cloudflared` (`TCP`) → `172.17.0.1:6768` (`orca-ide`) | Memasang `cloudflared` di laptop/PC klien | Ingin lapisan login **Cloudflare Access (Email OTP / Google / GitHub)** WAJIB sebelum satu paket pun menyentuh port `6768` |
| **Opsional: Orca Mobile Relay** | Aplikasi Orca Mobile → Relay resmi Orca → `orca-ide` di POCO F4 | Akun Orca (`orca-ide auth login`) | Akses cepat dari aplikasi mobile tanpa konfigurasi domain/tunnel tambahan |

---

## Prasyarat & Catatan Penting

1. **Ubuntu 24.04 ARM64 (`Droidspaces`) & Docker** sudah berjalan sesuai [setup_server_poco_f4.md](setup_server_poco_f4.md).
2. **Profile `hosting` (`caddy` + `cloudflared`)** dan domain di **Cloudflare Zero Trust** sudah aktif (atau siap diaktifkan lewat `ubuntu/.env`).
3. **Biner Orca di Linux (`orca-ide`):**
   - Di luar terminal internal Orca, selalu gunakan perintah **`orca-ide`** — **JANGAN** gunakan `/usr/bin/orca` (itu adalah screen reader bawaan GNOME Linux!).
   - Skrip [setup-orca-remote.sh](../ubuntu/scripts/setup-orca-remote.sh) otomatis mendeteksi `orca-ide` (di `PATH`, `/usr/local/bin`, `/opt/orca`, atau `~/.local/bin`) dan memverifikasinya lewat `<bin> serve --help` (memastikan flag `--pairing-address` ada) agar tidak pernah salah memilih `/usr/bin/orca`.
4. **Kompatibilitas Port dengan POCO Panel:**
   - Port **`6768`** tidak termasuk `FORBIDDEN_CADDY_PORTS` (`7777, 8787, 20128, 3001, 5678, 8222, 3000`), sehingga aman dikelola langsung melalui Tab **Hosting** di **POCO Panel v2.1** tanpa bentrok dengan layanan privat lain.

> [!IMPORTANT]
> **Kenapa Mode A & Mode B (Docker) bind ke `172.17.0.1` (`docker0`), bukan `127.0.0.1` atau `0.0.0.0`?**
> - Di Docker Linux, `host.docker.internal:host-gateway` mengarah ke IP gateway bridge **`docker0`** (bawaan **`172.17.0.1`**), **bukan** `127.0.0.1`. Jika Orca bind ke `127.0.0.1`, container `caddy`/`cloudflared` akan mendapat error `connection refused`.
> - Sebaliknya, bind ke `0.0.0.0` akan mengekspos port `6768` ke seluruh jaringan Wi-Fi LAN (`wlan0`).
> - Dengan bind ke **`172.17.0.1`** + flag **`--refuse-public`**, port `6768` tetap terisolasi hanya untuk host & Docker lokal (tidak bisa diakses dari LAN maupun WAN), sekaligus bisa dijangkau lancar oleh container `caddy` dan `cloudflared`.

---

## Mode A (Direkomendasikan): Cloudflare Tunnel + Caddy Tanpa Tailscale

Alur trafik lengkap:
```text
Orca Desktop / CLI (4G/5G / Beda Jaringan)
  └── wss://orca-7k9x.domainanda.com (TLS 1.3 + NaCl box E2EE)
        └── Cloudflare Edge (DDoS + WAF Geo/Country Allowlist + Rate Limit)
              └── Docker cloudflared (outbound-only, nol port router dibuka)
                    └── Docker caddy:80 (reverse_proxy host.docker.internal:6768, flush_interval -1)
                          └── POCO F4 Host 172.17.0.1:6768 (orca-ide serve --supervise --no-pairing --refuse-public)
```

### Langkah 1: Konfigurasi & Aktifkan `orca-server.service` di POCO F4

Masuk ke terminal Ubuntu 24.04 di POCO F4 sebagai user `server`, lalu jalankan skrip setup idempoten [setup-orca-remote.sh](../ubuntu/scripts/setup-orca-remote.sh):

```bash
cd ~/poco-f4-homeserver
chmod +x ubuntu/scripts/setup-orca-remote.sh

# Ganti orca-7k9x.domainanda.com dengan subdomain acak di domain Cloudflare Anda
bash ubuntu/scripts/setup-orca-remote.sh --domain orca-7k9x.domainanda.com
```

> [!TIP]
> Gunakan subdomain yang tidak mudah ditebak (contoh `orca-7k9x.domainanda.com` alih-alih sekadar `orca.domainanda.com`) untuk mengurangi kebisingan *scanner* otomatis di internet.

Skrip ini otomatis melakukan seluruh hal berikut:
- Memverifikasi biner `orca-ide` yang valid (anti `/usr/bin/orca` GNOME).
- Mendeteksi IP gateway `docker0` (umumnya `172.17.0.1`) dan memastikan `ORCA_PAIRING_ADDRESS` diawali `https://` (wajib agar Orca menormalkannya menjadi `wss://...:443`).
- Membuat `~/.config/orca-server.env` dengan izin ketat **`chmod 600`** dan direktori `~/.config/orca` (`chmod 700`), **tanpa** menyetel `ORCA_USER_DATA_PATH` kustom agar daemon systemd dan CLI interaktif otomatis berbagi direktori data yang sama.
- Memasang dan mengaktifkan `/etc/systemd/system/orca-server.service` (berbasis [ubuntu/orca-server.service](../ubuntu/orca-server.service) dengan `KillMode=process`, `--supervise`, `--no-pairing`, dan `--refuse-public`).

### Langkah 2: Aktifkan Blok Reverse Proxy di `ubuntu/caddy/Caddyfile`

Buka [ubuntu/caddy/Caddyfile](../ubuntu/caddy/Caddyfile) (atau lewat Tab **Hosting** di POCO Panel), hapus tanda `#` pada blok **#5 (Orca Remote Server)**, lalu sesuaikan nama subdomainnya:

```caddyfile
http://orca-7k9x.domainanda.com {
	reverse_proxy host.docker.internal:6768 {
		flush_interval -1
		transport http {
			dial_timeout 10s
			keepalive 60s
		}
	}

	header {
		X-Content-Type-Options "nosniff"
		Referrer-Policy "no-referrer"
	}
}
```

> [!NOTE]
> **Jangan tambahkan `encode zstd gzip`** pada blok Orca agar stream WebSocket dan frame biner terminal PTY tidak mengalami buffering atau kompresi ganda. Caddy v2 secara bawaan sudah menangani upgrade `Connection: Upgrade` / `Upgrade: websocket` serta meneruskan `Host` dan `X-Forwarded-*` dengan benar.

Pastikan profile `hosting` menyala dan reload Caddy tanpa downtime:

```bash
cd ~/poco-f4-homeserver/ubuntu
docker compose --profile hosting up -d
docker exec caddy caddy reload --config /etc/caddy/Caddyfile
```

### Langkah 3: Atur Cloudflare Tunnel & Proteksi WAF di Dashboard Cloudflare

1. **Tambahkan Public Hostname di Cloudflare Zero Trust:**
   - Buka **Cloudflare Zero Trust → Networks → Tunnels →** pilih tunnel POCO F4 Anda → tab **Public Hostname → Add a public hostname**.
   - **Subdomain & Domain:** `orca-7k9x.domainanda.com` (harus persis sama dengan di `Caddyfile` dan `--domain`).
   - **Service Type:** `HTTP`
   - **URL:** `caddy:80`
   - Simpan (*Save hostname*).
2. **Aktifkan WebSockets:**
   - Di Cloudflare Dashboard (zone domain Anda) → **Network** → pastikan **WebSockets** berstatus **ON**.
3. **Pasang Proteksi WAF Edge (Sangat Disarankan):**
   - **WAF Custom Rule (Geo/Country Allowlist):** Buat rule untuk `Hostname equals orca-7k9x.domainanda.com` dan `Country is not in {"ID"}` (tambahkan negara lain jika bepergian) → Action: **Block**.
   - **WAF Rate Limiting Rule:** Batasi percobaan koneksi baru ke `orca-7k9x.domainanda.com` (misal maks 30 request / 10 detik per IP).
   - **WAF Skip / Configuration Rule untuk WebSocket non-browser:** Khusus `Hostname equals orca-7k9x.domainanda.com`, pastikan **Bot Fight Mode**, **Under Attack Mode**, dan **JS Challenge** tidak memblokir/menantang handshake WebSocket klien desktop/CLI.

> [!WARNING]
> **JANGAN memasang Cloudflare Access (Email OTP / SSO Web Login) di depan hostname Mode A!**
> Klien Orca Desktop dan CLI membuat koneksi langsung `new ws(endpoint)` tanpa cookie browser maupun header kustom. Jika Cloudflare Access interaktif dipasang di Mode A, Cloudflare akan membalas dengan `HTTP 302` ke halaman login `cloudflareaccess.com` alih-alih `101 Switching Protocols`, sehingga koneksi **pasti gagal**.
>
> Jika Anda menginginkan verifikasi identitas Cloudflare Access (Email OTP / Google / GitHub) **sebelum** paket apa pun mencapai port `6768`, gunakan **Mode B** di bawah ini.

### Langkah 4: Buat Pairing Link On-Demand di POCO F4

Jalankan perintah berikut sebagai user **`server`** di POCO F4 (karena systemd memakai `--no-pairing`, link pairing hanya dibuat saat Anda memintanya):

```bash
orca-ide pair --address https://orca-7k9x.domainanda.com
```

> [!CAUTION]
> - **WAJIB tulis `--address https://...` secara eksplisit!** Jika `--address` dihilangkan, `orca-ide pair` akan mengiklankan alamat bind internal (`172.17.0.1`), bukan domain publik Anda. Jika skema `https://` (atau `wss://`) dihilangkan, alamat menjadi `ws://...:6768` dan gagal lewat Cloudflare Tunnel.
> - **Rahasiakan link `orca://pair?code=...`!** Link tersebut adalah **bearer secret** yang berisi token perangkat & kunci publik. Jangan dibagikan atau disimpan di tempat publik. Jika link lama belum terpakai dan ingin dibatalkan, jalankan:
>   ```bash
>   orca-ide pair --address https://orca-7k9x.domainanda.com --rotate
>   ```

### Langkah 5: Hubungkan dari Mana Saja (4G/5G / Beda Jaringan, Tanpa Tailscale)

- **Via Orca Desktop GUI (Windows / macOS / Linux):**
  1. Buka **Orca** → **Settings → Remote Orca Servers → Add Server**.
  2. Tempel link `orca://pair?code=...` dari Langkah 4 lalu konfirmasi.
- **Via Orca CLI (dari PC/Laptop/Server mana saja):**
  ```bash
  orca environment add --name poco-f4 --pairing-code 'orca://pair?code=...'
  orca status --environment poco-f4 --json

  # Perintah manajemen environment di klien:
  orca environment list
  orca environment show --environment poco-f4
  orca environment rm --environment poco-f4
  ```

---

## Mode B (Opsional Paranoid Zero-Trust): Cloudflare Access SSO + `cloudflared access tcp`

Gunakan Mode B jika Anda ingin mengakses Orca dari **laptop/PC** dengan gerbang **Cloudflare Access (Email OTP / Google / GitHub)** yang memblokir seluruh trafik TCP sebelum menyentuh POCO F4.

### Langkah 1: Konfigurasi Server POCO F4

- **Jika menggunakan container Docker `cloudflared` (profil `hosting`, direkomendasikan):**
  File [ubuntu/docker-compose.yml](../ubuntu/docker-compose.yml) sudah dilengkapi `extra_hosts: ["host.docker.internal:host-gateway"]` pada layanan `cloudflared`. Jalankan:
  ```bash
  cd ~/poco-f4-homeserver
  bash ubuntu/scripts/setup-orca-remote.sh --mode cf-tcp

  cd ~/poco-f4-homeserver/ubuntu
  docker compose --profile hosting up -d
  ```
- **Alternatif jika menjalankan `cloudflared` native langsung di host Ubuntu (tanpa Docker):**
  ```bash
  bash ~/poco-f4-homeserver/ubuntu/scripts/setup-orca-remote.sh --mode local
  ```
  *(Pada `--mode local`, Orca bind ketat ke `127.0.0.1:6768`.)*

### Langkah 2: Konfigurasi Cloudflare Tunnel (TCP) & Cloudflare Access

1. **Cloudflare Tunnel → Public Hostname → Add a public hostname:**
   - **Hostname:** `orca-zt.domainanda.com`
   - **Service Type:** **`TCP`**
   - **URL:** `host.docker.internal:6768` *(gunakan `127.0.0.1:6768` jika `cloudflared` native di host)*
2. **Cloudflare Zero Trust → Access → Applications → Add an application → Self-hosted:**
   - **Application domain:** `orca-zt.domainanda.com`
   - **Policy:** `Allow` → hanya email pribadi Anda (metode login **One-time PIN**, Google, atau GitHub).

### Langkah 3: Buka Tunnel Lokal di PC Klien & Pairing

1. Di laptop/PC klien (pastikan `cloudflared` sudah terpasang di klien), jalankan:
   ```bash
   cloudflared access tcp --hostname orca-zt.domainanda.com --url 127.0.0.1:6768
   ```
   Browser akan terbuka otomatis untuk verifikasi **Cloudflare Access** (OTP/SSO). Biarkan terminal ini terbuka selama sesi kerja.
2. Di POCO F4, buat link pairing lokal:
   ```bash
   orca-ide pair --address ws://127.0.0.1:6768
   ```
3. Di laptop/PC klien, tambahkan server menggunakan link tersebut lewat **Orca Desktop** (`Settings → Remote Orca Servers → Add Server`) atau **Orca CLI**:
   ```bash
   orca environment add --name poco-f4-zt --pairing-code 'orca://pair?code=...'
   orca status --environment poco-f4-zt --json
   ```

---

## Opsional: Akses Mobile via Orca Relay

Jika Anda ingin menyambungkan aplikasi **Orca Mobile** dari 4G/5G tanpa membuka hostname tambahan, gunakan relay resmi Orca langsung dari POCO F4:

```bash
orca-ide auth login
orca-ide pair --mobile --relay
```

---

## Manajemen Perangkat, Hardening & Checklist Keamanan

Karena Orca dapat menjalankan terminal dan agen di POCO F4, pastikan seluruh pengaman berikut selalu aktif:

### Daftar & Cabut Perangkat Terhubung
```bash
# Lihat semua perangkat yang pernah dipairing
orca-ide pair devices

# Cabut akses perangkat tertentu (langsung memutus WebSocket & seluruh sub-link!)
orca-ide pair revoke <device-id>
```

### Reset Identitas Kriptografi Server (Jika Curiga Kompromi)
```bash
sudo systemctl stop orca-server
orca-ide serve reset-identity --yes
sudo systemctl start orca-server
```
*(Semua perangkat lama otomatis terputus dan wajib dipairing ulang.)*

### Checklist Keamanan Wajib
- [ ] **`--no-pairing` aktif di `orca-server.service`** → nol token `orca://pair?...` tertulis di `journalctl`.
- [ ] **`--refuse-public` aktif** → koneksi TCP langsung dari IP publik ditolak; hanya `127.0.0.1` dan subnet privat Docker (`172.16.0.0/12`) yang diterima.
- [ ] **Bind hanya ke `172.17.0.1` (atau `127.0.0.1`), JANGAN pernah `0.0.0.0`** → tidak terekspos ke perangkat lain di Wi-Fi rumah.
- [ ] **JANGAN pernah menambahkan `--grant-desktop-control`** pada server headless POCO F4.
- [ ] **Izin file ketat:** `~/.config/orca-server.env` berizin `600` dan `~/.config/orca` berizin `700`.
- [ ] **Mode A:** Menggunakan subdomain non-standar + **Cloudflare WAF Geo/Country Allowlist & Rate Limiting**, tanpa *Cloudflare Access web login* interaktif di hostname WebSocket.
- [ ] **Firewall host (jika `ufw` aktif):** Karena container `caddy` dan `cloudflared` berjalan di bridge Docker Compose `public-edge` (`br-<12-hex-id>`, **bukan** `docker0`), izinkan **hanya** interface bridge `public-edge` menuju `172.17.0.1:6768` (**JANGAN** izinkan `wlan0`):
  ```bash
  NET_ID="$(docker network ls --filter name=public-edge --format '{{.ID}}' | head -n1 | cut -c1-12)"
  echo "Interface public-edge: br-${NET_ID}"
  sudo ufw allow in on "br-${NET_ID}" to 172.17.0.1 port 6768 proto tcp
  ```
  *(Catatan: jika network Docker `public-edge` dibuat ulang, nama interface `br-<id>` berubah sehingga aturan UFW perlu diperbarui dan aturan `br-<id-lama>` dihapus.)*

---

## Troubleshooting & Pemulihan (Recovery)

### 1. Server Gagal Start Setelah Mati Lampu / Hard Reboot (*Stale Lock*)
Jika POCO F4 mati mendadak, lock file lama dapat menghalangi daemon menyala kembali. Pulihkan dengan salah satu cara berikut:
```bash
# Via skrip setup (otomatis stop -> reclaim stale lock -> restart):
bash ~/poco-f4-homeserver/ubuntu/scripts/setup-orca-remote.sh \
  --domain orca-7k9x.domainanda.com --reclaim-stale-lock

# Atau manual (exit code 4 berarti tidak ada stale lock — aman lanjut start):
sudo systemctl stop orca-server
orca-ide serve --reclaim-stale-lock --yes || [ "$?" -eq 4 ]
sudo systemctl start orca-server
```

### 2. Verifikasi Cepat Status Daemon & Port
```bash
sudo systemctl status orca-server --no-pager
sudo journalctl -u orca-server -n 50 --no-pager
ss -tlnp | grep 6768
```
*(Respons `404` saat `curl -i http://172.17.0.1:6768/` adalah **normal** — menandakan listener HTTP/WebSocket aktif dan tidak membuka endpoint RPC HTTP biasa.)*

### 3. Error `502 Bad Gateway` atau `connection refused` di Caddy / Cloudflare
- Cocokkan IP `host.docker.internal` di dalam container `caddy` dengan `ORCA_BIND_HOST` di `~/.config/orca-server.env`:
  ```bash
  docker exec caddy grep host.docker.internal /etc/hosts
  cat ~/.config/orca-server.env
  ```
- Uji koneksi langsung dari container `caddy` ke host port `6768`:
  ```bash
  docker exec caddy nc -zv -w 2 host.docker.internal 6768
  ```
- Jika timeout padahal `ss -tlnp | grep 6768` aktif, cek aturan firewall (`ufw`/`iptables`) pada interface bridge **`public-edge`** (`br-<12-hex-id>` hasil `docker network ls --filter name=public-edge --format '{{.ID}}'` — bukan `docker0`, karena `caddy` dan `cloudflared` berada di network `public-edge`), dengan target spesifik `to 172.17.0.1 port 6768 proto tcp`.

### 4. Koneksi Mode A Gagal dengan `HTTP 302` atau Handshake WebSocket Ditolak
- Pastikan **TIDAK ada aplikasi Cloudflare Access interaktif** yang mencakup hostname Mode A.
- Pastikan **Network → WebSockets** di Cloudflare berstatus **ON**.
- Pastikan **Bot Fight Mode / JS Challenge / Under Attack Mode** dilewati (*Skip*) untuk hostname Mode A.
- Pastikan blok Caddy **tidak** memakai `encode zstd gzip` dan menyertakan `flush_interval -1`.

### 5. Link Pairing Mengarah ke `ws://172.17.0.1:6768` atau `ws://orca...:6768`
- Selalu jalankan `orca-ide pair` dengan `--address` lengkap berskema:
  - Mode A: `orca-ide pair --address https://orca-7k9x.domainanda.com`
  - Mode B: `orca-ide pair --address ws://127.0.0.1:6768`

### 6. `orca-ide pair` Mengatakan Server Tidak Berjalan Padahal `systemd` Aktif
- Pastikan Anda menjalankan perintah sebagai user yang sama dengan `User=` di `orca-server.service` (bawaan: `server`), bukan `root`.
- Pastikan variabel lingkungan `ORCA_USER_DATA_PATH` **tidak** disetel kustom di shell maupun `~/.config/orca-server.env`, sehingga daemon dan CLI sama-sama membaca `orca-runtime.json` di `~/.config/orca`.
