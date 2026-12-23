"""Comprehensive automated test suite for POCO Panel FastAPI backend."""

from __future__ import annotations

import os
import stat
import sys
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

PANEL_DIR = Path(__file__).resolve().parent.parent
if str(PANEL_DIR) not in sys.path:
    sys.path.insert(0, str(PANEL_DIR))

import app as panel_app  # noqa: E402
import system_drivers as drivers  # noqa: E402


@pytest.fixture(autouse=True)
def isolated_demo_env(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """Force demo mode, clean HOME config dir, and fresh DemoSystemDriver per test."""
    monkeypatch.setenv("POCO_PANEL_DEMO", "1")
    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.delenv("POCO_PANEL_PASSWORD", raising=False)
    drivers._demo_driver = None
    return tmp_path


@pytest.fixture()
def client() -> TestClient:
    return TestClient(panel_app.app)


# ---------------------------------------------------------------------------
# 1. Static Assets & Path Traversal Protection
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("path", "expected_ct"),
    [
        ("/", "text/html"),
        ("/styles.css", "text/css"),
        ("/app.js", "application/javascript"),
        ("/manifest.json", "application/json"),
        ("/icon.svg", "image/svg+xml"),
    ],
)
def test_static_assets_return_200(
    client: TestClient, path: str, expected_ct: str
) -> None:
    resp = client.get(path)
    assert resp.status_code == 200
    assert expected_ct in resp.headers.get("content-type", "")
    assert len(resp.content) > 0


def test_static_path_traversal_blocked(client: TestClient) -> None:
    resp = client.get("/../app.py")
    assert resp.status_code == 404
    resp_api = client.get("/api/nonexistent")
    assert resp_api.status_code == 404


# ---------------------------------------------------------------------------
# 2. Health & Overview Schema Contract
# ---------------------------------------------------------------------------


def test_health_endpoint(client: TestClient) -> None:
    resp = client.get("/api/health")
    assert resp.status_code == 200
    data = resp.json()
    assert data == {"status": "ok", "mode": "demo", "version": "1.0.0"}


def test_overview_schema_matches_frontend_contract(client: TestClient) -> None:
    resp = client.get("/api/overview")
    assert resp.status_code == 200
    data = resp.json()

    assert data["mode"] == "demo"
    assert isinstance(data["hostname"], str) and data["hostname"]
    assert isinstance(data["uptime_seconds"], int) and data["uptime_seconds"] >= 0
    assert isinstance(data["kernel"], str) and data["kernel"]
    assert isinstance(data["cpu_percent"], (int, float))
    assert isinstance(data["load_avg"], list) and len(data["load_avg"]) == 3

    for key in ("used_mb", "total_mb", "percent"):
        assert key in data["ram"]
    for key in ("used_mb", "total_mb", "percent", "algo"):
        assert key in data["zram"]
    for key in ("used_gb", "total_gb", "percent"):
        assert key in data["disk"]
    for key in ("rx_mb", "tx_mb", "tailscale_ip", "wifi_ip"):
        assert key in data["network"]

    bat = data["battery"]
    assert set(bat.keys()) == {
        "capacity",
        "status",
        "temp_c",
        "voltage_mv",
        "current_ma",
        "bypass_charging",
        "fast_charge",
        "ki_profile",
    }
    assert isinstance(bat["bypass_charging"], bool)
    assert isinstance(bat["fast_charge"], bool)
    assert bat["ki_profile"] in (0, 1, 2)

    links = data["links"]
    assert set(links.keys()) == {
        "tailnet_host",
        "hermes_webui",
        "nine_router",
        "uptime_kuma",
    }


# ---------------------------------------------------------------------------
# 3. Power & Ki-Kernel Controls
# ---------------------------------------------------------------------------


