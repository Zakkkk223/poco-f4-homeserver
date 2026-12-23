"""System telemetry and control drivers for POCO Panel.

Supports two operating modes:
- ``live``: reads/writes real Ki-Kernel ``/proc/*``, ``/sys/class/power_supply/battery/*``,
  ``psutil``, ``systemctl``, ``docker``, ``tailscale``, and home-server scripts.
- ``demo``: simulates realistic POCO F4 (munch, Snapdragon 870, 8GB/256GB) telemetry
  with mutable in-memory state for safe interactive testing without Android hardware.
"""

from __future__ import annotations

import json
import os
import platform
import random
import re
import shlex
import shutil
import socket
import subprocess
import threading
import time
from collections import deque
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

SYSTEMD_UNITS: tuple[dict[str, str], ...] = (
    {
        "name": "hermes-webui",
        "label": "Hermes WebUI",
        "description": "Web Workspace & antarmuka chat Hermes Agent",
    },
    {
        "name": "hermes-gateway",
        "label": "Hermes Gateway",
        "description": "Daemon gateway & orkestrasi Hermes Agent",
    },
    {
        "name": "docker",
        "label": "Docker Engine",
        "description": "Runtime container untuk 9Router & Uptime Kuma",
    },
    {
        "name": "tailscaled",
        "label": "Tailscale VPN",
        "description": "Mesh VPN Tailnet & HTTPS Reverse Proxy",
    },
    {
        "name": "ssh",
        "label": "OpenSSH Server",
        "description": "Akses terminal remote SSH",
    },
    {
        "name": "cron",
        "label": "Cron Scheduler",
        "description": "Penjadwal watchdog baterai, backup & maintenance",
    },
)

ALLOWED_SYSTEMD_UNITS: frozenset[str] = frozenset(u["name"] for u in SYSTEMD_UNITS)
SYSTEMD_UNIT_META: dict[str, dict[str, str]] = {u["name"]: u for u in SYSTEMD_UNITS}
ALLOWED_SERVICE_ACTIONS: frozenset[str] = frozenset({"start", "stop", "restart"})
DOCKER_NAME_RE = re.compile(r"^[a-zA-Z0-9_.-]+$")
TAILNET_HOST_RE = re.compile(r"^[a-zA-Z0-9](?:[a-zA-Z0-9._-]{0,251}[a-zA-Z0-9])?(?::[0-9]{1,5})?$")

ALLOWED_LOG_SOURCES: frozenset[str] = frozenset(
    {
        "hermes-webui",
        "hermes-gateway",
        "9router",
        "uptime-kuma",
        "backup",
        "docker-maintenance",
        "poco-panel",
    }
)

ALLOWED_ACTIONS: frozenset[str] = frozenset(
    {
        "backup-now",
        "docker-prune",
        "update-stack",
        "hermes-doctor",
        "hermes-update",
        "reboot",
    }
)

ALLOWED_PROC_PATHS: frozenset[str] = frozenset(
    {
        "/proc/bypass_charging",
        "/proc/fast_charge",
        "/proc/ki_profile",
    }
)

DEFAULT_POWER_CONFIG: dict[str, int] = {
    "resume_pct": 45,
    "pause_pct": 55,
    "max_temp_c": 40,
}

DEFAULT_LINKS: dict[str, str] = {
    "tailnet_host": "poco-server.tailnet.ts.net",
    "hermes_webui": "https://poco-server.tailnet.ts.net",
    "nine_router": "https://poco-server.tailnet.ts.net:8443",
    "uptime_kuma": "https://poco-server.tailnet.ts.net:9443",
}


class ValidationError(ValueError):
    """Raised when user input fails domain validation."""


class NotFoundError(LookupError):
    """Raised when a requested resource (e.g. Docker container) does not exist."""


class DriverExecutionError(RuntimeError):
    """Raised when a system command or hardware write fails."""


def _now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _home_dir() -> Path:
    env_home = os.environ.get("HOME", "").strip()
    if env_home:
        return Path(env_home)
    return Path.home()


def _config_dir() -> Path:
    return _home_dir() / ".config"


def _power_guard_path() -> Path:
    return _config_dir() / "poco-power-guard.json"


def _watchdog_env_path() -> Path:
    return _config_dir() / "poco-watchdog.env"


def _links_config_path() -> Path:
    return _config_dir() / "poco-panel-links.json"


def _shell_single_quote(value: str) -> str:
    """Safely single-quote a string for POSIX sh / bash ``source``."""
    return "'" + value.replace("'", "'\"'\"'") + "'"


def _parse_env_file(path: Path) -> dict[str, str]:
    result: dict[str, str] = {}
    if not path.is_file():
        return result
    try:
        raw_lines = path.read_text(encoding="utf-8").splitlines()
    except OSError:
        return result

    for line in raw_lines:
        stripped = line.strip()
        if not stripped or stripped.startswith("#") or "=" not in stripped:
            continue
        key, raw_val = stripped.split("=", 1)
        key = key.strip()
        raw_val = raw_val.strip()
        if key.startswith("export "):
            key = key[len("export ") :].strip()
        try:
            tokens = shlex.split(raw_val, posix=True)
            val = tokens[0] if tokens else ""
        except ValueError:
            val = raw_val.strip("'\"")
        result[key] = val
    return result


def detect_mode() -> str:
    """Determine whether the panel should operate in ``demo`` or ``live`` mode."""
    demo_env = os.environ.get("POCO_PANEL_DEMO", "").strip().lower()
    if demo_env in ("1", "true", "yes", "on"):
        return "demo"
    if demo_env in ("0", "false", "no", "off"):
        return "live"
    has_bypass = Path("/proc/bypass_charging").exists()
    has_systemd = (
        shutil.which("systemctl") is not None and Path("/run/systemd/system").exists()
    )
    if not has_bypass and not has_systemd:
        return "demo"
    return "live"


def validate_docker_name(name: str) -> str:
    if (
        not name
        or len(name) > 128
        or name.startswith("-")
        or not DOCKER_NAME_RE.fullmatch(name)
    ):
        raise ValidationError(f"Nama container Docker tidak valid: {name!r}")
    return name


def validate_service_action(action: str) -> str:
    if action not in ALLOWED_SERVICE_ACTIONS:
        raise ValidationError(
            f"Aksi tidak valid: {action!r}. Gunakan start, stop, atau restart."
        )
    return action


