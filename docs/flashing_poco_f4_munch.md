# Panduan Flashing POCO F4 (`munch`): LineageOS 23.2 Official Vanilla + `Ki-Kernel`

Panduan ini disusun khusus untuk memindahkan **POCO F4 (`munch`, sudah UBL)** dari **Evolution X 12.5 Unofficial** ke **LineageOS 23.2 Official Vanilla (tanpa GApps)** + **`Ki-Kernel` (AOSP)** sebagai fondasi Home Server Linux + Docker + 9Router + Hermes Agent.

> [!CAUTION]
> **Seluruh data di penyimpanan internal POCO F4 akan terhapus** saat proses *Format Data*. Pastikan semua file penting sudah dipindahkan ke PC sebelum memulai.

---

## 1. Checklist File yang Harus Diunduh (Simpan di 1 Folder di PC)

### A. File LineageOS 23.2 Official (`munch`)
Unduh dari portal resmi: https://download.lineageos.org/devices/munch (pilih build **LineageOS 23.2** terbaru):
- [ ] `boot.img`
- [ ] `vendor_boot.img` *(Lineage Recovery untuk `munch`)*
- [ ] `lineage-23.2-YYYYMMDD-nightly-munch-signed.zip`

### B. File Sinkronisasi Slot A/B (`copy-partitions`)
Unduh dari wiki resmi: https://wiki.lineageos.org/devices/munch/install/variant1/ (bagian *Ensuring all firmware partitions are consistent*):
- [ ] `copy-partitions-20261011-signed.zip`

### C. Firmware HyperOS 1 Wajib (Jika Belum Terpasang)
LineageOS 23.2 mensyaratkan firmware HyperOS 1 resmi sesuai region unit POCO F4 Anda:
| Region POCO F4 | Versi Firmware Wajib |
| :--- | :--- |
| **Indonesia** | `OS1.0.2.0.ULMIDXM` |
| **Global** | `OS1.0.2.0.ULMMIXM` |
| **EEA** | `OS1.0.2.0.ULMEUXM` |
| **India** | `OS1.0.2.0.ULMINXM` |

- Panduan resmi update firmware: https://wiki.lineageos.org/devices/munch/fw_update/variant1/
- *(Jika sebelumnya saat pindah ke EvoX 12.5 Anda sudah memakai firmware HyperOS 1 `OS1.0.2.0`, langkah update firmware bisa dilewati).*

### D. Custom Kernel & Aplikasi Root / Container (Untuk Tahap Setelah ROM Terpasang)
- [ ] **`Ki-Kernel` (`munch`) varian AOSP** dari https://github.com/Luckyfr1945/ki-kernel/releases
  - **Rekomendasi:** Pilih varian **AOSP + KernelSU / ReSukiSU** (terintegrasi, paling rapi untuk Droidspaces).
  - *Alternatif:* Pilih varian **AOSP Non-Root** jika Anda ingin memakai **Magisk** (misalnya agar bisa memasang modul `magisk-autoboot`).
- [ ] **APK Root Manager** yang sesuai dengan varian kernel yang dipilih (`KernelSU` / `ReSukiSU Manager` atau `Magisk` APK).
- [ ] **APK `Droidspaces-OSS`** terbaru dari https://github.com/ravindu644/Droidspaces-OSS/releases

---

## 2. Persiapan Sebelum Flashing

1. **Hapus Akun Google & Kunci Layar (di Evolution X sekarang):**
   - Buka **Settings -> Passwords & accounts** -> hapus semua akun Google (mencegah *Factory Reset Protection / FRP*).
   - Buka **Settings -> Security -> Screen lock** -> pilih **None / Swipe**.
2. **Pastikan Baterai >= 50%** agar HP tidak mati di tengah proses flashing.
3. **Verifikasi ADB & Fastboot di PC:**
   Colok POCO F4 ke PC (pastikan *USB Debugging* aktif), lalu buka terminal/CMD di folder tempat seluruh file di atas disimpan:
   ```bash
   adb devices
   ```
   Pastikan muncul serial perangkat dengan status `device`.

---

## 3. Tahap 1: Flash Boot & Lineage Recovery (`munch`)

Masuk ke mode **Fastboot** (jalankan `adb reboot bootloader`, atau matikan HP lalu tahan **Volume Bawah + Power** hingga muncul tulisan `FASTBOOT`):

```bash
# 1. Verifikasi koneksi fastboot
fastboot devices

# 2. Flash boot.img bawaan LineageOS 23.2
fastboot flash boot boot.img

# 3. Reboot kembali ke bootloader (wajib sesuai panduan resmi munch)
fastboot reboot bootloader

# 4. Flash Lineage Recovery ke partisi vendor_boot
fastboot flash vendor_boot vendor_boot.img

# 5. Masuk ke Lineage Recovery
fastboot reboot recovery
```

> [!IMPORTANT]
> Pastikan layar HP menampilkan **Lineage Recovery** (logo LineageOS). Jika masuk ke recovery lama (TWRP/OrangeFox), ulangi perintah `fastboot flash vendor_boot vendor_boot.img`.

---

## 4. Tahap 2: Sinkronisasi Slot A/B (`copy-partitions`)

Langkah ini wajib dilakukan **minimal sekali** pada perangkat A/B seperti POCO F4 agar slot aktif dan non-aktif konsisten (mencegah brick):

1. Di layar **Lineage Recovery**, pilih **Apply update** -> **Apply from ADB**.
2. Di PC, jalankan:
   ```bash
   adb -d sideload copy-partitions-20261011-signed.zip
   ```
3. Setelah selesai, kembali ke menu utama recovery -> pilih **Advanced** -> **Reboot to recovery**.