def test_power_bypass_and_fast_charge_mutate_demo_state(client: TestClient) -> None:
    r_off = client.post("/api/power/bypass", json={"enabled": False})
    assert r_off.status_code == 200
    body_off = r_off.json()
    assert body_off["ok"] is True
    assert body_off["battery"]["bypass_charging"] is False
    assert body_off["battery"]["status"] == "Charging"

    r_fc = client.post("/api/power/fast-charge", json={"enabled": True})
    assert r_fc.status_code == 200
    body_fc = r_fc.json()
    assert body_fc["ok"] is True
    assert body_fc["battery"]["fast_charge"] is True

    # Confirm persisted in subsequent overview poll
    ov = client.get("/api/overview").json()
    assert ov["battery"]["bypass_charging"] is False
    assert ov["battery"]["fast_charge"] is True

    r_on = client.post("/api/power/bypass", json={"enabled": True})
    assert r_on.status_code == 200
    assert r_on.json()["battery"]["bypass_charging"] is True
    assert r_on.json()["battery"]["status"] == "Bypass / Idle"


@pytest.mark.parametrize("profile", [0, 1, 2])
def test_power_profile_valid_values(client: TestClient, profile: int) -> None:
    resp = client.post("/api/power/profile", json={"profile": profile})
    assert resp.status_code == 200
    data = resp.json()
    assert data["ok"] is True
    assert data["battery"]["ki_profile"] == profile
    assert client.get("/api/overview").json()["battery"]["ki_profile"] == profile


@pytest.mark.parametrize("bad_profile", [9, -1, 3, True, "fast"])
def test_power_profile_invalid_rejected(client: TestClient, bad_profile: object) -> None:
    resp = client.post("/api/power/profile", json={"profile": bad_profile})
    assert resp.status_code in (400, 422)


# ---------------------------------------------------------------------------
# 4. Power Config & Telegram Secret Protection
# ---------------------------------------------------------------------------


def test_power_config_get_post_and_secret_protection(
    client: TestClient, isolated_demo_env: Path
) -> None:
    initial = client.get("/api/power/config")
    assert initial.status_code == 200
    init_data = initial.json()
    assert init_data["resume_pct"] == 45
    assert init_data["pause_pct"] == 55
    assert init_data["max_temp_c"] == 40
    assert init_data["telegram_configured"] is False
    assert "telegram_bot_token" not in init_data

    secret_token = "123456789:AAH_super_secret_token_xyz"
    save = client.post(
        "/api/power/config",
        json={
            "resume_pct": 40,
            "pause_pct": 60,
            "max_temp_c": 42,
            "telegram_bot_token": secret_token,
            "telegram_chat_id": "987654321",
        },
    )
    assert save.status_code == 200
    saved = save.json()
    assert saved["ok"] is True
    assert saved["resume_pct"] == 40
    assert saved["pause_pct"] == 60
    assert saved["max_temp_c"] == 42
    assert saved["telegram_configured"] is True
    assert saved["telegram_chat_id"] == "987654321"
    assert "telegram_bot_token" not in saved
    assert secret_token not in save.text

    # Re-fetch on GET must never leak bot token
    fetched = client.get("/api/power/config")
    assert fetched.status_code == 200
    assert secret_token not in fetched.text
    assert fetched.json()["telegram_configured"] is True
    assert fetched.json()["telegram_chat_id"] == "987654321"

    # Check chmod 600 on watchdog env file
    env_file = isolated_demo_env / ".config" / "poco-watchdog.env"
    assert env_file.is_file()
    mode = stat.S_IMODE(env_file.stat().st_mode)
    assert mode == 0o600


@pytest.mark.parametrize(
    "bad_payload",
    [
        {"resume_pct": 60, "pause_pct": 60, "max_temp_c": 40},  # resume == pause
        {"resume_pct": 65, "pause_pct": 55, "max_temp_c": 40},  # resume > pause
        {"resume_pct": 10, "pause_pct": 55, "max_temp_c": 40},  # resume < 20
        {"resume_pct": 75, "pause_pct": 85, "max_temp_c": 40},  # resume > 70
        {"resume_pct": 30, "pause_pct": 35, "max_temp_c": 40},  # pause < 40
        {"resume_pct": 45, "pause_pct": 95, "max_temp_c": 40},  # pause > 85
        {"resume_pct": 45, "pause_pct": 55, "max_temp_c": 30},  # temp < 35
        {"resume_pct": 45, "pause_pct": 55, "max_temp_c": 55},  # temp > 50
    ],
)
def test_power_config_validation_rejects_invalid_ranges(
    client: TestClient, bad_payload: dict[str, int]
) -> None:
    resp = client.post("/api/power/config", json=bad_payload)
    assert resp.status_code in (400, 422)