def validate_http_url(url: str, field_name: str = "url") -> str:
    cleaned = url.strip()
    if not cleaned:
        raise ValidationError(f"{field_name} tidak boleh kosong.")
    if any(ch.isspace() or ord(ch) < 32 for ch in cleaned):
        raise ValidationError(f"{field_name} mengandung karakter tidak valid.")
    parsed = urlparse(cleaned)
    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        raise ValidationError(f"{field_name} harus menggunakan URL http:// atau https:// yang valid.")
    hostname = parsed.hostname
    if not hostname:
        raise ValidationError(f"{field_name} tidak memiliki hostname yang valid.")
    return cleaned


def validate_tailnet_host(host: str) -> str:
    cleaned = host.strip()
    if not cleaned:
        raise ValidationError("tailnet_host tidak boleh kosong.")
    if not TAILNET_HOST_RE.fullmatch(cleaned):
        raise ValidationError(
            "tailnet_host harus berupa hostname yang valid tanpa protokol (contoh: poco-server.tailnet.ts.net)."
        )
    return cleaned


def load_power_config() -> dict[str, Any]:
    cfg = dict(DEFAULT_POWER_CONFIG)
    guard_path = _power_guard_path()
    if guard_path.is_file():
        try:
            loaded = json.loads(guard_path.read_text(encoding="utf-8"))
            if isinstance(loaded, dict):
                for key in ("resume_pct", "pause_pct", "max_temp_c"):
                    if isinstance(loaded.get(key), int) and not isinstance(
                        loaded.get(key), bool
                    ):
                        cfg[key] = loaded[key]
        except (OSError, json.JSONDecodeError):
            pass

    env_vars = _parse_env_file(_watchdog_env_path())
    bot_token = env_vars.get("TELEGRAM_BOT_TOKEN", "").strip()
    chat_id = env_vars.get("TELEGRAM_CHAT_ID", "").strip()

    return {
        "resume_pct": cfg["resume_pct"],
        "pause_pct": cfg["pause_pct"],
        "max_temp_c": cfg["max_temp_c"],
        "telegram_configured": bool(bot_token),
        "telegram_chat_id": chat_id,
    }


