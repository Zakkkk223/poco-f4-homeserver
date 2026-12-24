# Panduan AI Ecosystem di POCO F4 Home Server

Panduan praktis untuk mengaktifkan tiga pilar **AI Ecosystem** di atas stack inti POCO F4 (`9Router` + `Hermes Agent`):

1. **n8n + 9Router** — Otomatisasi workflow harian bertenaga AI secara lokal (`--profile automation`).
2. **Second Brain (Obsidian + Git + Hermes Agent)** — Basis pengetahuan pribadi yang sinkron otomatis dua arah antara HP/PC dan Hermes Agent.
3. **Voice-to-Agent (Telegram Voice Note → Whisper → Hermes)** — Mengirim perintah ke Hermes Agent cukup lewat pesan suara.

---

## 1. n8n + 9Router (Otomatisasi Workflow AI)

Container `n8n` dan `9router` di [ubuntu/docker-compose.yml](../ubuntu/docker-compose.yml) sudah terhubung langsung pada Docker bridge network **`ai-net`**. Artinya, `n8n` bisa memanggil `9Router` secara lokal tanpa keluar ke internet melalui endpoint:

```text
http://9router:20128/v1/chat/completions
```

### A. Aktifkan Profile `automation`
Di sesi SSH `server@poco-server`:

```bash
cd ~/poco-f4-homeserver/ubuntu
cp -n .env.example .env && chmod 600 .env

# Generate kunci enkripsi acak untuk kredensial n8n, lalu tempel ke N8N_ENCRYPTION_KEY di .env
openssl rand -hex 24
nano .env

# Pastikan folder data n8n dimiliki oleh user 'node' (UID/GID 1000:1000) agar tidak gagal tulis
mkdir -p n8n-data && sudo chown -R 1000:1000 n8n-data

# Jalankan core stack + n8n (memakai NODE_OPTIONS=--max-old-space-size=512, tanpa limit cgroup)
docker compose --profile automation up -d
docker ps --filter name=n8n
```

### B. Ekspos HTTPS Privat via Tailscale Serve (`:5443`)
Jangan pernah membuka port `5678` ke publik lewat Cloudflare Tunnel. Gunakan Tailscale Serve agar aman:

```bash
sudo tailscale serve --bg --https=5443 http://127.0.0.1:5678
tailscale serve status
```

Buka `https://poco-server.<tailnet-anda>.ts.net:5443` dari browser HP/PC lalu buat akun owner n8n pertama kali.

### C. Import 2 Template Workflow Siap Pakai
Repositori ini sudah menyediakan dua template workflow siap import di folder [ubuntu/n8n-workflows/](../ubuntu/n8n-workflows/):

| File Template | Jadwal | Fungsi |
| :--- | :--- | :--- |
| [morning-briefing-9router.json](../ubuntu/n8n-workflows/morning-briefing-9router.json) | Tiap hari 07:00 WIB | Meminta ringkasan pagi & daftar fokus harian ke `http://9router:20128/v1/chat/completions` (combo `hermes-auto`), lalu mengirim ke Telegram. |
| [website-health-alert.json](../ubuntu/n8n-workflows/website-health-alert.json) | Tiap 15 menit | Memeriksa endpoint HTTP target (`9Router` atau website publik Anda) dan langsung mengirim alert Telegram bila status HTTP bukan `200`. |

**Langkah Import di UI n8n:**
1. Klik **Add Workflow** → ikon menu (`⋮`) kanan atas → **Import from File**.
2. Pilih salah satu file JSON di atas.
3. Pada node **Minta Ringkasan ke 9Router**, ganti `GANTI_DENGAN_API_KEY_9ROUTER_ANDA` dengan API Key dari Dashboard `9Router` (`Endpoint & Key`).
4. Pada node **Telegram**, tambahkan kredensial **Telegram API** (Bot Token dari `@BotFather`) dan ganti `GANTI_DENGAN_TELEGRAM_CHAT_ID_ANDA` dengan Chat ID numerik Anda (dari `@userinfobot`).
5. Untuk workflow health check, ubah URL pada node **Cek Health Target** sesuai website/layanan yang ingin dipantau.
6. Klik **Test Workflow** untuk verifikasi, lalu aktifkan saklar **Active** di kanan atas.

> [!TIP]
> Database SQLite n8n (`n8n-data/database.sqlite`) otomatis ikut di-snapshot setiap hari jam 03:00 WIB oleh skrip [backup-homeserver.sh](../ubuntu/scripts/backup-homeserver.sh).

---

## 2. Second Brain (Obsidian + Git + Hermes Agent)

Dengan menyinkronkan vault Obsidian ke folder `~/second-brain` di POCO F4, Anda bisa membaca dan menulis catatan dari Obsidian di HP/PC sekaligus menyuruh **Hermes Agent** merangkum artikel, mencari catatan lama, atau menambah *daily note* secara otomatis.