# ---------------------------------------------------------------------------
# 5. Services (Systemd & Docker) + Allowlist & Command Injection Protection
# ---------------------------------------------------------------------------


def test_services_list_and_controls(client: TestClient) -> None:
    resp = client.get("/api/services")
    assert resp.status_code == 200
    data = resp.json()
    assert data["mode"] == "demo"
    sys_names = {u["name"] for u in data["systemd"]}
    assert sys_names == {
        "hermes-webui",
        "hermes-gateway",
        "docker",
        "tailscaled",
        "ssh",
        "cron",
    }
    assert any(c["name"] == "9router" for c in data["docker"])
    assert any(c["name"] == "uptime-kuma" for c in data["docker"])

    # Stop -> Start -> Restart systemd unit
    r_stop = client.post("/api/services/systemd/hermes-webui/stop")
    assert r_stop.status_code == 200
    assert r_stop.json()["service"]["active"] is False

    r_start = client.post("/api/services/systemd/hermes-webui/start")
    assert r_start.status_code == 200
    assert r_start.json()["service"]["active"] is True

    # Stop -> Restart docker container
    d_stop = client.post("/api/services/docker/9router/stop")
    assert d_stop.status_code == 200
    assert d_stop.json()["container"]["state"] == "exited"

    d_restart = client.post("/api/services/docker/9router/restart")
    assert d_restart.status_code == 200
    assert d_restart.json()["container"]["state"] == "running"


@pytest.mark.parametrize(
    ("endpoint", "expected_codes"),
    [
        ("/api/services/systemd/hermes-webui;id/restart", (400, 403)),
        ("/api/services/systemd/systemd-journald/restart", (400, 403)),
        ("/api/services/systemd/poco-panel/stop", (400, 403)),
        ("/api/services/systemd/hermes-webui/reload", (400, 403)),
        ("/api/services/systemd/hermes-webui/status;id", (400, 403)),
        ("/api/services/docker/9router;id/restart", (400, 403)),
        ("/api/services/docker/$(whoami)/restart", (400, 403)),
        ("/api/services/docker/-rf/restart", (400, 403)),
        ("/api/services/docker/9router/rm", (400, 403)),
    ],
)
def test_services_reject_injection_and_disallowed_units(
    client: TestClient, endpoint: str, expected_codes: tuple[int, ...]
) -> None:
    resp = client.post(endpoint)
    assert resp.status_code in expected_codes


# ---------------------------------------------------------------------------
# 6. Logs, Backups & Maintenance Actions
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "source",
    [
        "hermes-webui",
        "hermes-gateway",
        "9router",
        "uptime-kuma",
        "backup",
        "docker-maintenance",
        "poco-panel",
    ],
)
def test_logs_valid_sources(client: TestClient, source: str) -> None:
    resp = client.get(f"/api/logs?source={source}&lines=50")
    assert resp.status_code == 200
    data = resp.json()
    assert data["source"] == source
    assert isinstance(data["lines"], list)
    assert len(data["lines"]) > 0


@pytest.mark.parametrize("bad_source", ["etc-passwd", "../etc/shadow", "ssh;id", "kernel"])
def test_logs_invalid_source_rejected(client: TestClient, bad_source: str) -> None:
    resp = client.get(f"/api/logs?source={bad_source}&lines=50")
    assert resp.status_code == 400


def test_backups_and_maintenance_actions(client: TestClient) -> None:
    before = client.get("/api/backups")
    assert before.status_code == 200
    before_data = before.json()
    assert isinstance(before_data["backups"], list)
    assert isinstance(before_data["rclone_configured"], bool)
    assert isinstance(before_data["rclone_remote"], str)
    initial_count = len(before_data["backups"])

    run_backup = client.post("/api/actions/backup-now")
    assert run_backup.status_code == 200
    bk_body = run_backup.json()
    assert bk_body["ok"] is True
    assert bk_body["action"] == "backup-now"
    assert bk_body["output"]
    assert bk_body["timestamp"]

    after = client.get("/api/backups").json()
    assert len(after["backups"]) == initial_count + 1

    # Other allowlisted actions
    for act in ("docker-prune", "update-stack", "hermes-doctor", "hermes-update"):
        r = client.post(f"/api/actions/{act}")
        assert r.status_code == 200
        assert r.json()["ok"] is True
        assert r.json()["action"] == act

    # Disallowed action rejected
    bad_act = client.post("/api/actions/rm-rf")
    assert bad_act.status_code == 400


