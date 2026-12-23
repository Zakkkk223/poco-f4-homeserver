"""FastAPI backend for POCO Panel — Web Control Center for POCO F4 (munch) Home Server."""

from __future__ import annotations

import hmac
import os
from pathlib import Path
from typing import Any

from fastapi import Body, Depends, FastAPI, HTTPException, Query, Request, Response
from fastapi.responses import FileResponse
from pydantic import BaseModel, field_validator

try:
    from . import system_drivers as drivers
except ImportError:
    import system_drivers as drivers

APP_VERSION = "1.0.0"
AUTH_COOKIE_NAME = "poco_panel_token"
STATIC_DIR = Path(__file__).resolve().parent / "static"

STATIC_MEDIA_TYPES: dict[str, str] = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".ico": "image/x-icon",
}

app = FastAPI(
    title="POCO Panel API",
    version=APP_VERSION,
    docs_url=None,
    redoc_url=None,
)


@app.middleware("http")
async def add_security_headers(request: Request, call_next: Any) -> Response:
    response: Response = await call_next(request)
    response.headers.setdefault("X-Content-Type-Options", "nosniff")
    response.headers.setdefault("X-Frame-Options", "SAMEORIGIN")
    response.headers.setdefault("Referrer-Policy", "no-referrer")
    if request.url.path.startswith("/api/"):
        response.headers.setdefault("Cache-Control", "no-store")
    return response


# ---------------------------------------------------------------------------
# Request Schemas
# ---------------------------------------------------------------------------


class LoginRequest(BaseModel):
    password: str


class ToggleRequest(BaseModel):
    enabled: bool


class ProfileRequest(BaseModel):
    profile: int

    @field_validator("profile", mode="before")
    @classmethod
    def reject_bool(cls, v: Any) -> Any:
        if isinstance(v, bool):
            raise ValueError("profile harus berupa angka 0, 1, atau 2")
        return v


class PowerConfigRequest(BaseModel):
    resume_pct: int
    pause_pct: int
    max_temp_c: int
    telegram_bot_token: str | None = None
    telegram_chat_id: str | None = None

    @field_validator("resume_pct", "pause_pct", "max_temp_c", mode="before")
    @classmethod
    def reject_bool(cls, v: Any) -> Any:
        if isinstance(v, bool):
            raise ValueError("nilai harus berupa bilangan bulat")
        return v


class ActionRequest(BaseModel):
    confirm: bool = False


class LinksRequest(BaseModel):
    tailnet_host: str | None = None
    hermes_webui: str | None = None
    nine_router: str | None = None
    uptime_kuma: str | None = None


# ---------------------------------------------------------------------------
# Optional Lightweight Auth
# ---------------------------------------------------------------------------


def _configured_password() -> str:
    return os.environ.get("POCO_PANEL_PASSWORD", "")


def _is_authenticated(request: Request) -> bool:
    expected = _configured_password()
    if not expected:
        return True
    header_token = request.headers.get("X-Panel-Token", "")
    if header_token and hmac.compare_digest(header_token, expected):
        return True
    cookie_token = request.cookies.get(AUTH_COOKIE_NAME, "")
    if cookie_token and hmac.compare_digest(cookie_token, expected):
        return True
    return False


def require_auth(request: Request) -> None:
    if not _is_authenticated(request):
        raise HTTPException(status_code=401, detail="Autentikasi diperlukan.")


# ---------------------------------------------------------------------------
# Auth & Health Endpoints
# ---------------------------------------------------------------------------


@app.get("/api/health")
def api_health() -> dict[str, str]:
    return {
        "status": "ok",
        "mode": drivers.detect_mode(),
        "version": APP_VERSION,
    }


@app.get("/api/auth/status")
def api_auth_status(request: Request) -> dict[str, bool]:
    auth_required = bool(_configured_password())
    return {
        "auth_required": auth_required,
        "authenticated": _is_authenticated(request),
    }


@app.post("/api/auth/login")
def api_auth_login(
    payload: LoginRequest, request: Request, response: Response
) -> dict[str, bool]:
    expected = _configured_password()
    if not expected:
        return {"ok": True, "authenticated": True}
    if not hmac.compare_digest(payload.password, expected):
        raise HTTPException(status_code=401, detail="Password tidak valid.")

    is_https = (
        request.url.scheme == "https"
        or request.headers.get("x-forwarded-proto", "").lower() == "https"
    )
    response.set_cookie(
        key=AUTH_COOKIE_NAME,
        value=expected,
        httponly=True,
        samesite="lax",
        secure=is_https,
        path="/",
        max_age=60 * 60 * 24 * 7,
    )
    return {"ok": True, "authenticated": True}


