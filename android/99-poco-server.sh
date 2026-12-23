#!/system/bin/sh
# ==============================================================================
# POCO F4 (munch) Home Server Boot Script — Android Layer
# Lokasi di POCO F4: /data/adb/service.d/99-poco-server.sh
# Kompatibel: KernelSU / ReSukiSU / Magisk + Ki-Kernel (AOSP)
# ==============================================================================

# Tunggu Android selesai booting penuh
while [ "$(getprop sys.boot_completed)" != "1" ]; do
    sleep 2
done
sleep 12

# 1. Tahan CPU WakeLock & matikan seluruh penghemat daya agresif Android
echo "poco_homeserver" > /sys/power/wake_lock
dumpsys deviceidle disable
settings put global app_standby_enabled 0
device_config set_sync_disabled_for_tests persistent
device_config put activity_manager max_phantom_processes 2147483647
settings put global settings_enable_monitor_phantom_procs false
settings put global wifi_sleep_policy 2

# 2. Lindungi layar AMOLED (redup minimal & cepat mati)
settings put system screen_brightness 1
settings put system screen_off_timeout 15000

# 3. Tuning Ki-Kernel untuk operasi 24/7 yang dingin & stabil
[ -f /proc/fast_charge ] && echo 0 > /proc/fast_charge
[ -f /proc/ki_profile ] && echo 1 > /proc/ki_profile   # 0=Battery Saver, 1=Balanced

# 4. Konfigurasi ZRAM ZSTD 3GB (cegah OOM saat menjalankan Docker + WebUI + 9Router)
if [ -b /dev/block/zram0 ] && [ -d /sys/block/zram0 ]; then
    swapoff /dev/block/zram0 2>/dev/null
    echo 1 > /sys/block/zram0/reset 2>/dev/null
    if grep -q "zstd" /sys/block/zram0/comp_algorithm 2>/dev/null; then
        echo "zstd" > /sys/block/zram0/comp_algorithm 2>/dev/null
    elif grep -q "lz4" /sys/block/zram0/comp_algorithm 2>/dev/null; then
        echo "lz4" > /sys/block/zram0/comp_algorithm 2>/dev/null
    fi
    echo 3221225472 > /sys/block/zram0/disksize 2>/dev/null  # 3 GiB
    mkswap /dev/block/zram0 >/dev/null 2>&1
    swapon -p 100 /dev/block/zram0 >/dev/null 2>&1
    echo 80 > /proc/sys/vm/swappiness 2>/dev/null
fi

# 5. Daemon ringan penjaga baterai 45%-55% via Hardware Bypass Charging Ki-Kernel
#    Baterai tetap aman dari kembung sekaligus berfungsi sebagai Mini UPS otomatis.
(
    while true; do
        CAP=$(cat /sys/class/power_supply/battery/capacity 2>/dev/null || echo 50)
        TEMP=$(cat /sys/class/power_supply/battery/temp 2>/dev/null || echo 300)

        if [ "$TEMP" -ge 400 ] || [ "$CAP" -ge 55 ]; then
            [ -f /proc/bypass_charging ] && echo 1 > /proc/bypass_charging
        elif [ "$CAP" -le 45 ] && [ "$TEMP" -lt 370 ]; then
            [ -f /proc/bypass_charging ] && echo 0 > /proc/bypass_charging
        fi
        sleep 60
    done
) &