def save_power_config(
    resume_pct: int,
    pause_pct: int,
    max_temp_c: int,
    telegram_bot_token: str | None = None,
    telegram_chat_id: str | None = None,
) -> dict[str, Any]:
    if isinstance(resume_pct, bool) or not (20 <= resume_pct <= 70):
        raise ValidationError("resume_pct harus berada di antara 20 dan 70.")
    if isinstance(pause_pct, bool) or not (40 <= pause_pct <= 85):
        raise ValidationError("pause_pct harus berada di antara 40 dan 85.")
    if resume_pct >= pause_pct:
        raise ValidationError("resume_pct harus lebih kecil dari pause_pct.")
    if isinstance(max_temp_c, bool) or not (35 <= max_temp_c <= 50):
        raise ValidationError("max_temp_c harus berada di antara 35 dan 50.")

    if telegram_bot_token is not None and (
        "\n" in telegram_bot_token or "\r" in telegram_bot_token
    ):
        raise ValidationError("telegram_bot_token tidak boleh mengandung baris baru.")
    if telegram_chat_id is not None and (
        "\n" in telegram_chat_id or "\r" in telegram_chat_id
    ):
        raise ValidationError("telegram_chat_id tidak boleh mengandung baris baru.")

    cfg_dir = _config_dir()
    cfg_dir.mkdir(parents=True, exist_ok=True)

    guard_payload = {
        "resume_pct": int(resume_pct),
        "pause_pct": int(pause_pct),
        "max_temp_c": int(max_temp_c),
    }
    guard_path = _power_guard_path()
    tmp_guard = guard_path.with_suffix(".json.tmp")
    tmp_guard.write_text(json.dumps(guard_payload, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp_guard, guard_path)

    env_path = _watchdog_env_path()
    existing_env = _parse_env_file(env_path)
    final_token = existing_env.get("TELEGRAM_BOT_TOKEN", "").strip()
    final_chat_id = existing_env.get("TELEGRAM_CHAT_ID", "").strip()

    if telegram_bot_token is not None and telegram_bot_token.strip():
        final_token = telegram_bot_token.strip()
    if telegram_chat_id is not None:
        final_chat_id = telegram_chat_id.strip()

    if (
        telegram_bot_token is not None
        or telegram_chat_id is not None
        or env_path.exists()
    ):
        env_content = (
            "# Managed by POCO Panel — chmod 600\n"
            f"TELEGRAM_BOT_TOKEN={_shell_single_quote(final_token)}\n"
            f"TELEGRAM_CHAT_ID={_shell_single_quote(final_chat_id)}\n"
        )
        fd = os.open(
            str(env_path),
            os.O_WRONLY | os.O_CREAT | os.O_TRUNC,
            0o600,
        )
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as handle:
                handle.write(env_content)
        finally:
            os.chmod(env_path, 0o600)

    return load_power_config()


def load_links() -> dict[str, str]:
    links = dict(DEFAULT_LINKS)
    path = _links_config_path()
    if path.is_file():
        try:
            loaded = json.loads(path.read_text(encoding="utf-8"))
            if isinstance(loaded, dict):
                for key in DEFAULT_LINKS:
                    val = loaded.get(key)
                    if isinstance(val, str) and val.strip():
                        links[key] = val.strip()
        except (OSError, json.JSONDecodeError):
            pass
    return links


def save_links(updates: dict[str, str | None]) -> dict[str, str]:
    current = load_links()
    for key in ("tailnet_host", "hermes_webui", "nine_router", "uptime_kuma"):
        value = updates.get(key)
        if value is None:
            continue
        if key == "tailnet_host":
            current[key] = validate_tailnet_host(value)
        else:
            current[key] = validate_http_url(value, field_name=key)

    cfg_dir = _config_dir()
    cfg_dir.mkdir(parents=True, exist_ok=True)
    path = _links_config_path()
    tmp_path = path.with_suffix(".json.tmp")
    tmp_path.write_text(json.dumps(current, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp_path, path)
    return current


class DemoSystemDriver:
    """In-memory interactive simulator for a rooted POCO F4 (munch) Home Server."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._start_ts = time.time()
        self._base_uptime = 412840  # ~4d 18h 40m
        self._bypass_charging = True
        self._fast_charge = False
        self._ki_profile = 1
        self._battery_capacity = 51
        self._disk_used_gb = 48.6
        self._disk_total_gb = 224.0
        self._net_rx_mb = 1482.4
        self._net_tx_mb = 612.8

        self._systemd: dict[str, dict[str, Any]] = {
            "hermes-webui": {
                **SYSTEMD_UNIT_META["hermes-webui"],
                "active": True,
                "status": "active",
                "memory_mb": 142.4,
            },
            "hermes-gateway": {
                **SYSTEMD_UNIT_META["hermes-gateway"],
                "active": True,
                "status": "active",
                "memory_mb": 86.2,
            },
            "docker": {
                **SYSTEMD_UNIT_META["docker"],
                "active": True,
                "status": "active",
                "memory_mb": 194.8,
            },
            "tailscaled": {
                **SYSTEMD_UNIT_META["tailscaled"],
                "active": True,
                "status": "active",
                "memory_mb": 38.6,
            },
            "ssh": {
                **SYSTEMD_UNIT_META["ssh"],
                "active": True,
                "status": "active",
                "memory_mb": 12.4,
            },
            "cron": {
                **SYSTEMD_UNIT_META["cron"],
                "active": True,
                "status": "active",
                "memory_mb": 4.2,
            },
        }

        self._docker: dict[str, dict[str, str]] = {
            "9router": {
                "name": "9router",
                "image": "decolua/9router:latest",
                "status": "Up 4 days",
                "state": "running",
                "ports": "127.0.0.1:20128->20128/tcp, 127.0.0.1:1455->1455/tcp",
            },
            "uptime-kuma": {
                "name": "uptime-kuma",
                "image": "louislam/uptime-kuma:1",
                "status": "Up 4 days",
                "state": "running",
                "ports": "127.0.0.1:3001->3001/tcp",
            },
        }

        now = datetime.now(timezone.utc)
        self._backups: list[dict[str, Any]] = [
            {
                "filename": f"poco-homeserver-{(now - timedelta(days=i)).strftime('%Y%m%d')}-030001.tar.gz",
                "size_bytes": 18_420_000 - i * 315_400,
                "modified_iso": (now - timedelta(days=i))
                .replace(hour=3, minute=0, second=4, microsecond=0)
                .isoformat(),
            }
            for i in range(3)
        ]

        ts = now.strftime("%Y-%m-%dT%H:%M:%S+00:00")
        self._logs: dict[str, list[str]] = {
            "hermes-webui": [
                f"{ts} poco-server hermes-webui[1042]: Starting Hermes WebUI on 127.0.0.1:8787",
                f"{ts} poco-server hermes-webui[1042]: Connected to Hermes Gateway (ws://127.0.0.1:8788)",
                f"{ts} poco-server hermes-webui[1042]: Loaded 14 workspace sessions and 8 skills",
                f"{ts} poco-server hermes-webui[1042]: Health check OK (latency 6ms)",
            ],
            "hermes-gateway": [
                f"{ts} poco-server hermes-gateway[988]: Hermes Gateway v0.9.4 initialized",
                f"{ts} poco-server hermes-gateway[988]: Upstream provider 9Router http://127.0.0.1:20128/v1 ready",
                f"{ts} poco-server hermes-gateway[988]: Telegram & WebUI channels active",
            ],
            "9router": [
                f"{ts} [9router] Listening on 0.0.0.0:20128 (SQLite WAL mode enabled)",
                f"{ts} [9router] Combo fallback pool: 4 providers healthy",
                f"{ts} [9router] POST /v1/chat/completions 200 OK (642ms, cached_tokens=1280)",
            ],
            "uptime-kuma": [
                f"{ts} [uptime-kuma] Server listening on port 3001",
                f"{ts} [uptime-kuma] Monitor 'Hermes WebUI' UP (200 OK, 11ms)",
                f"{ts} [uptime-kuma] Monitor '9Router API' UP (200 OK, 8ms)",
            ],
            "backup": [
                f"[{ts}] Memulai backup POCO F4 Home Server...",
                " - Database SQLite 9Router berhasil di-snapshot.",
                " - Data ~/.hermes berhasil disalin.",
                f" - Arsip dibuat: ~/backups/{self._backups[0]['filename']} (17.6M)",
                " - Upload rclone ke 'gdrive:poco-f4-backups' selesai.",
                f"[{ts}] Backup selesai.",
            ],
            "docker-maintenance": [
                f"[{ts}] Membersihkan image dan cache Docker yang tidak terpakai...",
                "Total reclaimed space: 284.2MB",
                f"[{ts}] Pemeliharaan Docker selesai.",
            ],
            "poco-panel": [
                f"{ts} poco-server poco-panel[1210]: POCO Panel v1.0.0 started on 127.0.0.1:7777 (mode=demo)",
                f"{ts} poco-server poco-panel[1210]: Ki-Kernel bypass_charging=1, fast_charge=0, ki_profile=1",
            ],
        }

    def _append_log(self, source: str, line: str) -> None:
        ts = _now_iso()
        self._logs.setdefault(source, []).append(f"{ts} {line}")
        if len(self._logs[source]) > 500:
            self._logs[source] = self._logs[source][-500:]

    def _battery_snapshot_locked(self) -> dict[str, Any]:
        if self._bypass_charging:
            status = "Bypass / Idle"
            base_temp = 32.1 + (0.9 * self._ki_profile)
            voltage_mv = 3872
            current_ma = 0
        else:
            status = "Charging"
            base_temp = (37.8 if self._fast_charge else 35.2) + (0.6 * self._ki_profile)
            voltage_mv = 4115 if self._fast_charge else 3985
            current_ma = 2450 if self._fast_charge else 960

        temp_c = round(base_temp + random.uniform(-0.2, 0.2), 1)
        return {
            "capacity": self._battery_capacity,
            "status": status,
            "temp_c": temp_c,
            "voltage_mv": voltage_mv,
            "current_ma": current_ma,
            "bypass_charging": self._bypass_charging,
            "fast_charge": self._fast_charge,
            "ki_profile": self._ki_profile,
        }

    def get_battery(self) -> dict[str, Any]:
        with self._lock:
            return self._battery_snapshot_locked()

    def get_overview(self) -> dict[str, Any]:
        with self._lock:
            elapsed = int(time.time() - self._start_ts)
            uptime_seconds = self._base_uptime + elapsed
            profile_bias = {0: -3.5, 1: 0.0, 2: 6.5}[self._ki_profile]
            cpu_percent = round(max(4.0, min(95.0, 16.4 + profile_bias + random.uniform(-2.2, 2.8))), 1)
            load1 = round(max(0.08, 0.38 + profile_bias * 0.03 + random.uniform(-0.06, 0.08)), 2)
            load5 = round(max(0.08, 0.34 + profile_bias * 0.02), 2)
            load15 = 0.29

            active_mem = sum(
                float(s["memory_mb"]) for s in self._systemd.values() if s["active"]
            )
            ram_total = 7680
            ram_used = int(min(ram_total - 256, 2890 + active_mem + random.randint(-18, 18)))
            ram_pct = round((ram_used / ram_total) * 100.0, 1)

            zram_total = 3072
            zram_used = 486 + random.randint(-6, 8)
            zram_pct = round((zram_used / zram_total) * 100.0, 1)

            disk_used = round(self._disk_used_gb, 1)
            disk_total = round(self._disk_total_gb, 1)
            disk_pct = round((disk_used / disk_total) * 100.0, 1)

            self._net_rx_mb += round(random.uniform(0.02, 0.14), 2)
            self._net_tx_mb += round(random.uniform(0.01, 0.07), 2)

            battery = self._battery_snapshot_locked()

        return {
            "mode": "demo",
            "hostname": "poco-server",
            "uptime_seconds": uptime_seconds,
            "kernel": "4.19.325-Ki-Kernel-munch",
            "cpu_percent": cpu_percent,
            "load_avg": [load1, load5, load15],
            "ram": {"used_mb": ram_used, "total_mb": ram_total, "percent": ram_pct},
            "zram": {
                "used_mb": zram_used,
                "total_mb": zram_total,
                "percent": zram_pct,
                "algo": "zstd",
            },
            "disk": {"used_gb": disk_used, "total_gb": disk_total, "percent": disk_pct},
            "network": {
                "rx_mb": round(self._net_rx_mb, 1),
                "tx_mb": round(self._net_tx_mb, 1),
                "tailscale_ip": "100.88.42.14",
                "wifi_ip": "192.168.1.44",
            },
            "battery": battery,
            "links": load_links(),
        }

    def set_bypass(self, enabled: bool) -> dict[str, Any]:
        with self._lock:
            self._bypass_charging = bool(enabled)
            self._append_log(
                "poco-panel",
                f"poco-panel: /proc/bypass_charging set to {1 if self._bypass_charging else 0}",
            )
            return self._battery_snapshot_locked()

    def set_fast_charge(self, enabled: bool) -> dict[str, Any]:
        with self._lock:
            self._fast_charge = bool(enabled)
            self._append_log(
                "poco-panel",
                f"poco-panel: /proc/fast_charge set to {1 if self._fast_charge else 0}",
            )
            return self._battery_snapshot_locked()

    def set_profile(self, profile: int) -> dict[str, Any]:
        if isinstance(profile, bool) or profile not in (0, 1, 2):
            raise ValidationError("ki_profile harus bernilai 0 (Hemat Daya), 1 (Seimbang), atau 2 (Performa).")
        with self._lock:
            self._ki_profile = int(profile)
            self._append_log(
                "poco-panel",
                f"poco-panel: /proc/ki_profile set to {self._ki_profile}",
            )
            return self._battery_snapshot_locked()

    def get_services(self) -> dict[str, Any]:
        with self._lock:
            systemd_list = [dict(self._systemd[u["name"]]) for u in SYSTEMD_UNITS]
            docker_list = [dict(c) for c in self._docker.values()]
        return {
            "mode": "demo",
            "systemd": systemd_list,
            "docker": docker_list,
        }

    def control_systemd(self, name: str, action: str) -> dict[str, Any]:
        validate_service_action(action)
        if name not in ALLOWED_SYSTEMD_UNITS:
            raise PermissionError(f"Unit systemd tidak diizinkan: {name!r}")
        with self._lock:
            svc = self._systemd[name]
            if action == "stop":
                svc["active"] = False
                svc["status"] = "inactive"
                svc["memory_mb"] = 0.0
            else:
                svc["active"] = True
                svc["status"] = "active"
                if svc["memory_mb"] == 0.0:
                    svc["memory_mb"] = 64.0
            self._append_log("poco-panel", f"systemctl {action} {name}.service -> OK")
            if name in self._logs:
                self._append_log(name, f"{name}: service {action} completed (demo)")
            return dict(svc)

    def control_docker(self, name: str, action: str) -> dict[str, Any]:
        validate_docker_name(name)
        validate_service_action(action)
        with self._lock:
            container = self._docker.get(name)
            if container is None:
                raise NotFoundError(f"Container Docker tidak ditemukan: {name}")
            if action == "stop":
                container["state"] = "exited"
                container["status"] = "Exited (0) Just now"
            else:
                container["state"] = "running"
                container["status"] = "Up Less than a second"
            self._append_log("poco-panel", f"docker {action} {name} -> OK")
            if name in self._logs:
                self._append_log(name, f"[{name}] container {action} completed (demo)")
            return dict(container)

    def get_logs(self, source: str, lines: int) -> dict[str, Any]:
        if source not in ALLOWED_LOG_SOURCES:
            raise ValidationError(f"Sumber log tidak valid: {source!r}")
        clamped = max(10, min(300, int(lines)))
        with self._lock:
            entries = list(self._logs.get(source, []))[-clamped:]
        return {"source": source, "lines": entries}

    def get_backups(self) -> dict[str, Any]:
        with self._lock:
            backups = [dict(item) for item in self._backups]
        return {
            "backups": backups,
            "rclone_configured": True,
            "rclone_remote": os.environ.get("RCLONE_REMOTE", "gdrive:poco-f4-backups"),
        }

    def run_action(self, action: str) -> dict[str, Any]:
        if action not in ALLOWED_ACTIONS:
            raise ValidationError(f"Aksi tidak dikenal: {action!r}")
        now = datetime.now(timezone.utc)
        stamp = now.strftime("%Y%m%d-%H%M%S")
        ts = now.isoformat(timespec="seconds")

        with self._lock:
            if action == "backup-now":
                filename = f"poco-homeserver-{stamp}.tar.gz"
                size_bytes = 18_540_120 + random.randint(0, 180_000)
                self._backups.insert(
                    0,
                    {
                        "filename": filename,
                        "size_bytes": size_bytes,
                        "modified_iso": ts,
                    },
                )
                output = (
                    f"[{ts}] Memulai backup POCO F4 Home Server (Mode Demo)...\n"
                    " - Database SQLite 9Router berhasil di-snapshot.\n"
                    " - Data ~/.hermes berhasil disalin.\n"
                    f" - Arsip dibuat: ~/backups/{filename} ({size_bytes / (1024 * 1024):.1f} MB)\n"
                    " - Upload rclone ke 'gdrive:poco-f4-backups' selesai.\n"
                    f"[{ts}] Backup selesai."
                )
                self._append_log("backup", f"Backup manual berhasil: {filename}")
            elif action == "docker-prune":
                reclaimed_gb = round(random.uniform(0.2, 0.6), 1)
                self._disk_used_gb = max(18.0, round(self._disk_used_gb - reclaimed_gb, 1))
                output = (
                    f"[{ts}] Membersihkan image & build cache Docker (Mode Demo)...\n"
                    f"Total reclaimed space: {int(reclaimed_gb * 1024)}MB\n"
                    f"Pemakaian storage UFS saat ini: {self._disk_used_gb} GB / {self._disk_total_gb} GB"
                )
                self._append_log("docker-maintenance", f"Docker prune: reclaimed ~{int(reclaimed_gb * 1024)}MB")
            elif action == "update-stack":
                for c in self._docker.values():
                    c["state"] = "running"
                    c["status"] = "Up Less than a second"
                output = (
                    f"[{ts}] docker compose pull && docker compose up -d (Mode Demo)\n"
                    " - 9router: Image is up to date (decolua/9router:latest)\n"
                    " - uptime-kuma: Image is up to date (louislam/uptime-kuma:1)\n"
                    "Stack Docker berhasil diperbarui."
                )
                self._append_log("poco-panel", "Stack Docker diperbarui (update-stack)")
            elif action == "hermes-doctor":
                output = (
                    "Hermes Doctor — POCO F4 Home Server (Mode Demo)\n"
                    " [OK] Python 3.12 runtime & virtualenv\n"
                    " [OK] 9Router endpoint http://127.0.0.1:20128/v1 reachable (8ms)\n"
                    " [OK] Hermes Gateway systemd service active\n"
                    " [OK] Hermes WebUI listening on 127.0.0.1:8787\n"
                    " [OK] Storage free: 175.4 GB | Battery bypass active (32.4°C)\n"
                    "Semua pemeriksaan sehat."
                )
            elif action == "hermes-update":
                output = (
                    f"[{ts}] Memeriksa pembaruan Hermes Agent (Mode Demo)...\n"
                    "Hermes Agent sudah menggunakan versi terbaru (v0.9.4).\n"
                    "Restart layanan tidak diperlukan."
                )
            elif action == "reboot":
                self._base_uptime = 0
                self._start_ts = time.time()
                output = (
                    f"[{ts}] Simulasi reboot server POCO F4 dijalankan (Mode Demo).\n"
                    "Uptime simulasi di-reset ke 0 detik."
                )
                self._append_log("poco-panel", "Simulasi reboot dieksekusi (demo)")
            else:
                raise ValidationError(f"Aksi tidak dikenal: {action!r}")

        return {
            "ok": True,
            "action": action,
            "output": output,
            "timestamp": ts,
        }


class LiveSystemDriver:
    """Real Linux/Android Ki-Kernel + Droidspaces Ubuntu 24.04 system driver."""

    def __init__(self) -> None:
        import psutil  # Imported here so package dependency is validated early

        self._psutil = psutil
        # Prime cpu_percent counter so subsequent reads are non-zero/accurate
        self._psutil.cpu_percent(interval=None)

    def _run(
        self,
        cmd: list[str],
        timeout: int = 15,
        input_text: str | None = None,
        cwd: str | None = None,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            cmd,
            input=input_text,
            capture_output=True,
            text=True,
            timeout=timeout,
            cwd=cwd,
            shell=False,
            check=False,
        )

    def _read_text_safe(self, path: Path) -> str | None:
        try:
            return path.read_text(encoding="utf-8").strip()
        except PermissionError:
            if str(path) in ALLOWED_PROC_PATHS and shutil.which("sudo"):
                try:
                    proc = self._run(["sudo", "-n", "cat", str(path)], timeout=3)
                    if proc.returncode == 0:
                        return proc.stdout.strip()
                except subprocess.SubprocessError:
                    return None
            return None
        except OSError:
            return None

    def _write_proc(self, path_str: str, value: str) -> None:
        if path_str not in ALLOWED_PROC_PATHS:
            raise PermissionError(f"Path proc tidak diizinkan: {path_str}")
        target = Path(path_str)
        if not target.exists():
            raise DriverExecutionError(
                f"Node Ki-Kernel tidak ditemukan: {path_str}. Pastikan Ki-Kernel aktif."
            )
        try:
            target.write_text(f"{value}\n", encoding="utf-8")
            return
        except PermissionError:
            pass
        except OSError as exc:
            raise DriverExecutionError(f"Gagal menulis ke {path_str}: {exc}") from exc

        if not shutil.which("sudo"):
            raise DriverExecutionError(f"Izin ditolak saat menulis ke {path_str}.")
        try:
            proc = self._run(
                ["sudo", "-n", "tee", path_str],
                timeout=5,
                input_text=f"{value}\n",
            )
        except subprocess.SubprocessError as exc:
            raise DriverExecutionError(f"Gagal menjalankan sudo tee {path_str}: {exc}") from exc
        if proc.returncode != 0:
            err = (proc.stderr or proc.stdout).strip()
            raise DriverExecutionError(
                f"Gagal menulis {path_str} via sudo: {err or 'permission denied'}"
            )

    def _read_zram(self) -> dict[str, Any]:
        zram_dir = Path("/sys/block/zram0")
        if zram_dir.is_dir():
            disksize_raw = self._read_text_safe(zram_dir / "disksize")
            mm_stat_raw = self._read_text_safe(zram_dir / "mm_stat")
            algo_raw = self._read_text_safe(zram_dir / "comp_algorithm") or "zstd"

            algo = "zstd"
            bracket_match = re.search(r"\[([^\]]+)\]", algo_raw)
            if bracket_match:
                algo = bracket_match.group(1)
            elif algo_raw.split():
                algo = algo_raw.split()[0]

            total_bytes = int(disksize_raw) if (disksize_raw and disksize_raw.isdigit()) else 0
            used_bytes = 0
            if mm_stat_raw:
                parts = mm_stat_raw.split()
                if parts and parts[0].isdigit():
                    used_bytes = int(parts[0])
            if total_bytes > 0:
                total_mb = int(total_bytes / (1024 * 1024))
                used_mb = int(used_bytes / (1024 * 1024))
                pct = round((used_bytes / total_bytes) * 100.0, 1)
                return {
                    "used_mb": used_mb,
                    "total_mb": total_mb,
                    "percent": pct,
                    "algo": algo,
                }

        swap = self._psutil.swap_memory()
        return {
            "used_mb": int(swap.used / (1024 * 1024)),
            "total_mb": int(swap.total / (1024 * 1024)),
            "percent": round(float(swap.percent), 1),
            "algo": "swap",
        }

    def _read_ips(self) -> tuple[str, str]:
        tailscale_ip = "-"
        wifi_ip = "-"

        if shutil.which("tailscale"):
            try:
                proc = self._run(["tailscale", "ip", "-4"], timeout=2)
                if proc.returncode == 0 and proc.stdout.strip():
                    tailscale_ip = proc.stdout.strip().splitlines()[0].strip()
            except subprocess.SubprocessError:
                pass

        try:
            addrs = self._psutil.net_if_addrs()
            preferred_ifaces = ("wlan0", "eth0", "enp", "wlp")
            fallback_ip = None
            for iface, addr_list in addrs.items():
                for addr in addr_list:
                    if addr.family != socket.AF_INET:
                        continue
                    ip = addr.address
                    if ip.startswith("127."):
                        continue
                    if iface == "tailscale0" and tailscale_ip == "-":
                        tailscale_ip = ip
                        continue
                    if iface.startswith(("docker", "br-", "veth", "tailscale")):
                        continue
                    if iface.startswith(preferred_ifaces) and wifi_ip == "-":
                        wifi_ip = ip
                    elif fallback_ip is None:
                        fallback_ip = ip
            if wifi_ip == "-" and fallback_ip:
                wifi_ip = fallback_ip
        except Exception:
            pass

        return tailscale_ip, wifi_ip

    def get_battery(self) -> dict[str, Any]:
        bat_dir = Path("/sys/class/power_supply/battery")
        cap_raw = self._read_text_safe(bat_dir / "capacity")
        status_raw = self._read_text_safe(bat_dir / "status") or "Unknown"
        temp_raw = self._read_text_safe(bat_dir / "temp")
        volt_raw = self._read_text_safe(bat_dir / "voltage_now")
        curr_raw = self._read_text_safe(bat_dir / "current_now")

        bypass_raw = self._read_text_safe(Path("/proc/bypass_charging"))
        fast_raw = self._read_text_safe(Path("/proc/fast_charge"))
        profile_raw = self._read_text_safe(Path("/proc/ki_profile"))

        capacity = int(cap_raw) if (cap_raw and cap_raw.lstrip("-").isdigit()) else 0
        temp_c = (
            round(int(temp_raw) / 10.0, 1)
            if (temp_raw and temp_raw.lstrip("-").isdigit())
            else 0.0
        )

        voltage_mv = 0
        if volt_raw and volt_raw.lstrip("-").isdigit():
            v_int = int(volt_raw)
            voltage_mv = int(v_int / 1000) if abs(v_int) > 10000 else v_int

        current_ma = 0
        if curr_raw and curr_raw.lstrip("-").isdigit():
            c_int = int(curr_raw)
            current_ma = int(c_int / 1000) if abs(c_int) > 10000 else c_int

        bypass_charging = bypass_raw == "1"
        fast_charge = fast_raw == "1"
        ki_profile = 1
        if profile_raw and profile_raw.isdigit():
            p_val = int(profile_raw)
            if p_val in (0, 1, 2):
                ki_profile = p_val

        status = status_raw
        if bypass_charging and status_raw.lower() in ("not charging", "unknown", "full"):
            status = "Bypass / Idle"

        return {
            "capacity": capacity,
            "status": status,
            "temp_c": temp_c,
            "voltage_mv": voltage_mv,
            "current_ma": current_ma,
            "bypass_charging": bypass_charging,
            "fast_charge": fast_charge,
            "ki_profile": ki_profile,
        }

    def get_overview(self) -> dict[str, Any]:
        vm = self._psutil.virtual_memory()
        du = self._psutil.disk_usage("/")
        net = self._psutil.net_io_counters()
        tailscale_ip, wifi_ip = self._read_ips()
        try:
            load_avg = [round(x, 2) for x in os.getloadavg()]
        except OSError:
            load_avg = [0.0, 0.0, 0.0]

        return {
            "mode": "live",
            "hostname": socket.gethostname(),
            "uptime_seconds": max(0, int(time.time() - self._psutil.boot_time())),
            "kernel": platform.release(),
            "cpu_percent": round(float(self._psutil.cpu_percent(interval=0.05)), 1),
            "load_avg": load_avg,
            "ram": {
                "used_mb": int(vm.used / (1024 * 1024)),
                "total_mb": int(vm.total / (1024 * 1024)),
                "percent": round(float(vm.percent), 1),
            },
            "zram": self._read_zram(),
            "disk": {
                "used_gb": round(du.used / (1024**3), 1),
                "total_gb": round(du.total / (1024**3), 1),
                "percent": round(float(du.percent), 1),
            },
            "network": {
                "rx_mb": round(net.bytes_recv / (1024 * 1024), 1),
                "tx_mb": round(net.bytes_sent / (1024 * 1024), 1),
                "tailscale_ip": tailscale_ip,
                "wifi_ip": wifi_ip,
            },
            "battery": self.get_battery(),
            "links": load_links(),
        }

    def set_bypass(self, enabled: bool) -> dict[str, Any]:
        self._write_proc("/proc/bypass_charging", "1" if enabled else "0")
        return self.get_battery()

    def set_fast_charge(self, enabled: bool) -> dict[str, Any]:
        self._write_proc("/proc/fast_charge", "1" if enabled else "0")
        return self.get_battery()

    def set_profile(self, profile: int) -> dict[str, Any]:
        if isinstance(profile, bool) or profile not in (0, 1, 2):
            raise ValidationError("ki_profile harus bernilai 0, 1, atau 2.")
        self._write_proc("/proc/ki_profile", str(int(profile)))
        return self.get_battery()

    def _inspect_systemd_unit(self, name: str) -> dict[str, Any]:
        meta = SYSTEMD_UNIT_META[name]
        entry = {
            "name": name,
            "label": meta["label"],
            "active": False,
            "status": "unknown",
            "memory_mb": 0.0,
            "description": meta["description"],
        }
        if not shutil.which("systemctl"):
            return entry
        try:
            proc = self._run(
                [
                    "systemctl",
                    "show",
                    f"{name}.service",
                    "--property=ActiveState,SubState,MemoryCurrent,Description",
                    "--no-pager",
                ],
                timeout=5,
            )
        except subprocess.SubprocessError:
            return entry

        props: dict[str, str] = {}
        for line in proc.stdout.splitlines():
            if "=" in line:
                k, v = line.split("=", 1)
                props[k.strip()] = v.strip()

        active_state = props.get("ActiveState", "unknown")
        entry["status"] = active_state
        entry["active"] = active_state == "active"
        mem_raw = props.get("MemoryCurrent", "")
        if mem_raw.isdigit():
            mem_bytes = int(mem_raw)
            # systemd reports UINT64_MAX when memory accounting is unset
            if 0 < mem_bytes < (1 << 60):
                entry["memory_mb"] = round(mem_bytes / (1024 * 1024), 1)
        return entry

    def _list_docker_containers(self) -> list[dict[str, str]]:
        if not shutil.which("docker"):
            return []
        try:
            proc = self._run(["docker", "ps", "-a", "--format", "{{json .}}"], timeout=6)
        except subprocess.SubprocessError:
            return []
        if proc.returncode != 0:
            return []

        containers: list[dict[str, str]] = []
        for line in proc.stdout.splitlines():
            line = line.strip()
            if not line:
                continue
            try:
                item = json.loads(line)
            except json.JSONDecodeError:
                continue
            containers.append(
                {
                    "name": str(item.get("Names", "")),
                    "image": str(item.get("Image", "")),
                    "status": str(item.get("Status", "")),
                    "state": str(item.get("State", "")),
                    "ports": str(item.get("Ports", "")),
                }
            )
        return containers

    def get_services(self) -> dict[str, Any]:
        systemd_list = [self._inspect_systemd_unit(u["name"]) for u in SYSTEMD_UNITS]
        docker_list = self._list_docker_containers()
        return {
            "mode": "live",
            "systemd": systemd_list,
            "docker": docker_list,
        }

    def control_systemd(self, name: str, action: str) -> dict[str, Any]:
        validate_service_action(action)
        if name not in ALLOWED_SYSTEMD_UNITS:
            raise PermissionError(f"Unit systemd tidak diizinkan: {name!r}")
        cmd = (
            ["systemctl", action, f"{name}.service"]
            if os.geteuid() == 0
            else ["sudo", "-n", "systemctl", action, f"{name}.service"]
        )
        try:
            proc = self._run(cmd, timeout=20)
        except subprocess.SubprocessError as exc:
            raise DriverExecutionError(f"Gagal menjalankan systemctl {action} {name}: {exc}") from exc
        if proc.returncode != 0:
            err = (proc.stderr or proc.stdout).strip()
            raise DriverExecutionError(
                f"systemctl {action} {name} gagal (exit {proc.returncode}): {err}"
            )
        return self._inspect_systemd_unit(name)

    def control_docker(self, name: str, action: str) -> dict[str, Any]:
        validate_docker_name(name)
        validate_service_action(action)
        if not shutil.which("docker"):
            raise DriverExecutionError("Docker CLI tidak tersedia.")
        try:
            proc = self._run(["docker", action, name], timeout=30)
        except subprocess.SubprocessError as exc:
            raise DriverExecutionError(f"Gagal menjalankan docker {action} {name}: {exc}") from exc
        if proc.returncode != 0:
            err = (proc.stderr or proc.stdout).strip()
            if "no such container" in err.lower():
                raise NotFoundError(f"Container Docker tidak ditemukan: {name}")
            raise DriverExecutionError(
                f"docker {action} {name} gagal (exit {proc.returncode}): {err}"
            )

        for container in self._list_docker_containers():
            if container["name"] == name:
                return container
        return {
            "name": name,
            "image": "",
            "status": f"{action} completed",
            "state": "exited" if action == "stop" else "running",
            "ports": "",
        }

    def _tail_file(self, path: Path, lines: int) -> list[str]:
        if not path.is_file():
            return [f"File log belum tersedia: {path}"]
        try:
            with path.open("r", encoding="utf-8", errors="replace") as handle:
                return [line.rstrip("\n") for line in deque(handle, maxlen=lines)]
        except OSError as exc:
            return [f"Gagal membaca log {path}: {exc}"]

    def get_logs(self, source: str, lines: int) -> dict[str, Any]:
        if source not in ALLOWED_LOG_SOURCES:
            raise ValidationError(f"Sumber log tidak valid: {source!r}")
        clamped = max(10, min(300, int(lines)))

        if source in ("hermes-webui", "hermes-gateway", "poco-panel"):
            if not shutil.which("journalctl"):
                return {"source": source, "lines": ["journalctl tidak tersedia di sistem ini."]}
            try:
                proc = self._run(
                    [
                        "journalctl",
                        "-u",
                        f"{source}.service",
                        "-n",
                        str(clamped),
                        "--no-pager",
                        "-o",
                        "short-iso",
                    ],
                    timeout=8,
                )
                combined = proc.stdout.strip() or proc.stderr.strip()
                out_lines = combined.splitlines() if combined else ["Belum ada entri log."]
            except subprocess.SubprocessError as exc:
                out_lines = [f"Gagal mengambil log journalctl: {exc}"]
            return {"source": source, "lines": out_lines[-clamped:]}

        if source in ("9router", "uptime-kuma"):
            if not shutil.which("docker"):
                return {"source": source, "lines": ["Docker CLI tidak tersedia."]}
            try:
                proc = self._run(
                    ["docker", "logs", "--tail", str(clamped), "--timestamps", source],
                    timeout=8,
                )
                combined = "\n".join(
                    part for part in (proc.stdout.strip(), proc.stderr.strip()) if part
                )
                out_lines = combined.splitlines() if combined else ["Belum ada entri log."]
            except subprocess.SubprocessError as exc:
                out_lines = [f"Gagal mengambil log Docker: {exc}"]
            return {"source": source, "lines": out_lines[-clamped:]}

        logs_dir = _home_dir() / "logs"
        if source == "backup":
            return {"source": source, "lines": self._tail_file(logs_dir / "backup.log", clamped)}
        return {
            "source": source,
            "lines": self._tail_file(logs_dir / "docker-maintenance.log", clamped),
        }

    def get_backups(self) -> dict[str, Any]:
        backup_dir = _home_dir() / "backups"
        backups: list[dict[str, Any]] = []
        if backup_dir.is_dir():
            for archive in backup_dir.glob("poco-homeserver-*.tar.gz"):
                if not archive.is_file():
                    continue
                try:
                    stat = archive.stat()
                except OSError:
                    continue
                backups.append(
                    {
                        "filename": archive.name,
                        "size_bytes": int(stat.st_size),
                        "modified_iso": datetime.fromtimestamp(
                            stat.st_mtime, tz=timezone.utc
                        ).isoformat(timespec="seconds"),
                    }
                )
        backups.sort(key=lambda item: item["modified_iso"], reverse=True)

        rclone_remote = os.environ.get("RCLONE_REMOTE", "gdrive:poco-f4-backups")
        remote_name = rclone_remote.split(":", 1)[0]
        rclone_configured = False
        if shutil.which("rclone"):
            try:
                proc = self._run(["rclone", "listremotes"], timeout=5)
                if proc.returncode == 0:
                    remotes = {line.strip() for line in proc.stdout.splitlines()}
                    rclone_configured = f"{remote_name}:" in remotes
            except subprocess.SubprocessError:
                rclone_configured = False

        return {
            "backups": backups,
            "rclone_configured": rclone_configured,
            "rclone_remote": rclone_remote,
        }

    def _find_hermes_bin(self) -> str | None:
        local_bin = _home_dir() / ".local" / "bin" / "hermes"
        if local_bin.is_file() and os.access(local_bin, os.X_OK):
            return str(local_bin)
        return shutil.which("hermes")

    def run_action(self, action: str) -> dict[str, Any]:
        if action not in ALLOWED_ACTIONS:
            raise ValidationError(f"Aksi tidak dikenal: {action!r}")
        ts = _now_iso()
        home = _home_dir()

        if action == "reboot":
            systemctl_bin = shutil.which("systemctl")
            reboot_bin = shutil.which("reboot") or "/usr/sbin/reboot"
            if systemctl_bin:
                base_cmd = [systemctl_bin, "reboot"]
            else:
                base_cmd = [reboot_bin]
            reboot_cmd = base_cmd if os.geteuid() == 0 else ["sudo", "-n", *base_cmd]

            def _delayed_reboot() -> None:
                time.sleep(1.0)
                try:
                    subprocess.run(reboot_cmd, shell=False, check=False, timeout=10)
                except Exception:
                    pass

            threading.Thread(target=_delayed_reboot, daemon=True).start()
            return {
                "ok": True,
                "action": action,
                "output": "Perintah reboot dijadwalkan dalam 1 detik.",
                "timestamp": ts,
            }

        try:
            if action == "backup-now":
                script = home / "scripts" / "backup-homeserver.sh"
                if not script.is_file():
                    return {
                        "ok": False,
                        "action": action,
                        "output": f"Script backup tidak ditemukan: {script}",
                        "timestamp": ts,
                    }
                proc = self._run(["bash", str(script)], timeout=180)
            elif action == "docker-prune":
                script = home / "scripts" / "docker-maintenance.sh"
                if script.is_file():
                    proc = self._run(["bash", str(script)], timeout=120)
                else:
                    p1 = self._run(["docker", "image", "prune", "-f"], timeout=60)
                    p2 = self._run(
                        ["docker", "builder", "prune", "-f", "--keep-storage=500MB"],
                        timeout=60,
                    )
                    combined = "\n".join(
                        part
                        for part in (p1.stdout.strip(), p1.stderr.strip(), p2.stdout.strip(), p2.stderr.strip())
                        if part
                    )
                    return {
                        "ok": p1.returncode == 0 and p2.returncode == 0,
                        "action": action,
                        "output": combined or "Docker prune selesai.",
                        "timestamp": ts,
                    }
            elif action == "update-stack":
                stack_dir = home / "stacks" / "homeserver"
                if not stack_dir.is_dir():
                    return {
                        "ok": False,
                        "action": action,
                        "output": f"Direktori stack Docker tidak ditemukan: {stack_dir}",
                        "timestamp": ts,
                    }
                p1 = self._run(
                    ["docker", "compose", "pull"], timeout=180, cwd=str(stack_dir)
                )
                p2 = self._run(
                    ["docker", "compose", "up", "-d"], timeout=120, cwd=str(stack_dir)
                )
                combined = "\n".join(
                    part
                    for part in (p1.stdout.strip(), p1.stderr.strip(), p2.stdout.strip(), p2.stderr.strip())
                    if part
                )
                return {
                    "ok": p1.returncode == 0 and p2.returncode == 0,
                    "action": action,
                    "output": combined or "Stack Docker berhasil diperbarui.",
                    "timestamp": ts,
                }
            elif action in ("hermes-doctor", "hermes-update"):
                hermes_bin = self._find_hermes_bin()
                if not hermes_bin:
                    return {
                        "ok": False,
                        "action": action,
                        "output": "Binary 'hermes' tidak ditemukan di ~/.local/bin atau PATH.",
                        "timestamp": ts,
                    }
                subcmd = "doctor" if action == "hermes-doctor" else "update"
                proc = self._run([hermes_bin, subcmd], timeout=120)
            else:
                raise ValidationError(f"Aksi tidak dikenal: {action!r}")
        except subprocess.TimeoutExpired:
            return {
                "ok": False,
                "action": action,
                "output": f"Perintah '{action}' melebihi batas waktu eksekusi.",
                "timestamp": ts,
            }
        except OSError as exc:
            return {
                "ok": False,
                "action": action,
                "output": f"Gagal menjalankan '{action}': {exc}",
                "timestamp": ts,
            }

        combined = "\n".join(
            part for part in (proc.stdout.strip(), proc.stderr.strip()) if part
        )
        return {
            "ok": proc.returncode == 0,
            "action": action,
            "output": combined or f"Aksi '{action}' selesai (exit {proc.returncode}).",
            "timestamp": ts,
        }


_driver_lock = threading.Lock()
_demo_driver: DemoSystemDriver | None = None
_live_driver: LiveSystemDriver | None = None


def get_driver() -> tuple[str, DemoSystemDriver | LiveSystemDriver]:
    """Return ``(mode, driver_instance)`` according to current environment."""
    global _demo_driver, _live_driver
    mode = detect_mode()
    with _driver_lock:
        if mode == "demo":
            if _demo_driver is None:
                _demo_driver = DemoSystemDriver()
            return mode, _demo_driver
        if _live_driver is None:
            _live_driver = LiveSystemDriver()
        return mode, _live_driver