@app.post("/api/auth/logout")
def api_auth_logout(response: Response) -> dict[str, bool]:
    response.delete_cookie(key=AUTH_COOKIE_NAME, path="/")
    return {"ok": True, "authenticated": not bool(_configured_password())}


# ---------------------------------------------------------------------------
# Telemetry & Overview
# ---------------------------------------------------------------------------


@app.get("/api/overview", dependencies=[Depends(require_auth)])
def api_overview() -> dict[str, Any]:
    _, driver = drivers.get_driver()
    return driver.get_overview()


# ---------------------------------------------------------------------------
# Power & Ki-Kernel Controls
# ---------------------------------------------------------------------------


@app.post("/api/power/bypass", dependencies=[Depends(require_auth)])
def api_power_bypass(payload: ToggleRequest) -> dict[str, Any]:
    _, driver = drivers.get_driver()
    try:
        battery = driver.set_bypass(payload.enabled)
    except drivers.DriverExecutionError as exc:
        raise HTTPException(status_code=503, detail=str(exc)) from exc
    return {"ok": True, "battery": battery}


@app.post("/api/power/fast-charge", dependencies=[Depends(require_auth)])
def api_power_fast_charge(payload: ToggleRequest) -> dict[str, Any]:
    _, driver = drivers.get_driver()
    try:
        battery = driver.set_fast_charge(payload.enabled)
    except drivers.DriverExecutionError as exc:
        raise HTTPException(status_code=503, detail=str(exc)) from exc
    return {"ok": True, "battery": battery}


@app.post("/api/power/profile", dependencies=[Depends(require_auth)])
def api_power_profile(payload: ProfileRequest) -> dict[str, Any]:
    if isinstance(payload.profile, bool) or payload.profile not in (0, 1, 2):
        raise HTTPException(
            status_code=400,
            detail="Profil Ki-Kernel harus bernilai 0 (Hemat Daya), 1 (Seimbang), atau 2 (Performa).",
        )
    _, driver = drivers.get_driver()
    try:
        battery = driver.set_profile(payload.profile)
    except drivers.ValidationError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except drivers.DriverExecutionError as exc:
        raise HTTPException(status_code=503, detail=str(exc)) from exc
    return {"ok": True, "battery": battery}


@app.get("/api/power/config", dependencies=[Depends(require_auth)])
def api_get_power_config() -> dict[str, Any]:
    return drivers.load_power_config()


@app.post("/api/power/config", dependencies=[Depends(require_auth)])
def api_post_power_config(payload: PowerConfigRequest) -> dict[str, Any]:
    try:
        updated = drivers.save_power_config(
            resume_pct=payload.resume_pct,
            pause_pct=payload.pause_pct,
            max_temp_c=payload.max_temp_c,
            telegram_bot_token=payload.telegram_bot_token,
            telegram_chat_id=payload.telegram_chat_id,
        )
    except drivers.ValidationError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    return {"ok": True, **updated}


# ---------------------------------------------------------------------------
# Services (Systemd & Docker)
# ---------------------------------------------------------------------------


@app.get("/api/services", dependencies=[Depends(require_auth)])
def api_services() -> dict[str, Any]:
    _, driver = drivers.get_driver()
    return driver.get_services()


@app.post("/api/services/systemd/{name}/{action}", dependencies=[Depends(require_auth)])
def api_control_systemd(name: str, action: str) -> dict[str, Any]:
    if name not in drivers.ALLOWED_SYSTEMD_UNITS:
        raise HTTPException(
            status_code=403,
            detail=f"Unit systemd '{name}' tidak termasuk dalam daftar yang diizinkan.",
        )
    if action not in drivers.ALLOWED_SERVICE_ACTIONS:
        raise HTTPException(
            status_code=400,
            detail=f"Aksi '{action}' tidak valid. Gunakan start, stop, atau restart.",
        )
    _, driver = drivers.get_driver()
    try:
        service = driver.control_systemd(name, action)
    except PermissionError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    except drivers.ValidationError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except drivers.DriverExecutionError as exc:
        raise HTTPException(status_code=502, detail=str(exc)) from exc
    return {"ok": True, "name": name, "action": action, "service": service}