### A. Inisialisasi Vault Git di POCO F4
1. Buat repositori **Private** baru di GitHub/GitLab (misal `second-brain`).
2. Di Obsidian PC/HP, pasang plugin komunitas **Obsidian Git** dan hubungkan ke repositori tersebut.
3. Di POCO F4 (`server@poco-server`), clone repositori ke `~/second-brain`:
   ```bash
   # Pastikan SSH key POCO F4 sudah ditambahkan sebagai Deploy Key (Write Access) di GitHub
   ssh-keygen -t ed25519 -C "poco-second-brain" -f ~/.ssh/id_ed25519_obsidian -N ""
   cat ~/.ssh/id_ed25519_obsidian.pub

   # Clone vault ke ~/second-brain
   GIT_SSH_COMMAND="ssh -i ~/.ssh/id_ed25519_obsidian" \
     git clone git@github.com:<username-anda>/second-brain.git ~/second-brain

   # Simpan SSH command khusus untuk repo ini agar cron berjalan tanpa prompt
   git -C ~/second-brain config core.sshCommand "ssh -i /home/server/.ssh/id_ed25519_obsidian -o IdentitiesOnly=yes"
   ```

### B. Pasang Cron Sinkronisasi Otomatis Tiap 15 Menit
Skrip [obsidian-sync.sh](../ubuntu/scripts/obsidian-sync.sh) melakukan sinkronisasi dua arah aman (`commit` perubahan lokal → `git pull --rebase --autostash` → `git push`). Bila terjadi konflik, skrip otomatis mengamankan catatan lokal pada branch `sync-conflict-<timestamp>` agar tidak ada catatan yang hilang.

```bash
cp ~/poco-f4-homeserver/ubuntu/scripts/obsidian-sync.sh ~/scripts/obsidian-sync.sh
chmod +x ~/scripts/obsidian-sync.sh

# Tes manual pertama kali
~/scripts/obsidian-sync.sh

# Tambahkan ke crontab (sinkron setiap 15 menit)
(crontab -l 2>/dev/null; echo "*/15 * * * * /home/server/scripts/obsidian-sync.sh >> /home/server/logs/obsidian-sync.log 2>&1") | crontab -
```

### C. Cara Memakai Bersama Hermes Agent
Karena `~/second-brain` berupa berkas Markdown biasa di disk Ubuntu, Anda cukup memberi instruksi natural lewat **Hermes WebUI** atau **Telegram Bot**:

- *"Cek catatan terbaru di `~/second-brain/Inbox/` lalu buat ringkasan poin penting hari ini."*
- *"Catat ide proyek berikut ke `~/second-brain/Projects/homelab.md` dalam format checklist Markdown."*
- *"Cari di seluruh folder `~/second-brain` catatan yang membahas tentang Docker atau Tailscale, lalu rangkum."*

Perubahan yang ditulis Hermes akan otomatis ter-push ke Git dalam maksimal 15 menit (atau langsung sinkron jika Anda minta Hermes menjalankan `~/scripts/obsidian-sync.sh`).

---

## 3. Voice-to-Agent (Telegram Voice Note → Whisper → Hermes)

Alih-alih menjalankan model Whisper lokal yang berat di CPU/RAM HP, POCO F4 menggunakan **Groq Whisper API (`whisper-large-v3-turbo`)** yang super cepat (~1 detik) dan memiliki *free tier* sangat lega — atau opsional **OpenAI Whisper API**.

### A. Siapkan API Key di `~/.config/poco-voice.env`
1. Buat API Key gratis di https://console.groq.com/keys.
2. Simpan di POCO F4 dengan izin ketat `600`:
   ```bash
   mkdir -p ~/.config
   cat <<'EOF' > ~/.config/poco-voice.env
   GROQ_API_KEY="gsk_ISI_API_KEY_GROQ_ANDA"
   WHISPER_MODEL="whisper-large-v3-turbo"
   WHISPER_LANGUAGE="id"
   EOF
   chmod 600 ~/.config/poco-voice.env
   ```
   *(Jika ingin memakai OpenAI Whisper, cukup ganti `GROQ_API_KEY` dengan `OPENAI_API_KEY="sk-..."` dan `WHISPER_MODEL="whisper-1"`).*

### B. Pasang & Tes Skrip `voice-transcribe.sh`
Skrip [voice-transcribe.sh](../ubuntu/scripts/voice-transcribe.sh) mendukung format `.ogg`, `.oga`, `.mp3`, `.m4a`, `.wav`, `.webm`, dan `.flac`, lalu mencetak teks hasil transkripsi bersih ke `stdout`:

```bash
cp ~/poco-f4-homeserver/ubuntu/scripts/voice-transcribe.sh ~/scripts/voice-transcribe.sh
chmod +x ~/scripts/voice-transcribe.sh

# Tes dengan file voice note Telegram (.ogg) atau audio lain
~/scripts/voice-transcribe.sh /path/ke/sample.ogg
```

### C. Integrasi dengan Hermes Agent (`hermes-gateway` Telegram)
Ada dua cara praktis agar pesan suara Telegram langsung diproses oleh Hermes:

1. **Otomatis lewat Tool / Skill Hermes:**
   Tambahkan instruksi singkat di `~/.hermes/SOUL.md` atau `MEMORY.md`:
   ```markdown
   Jika pengguna mengirim berkas audio atau voice note (.ogg/.mp3/.m4a/.wav),
   jalankan `/home/server/scripts/voice-transcribe.sh "<path_audio>"` terlebih dahulu
   untuk mendapatkan teks transkripsinya, lalu tindaklanjuti teks tersebut sebagai perintah utama pengguna.
   ```
2. **Lewat Alur `n8n` Telegram Trigger (Opsional):**
   Jika Anda ingin memproses pesan suara dari grup/channel tertentu, buat workflow n8n dengan node **Telegram Trigger** (filter `voice`) → **HTTP Request** ke Groq Whisper API → teruskan teks hasil transkripsi ke `http://9router:20128/v1/chat/completions` atau webhook Hermes.