---

## 5. Tahap 3: Format Data & Install LineageOS 23.2 Vanilla

Setelah HP kembali masuk ke **Lineage Recovery**:

1. Pilih **Factory Reset** -> **Format data / factory reset** -> konfirmasi **Format data**.
2. Kembali ke menu utama recovery -> pilih **Apply update** -> **Apply from ADB**.
3. Di PC, jalankan (sesuaikan nama file `.zip` Anda):
   ```bash
   adb -d sideload lineage-23.2-YYYYMMDD-nightly-munch-signed.zip
   ```
   > [!NOTE]
   > Jika progres di PC tampak berhenti di **47%** dan muncul pesan `adb: failed to read command: Success` atau `No error`, itu **NORMAL dan BERHASIL**. Tunggu layar HP menampilkan `Install completed with status 0`.
4. Jika recovery bertanya apakah ingin reboot ke recovery untuk install add-on:
   - Pilih **No** *(kita sengaja **TIDAK** memasang GApps agar tetap Vanilla murni)*.
5. Kembali ke menu utama -> pilih **Reboot system now**.
   *(Booting pertama biasanya memakan waktu 2–5 menit).*

---

## 6. Tahap 4: Setup Awal LineageOS 23.2 Vanilla

1. Lewati wizard awal (tidak perlu PIN/pola, sambungkan ke **Wi-Fi rumah**).
2. Aktifkan **USB Debugging**:
   - **Settings -> About phone** -> ketuk **Build number** 7 kali.
   - **Settings -> System -> Developer options** -> aktifkan **USB debugging**.
3. Uji koneksi dari PC:
   ```bash
   adb devices
   adb shell getprop ro.build.version.release
   ```
   *(Target: terdeteksi `device` dan menampilkan versi Android `16`).*
4. **Simpan file `boot.img` LineageOS 23.2 Anda dengan aman di PC** — ini akan menjadi *backup instant* jika suatu saat Anda perlu mengembalikan kernel standar.

---

## 7. Tahap 5: Flash `Ki-Kernel` (Dukungan Docker + Hardware Bypass Charging)

Setelah LineageOS 23.2 Vanilla terbukti boot dengan normal, lanjutkan ke pemasangan **`Ki-Kernel`**:

1. Masuk kembali ke **Lineage Recovery** dari PC:
   ```bash
   adb reboot recovery
   ```
2. Di layar **Lineage Recovery**, pilih **Apply update** -> **Apply from ADB**.
3. Di PC, sideload file ZIP **`Ki-Kernel` varian AOSP** (sesuaikan nama file):
   ```bash
   adb -d sideload Ki-Kernel-munch-AOSP-*.zip
   ```
4. Jika muncul peringatan **`Signature verification failed`** di layar HP, pilih **Yes** *(ini normal karena kernel merupakan paket pihak ketiga di luar tanda tangan LineageOS)*.
5. Setelah selesai (`Install completed with status 0`), kembali ke menu utama -> pilih **Reboot system now**.

---

## 8. Tahap 6: Install APK Manager & Verifikasi Akhir

Setelah HP kembali masuk ke homescreen LineageOS:

1. **Install APK Root Manager & `Droidspaces-OSS` dari PC:**
   ```bash
   # Ganti nama file sesuai APK yang Anda unduh
   adb install KernelSU_Manager.apk
   adb install Droidspaces.apk
   ```
   *(Jika Anda memilih varian Non-Root + Magisk: patch `boot.img` di aplikasi Magisk lalu flash via `fastboot flash boot magisk_patched.img`).*
2. **Buka aplikasi Root Manager** di HP untuk memastikan status **Working / Active**, lalu berikan izin **Superuser/Root** ke `Shell` (`com.android.shell`) dan `Droidspaces`.
3. **Verifikasi Seluruh Fitur Kernel untuk Home Server + Docker (dari PC):**
   ```bash
   adb shell "su -c 'uname -a'"
   adb shell "su -c 'ls -l /proc/bypass_charging /proc/fast_charge /proc/ki_profile'"
   adb shell "su -c 'ls /proc/self/ns'"
   ```
   **Target Hasil Sukses:**
   - `uname -a` menampilkan build **Ki-Kernel** (`4.19.325-...`).
   - `/proc/bypass_charging`, `/proc/fast_charge`, dan `/proc/ki_profile` seluruhnya tersedia.
   - `/proc/self/ns` mencantumkan `ipc`, `mnt`, `net`, `pid`, dan `user`.

---

## 9. Troubleshooting Cepat

| Masalah | Solusi |
| :--- | :--- |
| **`fastboot devices` kosong di Windows** | Install **Google USB Driver** / driver Fastboot Xiaomi di Device Manager, coba pindah ke port **USB 2.0** di belakang PC, dan gunakan kabel USB data yang baik. |
| **`adb sideload` berhenti di 47%** | **Normal.** Selama layar HP menampilkan `Install completed with status 0`, proses sudah sukses. |
| **Bootloop setelah flash `Ki-Kernel`** | Masuk ke mode Fastboot (tahan **Volume Bawah + Power**), lalu kembalikan kernel bawaan LineageOS dalam 5 detik: `fastboot flash boot boot.img && fastboot reboot`. Pastikan Anda mengunduh varian **AOSP** (bukan MIUI/HyperOS). |
| **`su: not found` setelah flash `Ki-Kernel`** | Pastikan Anda mengunduh varian `Ki-Kernel` yang **built-in KernelSU / ReSukiSU**, serta sudah memasang & membuka APK Manager-nya untuk memberi izin root ke Shell. |