@app.post("/api/services/docker/{name}/{action}", dependencies=[Depends(require_auth)])
def api_control_docker(name: str, action: str) -> dict[str, Any]:
    try:
        drivers.validate_docker_name(name)
        drivers.validate_service_action(action)
    except drivers.ValidationError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc

    _, driver = drivers.get_driver()
    try:
        container = driver.control_docker(name, action)
    except drivers.ValidationError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except drivers.NotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except drivers.DriverExecutionError as exc:
        raise HTTPException(status_code=502, detail=str(exc)) from exc
    return {"ok": True, "name": name, "action": action, "container": container}


# ---------------------------------------------------------------------------
# Logs, Backups, Maintenance Actions & Quick Links
# ---------------------------------------------------------------------------


@app.get("/api/logs", dependencies=[Depends(require_auth)])
def api_logs(
    source: str = Query(..., description="Allowlisted log source"),
    lines: int = Query(default=100, description="Line count clamped to 10..300"),
) -> dict[str, Any]:
    if source not in drivers.ALLOWED_LOG_SOURCES:
        raise HTTPException(
            status_code=400,
            detail=f"Sumber log '{source}' tidak valid.",
        )
    clamped = max(10, min(300, lines))
    _, driver = drivers.get_driver()
    return driver.get_logs(source, clamped)


@app.get("/api/backups", dependencies=[Depends(require_auth)])
def api_backups() -> dict[str, Any]:
    _, driver = drivers.get_driver()
    return driver.get_backups()


@app.post("/api/actions/{action}", dependencies=[Depends(require_auth)])
def api_run_action(
    action: str,
    payload: ActionRequest | None = Body(default=None),
) -> dict[str, Any]:
    if action not in drivers.ALLOWED_ACTIONS:
        raise HTTPException(
            status_code=400,
            detail=f"Aksi '{action}' tidak dikenal.",
        )
    if action == "reboot":
        if payload is None or payload.confirm is not True:
            raise HTTPException(
                status_code=400,
                detail="Konfirmasi eksplisit diperlukan untuk reboot (kirim {\"confirm\": true}).",
            )
    _, driver = drivers.get_driver()
    try:
        return driver.run_action(action)
    except drivers.ValidationError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


@app.get("/api/links", dependencies=[Depends(require_auth)])
def api_get_links() -> dict[str, str]:
    return drivers.load_links()


@app.post("/api/links", dependencies=[Depends(require_auth)])
def api_post_links(payload: LinksRequest) -> dict[str, Any]:
    try:
        updated = drivers.save_links(
            {
                "tailnet_host": payload.tailnet_host,
                "hermes_webui": payload.hermes_webui,
                "nine_router": payload.nine_router,
                "uptime_kuma": payload.uptime_kuma,
            }
        )
    except drivers.ValidationError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    return {"ok": True, **updated}


# ---------------------------------------------------------------------------
# Static Frontend Files (SPA / PWA)
# ---------------------------------------------------------------------------


def _serve_static_file(relative_path: str) -> FileResponse:
    static_root = STATIC_DIR.resolve()
    candidate = (static_root / relative_path).resolve()
    try:
        candidate.relative_to(static_root)
    except ValueError as exc:
        raise HTTPException(status_code=404, detail="Not Found") from exc
    if not candidate.is_file():
        raise HTTPException(status_code=404, detail="Not Found")
    media_type = STATIC_MEDIA_TYPES.get(candidate.suffix.lower())
    return FileResponse(candidate, media_type=media_type)


@app.get("/", include_in_schema=False)
def serve_index() -> FileResponse:
    return _serve_static_file("index.html")


@app.get("/{asset_path:path}", include_in_schema=False)
def serve_static_asset(asset_path: str) -> FileResponse:
    if asset_path == "api" or asset_path.startswith("api/"):
        raise HTTPException(status_code=404, detail="Not Found")
    return _serve_static_file(asset_path)


if __name__ == "__main__":
    import uvicorn

    host = os.environ.get("POCO_PANEL_HOST", "127.0.0.1")
    port = int(os.environ.get("POCO_PANEL_PORT", "7777"))
    uvicorn.run(app, host=host, port=port)