def test_reboot_requires_explicit_confirmation(client: TestClient) -> None:
    # Missing body
    r1 = client.post("/api/actions/reboot")
    assert r1.status_code == 400

    # confirm: false
    r2 = client.post("/api/actions/reboot", json={"confirm": False})
    assert r2.status_code == 400

    # confirm: true
    r3 = client.post("/api/actions/reboot", json={"confirm": True})
    assert r3.status_code == 200
    assert r3.json()["ok"] is True
    assert r3.json()["action"] == "reboot"


# ---------------------------------------------------------------------------
# 7. Quick Links Persistence & URL Validation
# ---------------------------------------------------------------------------


def test_links_validate_and_persist(client: TestClient) -> None:
    get_init = client.get("/api/links")
    assert get_init.status_code == 200
    assert set(get_init.json().keys()) == {
        "tailnet_host",
        "hermes_webui",
        "nine_router",
        "uptime_kuma",
    }

    # Invalid scheme rejected (XSS / javascript: / ftp:)
    bad = client.post(
        "/api/links",
        json={"hermes_webui": "javascript:alert(1)"},
    )
    assert bad.status_code == 400

    bad_host = client.post(
        "/api/links",
        json={"tailnet_host": "http://bad host/path"},
    )
    assert bad_host.status_code == 400

    # Valid update persists
    ok = client.post(
        "/api/links",
        json={
            "tailnet_host": "poco-f4.my-tailnet.ts.net",
            "hermes_webui": "https://poco-f4.my-tailnet.ts.net",
            "nine_router": "https://poco-f4.my-tailnet.ts.net:8443",
            "uptime_kuma": "https://poco-f4.my-tailnet.ts.net:9443",
        },
    )
    assert ok.status_code == 200
    assert ok.json()["ok"] is True

    persisted = client.get("/api/links").json()
    assert persisted["tailnet_host"] == "poco-f4.my-tailnet.ts.net"
    assert persisted["hermes_webui"] == "https://poco-f4.my-tailnet.ts.net"
    assert persisted["nine_router"] == "https://poco-f4.my-tailnet.ts.net:8443"
    assert persisted["uptime_kuma"] == "https://poco-f4.my-tailnet.ts.net:9443"


# ---------------------------------------------------------------------------
# 8. Optional Password Auth Flow
# ---------------------------------------------------------------------------


def test_optional_password_auth_flow(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Default: auth disabled
    st_open = client.get("/api/auth/status").json()
    assert st_open == {"auth_required": False, "authenticated": True}

    # Enable password auth
    monkeypatch.setenv("POCO_PANEL_PASSWORD", "s3cr3t-poco-pass")

    st_locked = client.get("/api/auth/status").json()
    assert st_locked == {"auth_required": True, "authenticated": False}

    # Protected endpoints blocked without auth
    assert client.get("/api/overview").status_code == 401
    assert client.post("/api/power/bypass", json={"enabled": False}).status_code == 401

    # Health remains accessible for systemd/installer healthcheck
    assert client.get("/api/health").status_code == 200

    # Wrong password fails
    bad_login = client.post("/api/auth/login", json={"password": "wrong"})
    assert bad_login.status_code == 401

    # Header token works
    hdr_resp = client.get(
        "/api/overview", headers={"X-Panel-Token": "s3cr3t-poco-pass"}
    )
    assert hdr_resp.status_code == 200

    # Cookie login flow works
    good_login = client.post(
        "/api/auth/login", json={"password": "s3cr3t-poco-pass"}
    )
    assert good_login.status_code == 200
    assert good_login.json() == {"ok": True, "authenticated": True}
    assert "poco_panel_token" in good_login.cookies

    assert client.get("/api/auth/status").json() == {
        "auth_required": True,
        "authenticated": True,
    }
    assert client.get("/api/overview").status_code == 200

    # Logout clears session
    logout = client.post("/api/auth/logout")
    assert logout.status_code == 200
    assert client.get("/api/overview").status_code == 401
