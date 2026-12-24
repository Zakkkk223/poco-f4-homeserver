pub mod drivers;
pub mod metrics;
pub mod models;
pub mod pty;

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use subtle::ConstantTimeEq;

use crate::drivers::{
    build_driver, detect_mode, load_links, load_power_config, save_links, save_power_config,
    DriverError, SystemDriver,
};
use crate::metrics::MetricsStore;
use crate::models::{
    is_allowed_action, is_allowed_log_source, is_allowed_service_action, is_allowed_systemd_unit,
    validate_docker_name, ActionRequest, AuthActionResponse, AuthStatusResponse, CaddyfileRequest,
    HealthResponse, LinksRequest, LinksSaveResponse, LoginRequest, LogsQuery, MetricsQuery,
    PowerConfigRequest, PowerConfigSaveResponse, PowerUpdateResponse, ProfileRequest,
    ToggleRequest, APP_VERSION, AUTH_COOKIE_NAME,
};

// Embedded PWA frontend assets (single-binary deployment on POCO F4!)
const EMBED_INDEX_HTML: &[u8] = include_bytes!("../static/index.html");
const EMBED_STYLES_CSS: &[u8] = include_bytes!("../static/styles.css");
const EMBED_APP_JS: &[u8] = include_bytes!("../static/app.js");
const EMBED_MANIFEST_JSON: &[u8] = include_bytes!("../static/manifest.json");
const EMBED_ICON_SVG: &[u8] = include_bytes!("../static/icon.svg");

#[derive(Clone)]
pub struct AppState {
    pub driver: Arc<dyn SystemDriver>,
    pub metrics: Arc<MetricsStore>,
}

impl AppState {
    pub fn new(driver: Arc<dyn SystemDriver>) -> Self {
        let metrics = Arc::new(MetricsStore::new_for_mode(driver.mode()));
        Self { driver, metrics }
    }

    pub fn start_background_tasks(&self) {
        self.metrics.spawn_collector(Arc::clone(&self.driver));
    }
}

fn configured_password() -> String {
    std::env::var("POCO_PANEL_PASSWORD").unwrap_or_default()
}

fn ct_eq_str(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in cookie_header.split(';') {
        let trimmed = pair.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn is_authenticated(headers: &HeaderMap) -> bool {
    let expected = configured_password();
    if expected.is_empty() {
        return true;
    }
    if let Some(tok) = headers.get("X-Panel-Token").and_then(|v| v.to_str().ok()) {
        if !tok.is_empty() && ct_eq_str(tok, &expected) {
            return true;
        }
    }
    if let Some(cookie_tok) = extract_cookie(headers, AUTH_COOKIE_NAME) {
        if !cookie_tok.is_empty() && ct_eq_str(&cookie_tok, &expected) {
            return true;
        }
    }
    false
}

fn json_error(status: StatusCode, detail: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "detail": detail.into() }))).into_response()
}

fn driver_error_to_response(err: DriverError) -> Response {
    match err {
        DriverError::Validation(m) => json_error(StatusCode::BAD_REQUEST, m),
        DriverError::Forbidden(m) => json_error(StatusCode::FORBIDDEN, m),
        DriverError::NotFound(m) => json_error(StatusCode::NOT_FOUND, m),
        DriverError::Execution(m) => json_error(StatusCode::SERVICE_UNAVAILABLE, m),
    }
}

async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let is_api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers
        .entry("x-content-type-options")
        .or_insert(HeaderValue::from_static("nosniff"));
    headers
        .entry("x-frame-options")
        .or_insert(HeaderValue::from_static("SAMEORIGIN"));
    headers
        .entry("referrer-policy")
        .or_insert(HeaderValue::from_static("no-referrer"));
    if is_api {
        headers
            .entry(header::CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-store"));
    }
    res
}

async fn require_auth_middleware(req: Request, next: Next) -> Response {
    if !is_authenticated(req.headers()) {
        return json_error(StatusCode::UNAUTHORIZED, "Autentikasi diperlukan.");
    }
    next.run(req).await
}

fn is_ws_authenticated(req: &Request) -> bool {
    if is_authenticated(req.headers()) {
        return true;
    }
    let expected = configured_password();
    if expected.is_empty() {
        return true;
    }
    if let Some(query) = req.uri().query() {
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            if k == "token" && !v.is_empty() && ct_eq_str(&v, &expected) {
                return true;
            }
        }
    }
    false
}

async fn require_ws_auth_middleware(req: Request, next: Next) -> Response {
    if !is_ws_authenticated(&req) {
        return json_error(StatusCode::UNAUTHORIZED, "Autentikasi diperlukan.");
    }
    next.run(req).await
}

// ---------------------------------------------------------------------------
// Public Auth & Health Handlers
// ---------------------------------------------------------------------------

async fn api_health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        mode: detect_mode().to_string(),
        version: APP_VERSION.to_string(),
    })
}

async fn api_auth_status(headers: HeaderMap) -> Json<AuthStatusResponse> {
    let auth_required = !configured_password().is_empty();
    Json(AuthStatusResponse {
        auth_required,
        authenticated: is_authenticated(&headers),
    })
}

async fn api_auth_login(headers: HeaderMap, Json(payload): Json<LoginRequest>) -> Response {
    let expected = configured_password();
    if expected.is_empty() {
        return Json(AuthActionResponse {
            ok: true,
            authenticated: true,
        })
        .into_response();
    }
    if !ct_eq_str(&payload.password, &expected) {
        return json_error(StatusCode::UNAUTHORIZED, "Password tidak valid.");
    }

    let is_https = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.eq_ignore_ascii_case("https"))
        .unwrap_or(false);

    let mut cookie = format!(
        "{AUTH_COOKIE_NAME}={expected}; HttpOnly; SameSite=Lax; Path=/; Max-Age=604800"
    );
    if is_https {
        cookie.push_str("; Secure");
    }

    let mut res = Json(AuthActionResponse {
        ok: true,
        authenticated: true,
    })
    .into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        res.headers_mut().append(header::SET_COOKIE, val);
    }
    res
}

async fn api_auth_logout() -> Response {
    let clear_cookie = format!("{AUTH_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0");
    let mut res = Json(AuthActionResponse {
        ok: true,
        authenticated: configured_password().is_empty(),
    })
    .into_response();
    if let Ok(val) = HeaderValue::from_str(&clear_cookie) {
        res.headers_mut().append(header::SET_COOKIE, val);
    }
    res
}

// ---------------------------------------------------------------------------
// Protected API Handlers
// ---------------------------------------------------------------------------

async fn api_overview(State(state): State<AppState>) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.get_overview()).await {
        Ok(data) => Json(data).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_power_bypass(
    State(state): State<AppState>,
    Json(payload): Json<ToggleRequest>,
) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.set_bypass(payload.enabled)).await {
        Ok(Ok(battery)) => Json(PowerUpdateResponse { ok: true, battery }).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_power_fast_charge(
    State(state): State<AppState>,
    Json(payload): Json<ToggleRequest>,
) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.set_fast_charge(payload.enabled)).await {
        Ok(Ok(battery)) => Json(PowerUpdateResponse { ok: true, battery }).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_power_profile(
    State(state): State<AppState>,
    Json(payload): Json<ProfileRequest>,
) -> Response {
    if !matches!(payload.profile, 0 | 1 | 2) {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Profil Ki-Kernel harus bernilai 0 (Hemat Daya), 1 (Seimbang), atau 2 (Performa).",
        );
    }
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.set_profile(payload.profile)).await {
        Ok(Ok(battery)) => Json(PowerUpdateResponse { ok: true, battery }).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_get_power_config() -> Response {
    Json(load_power_config()).into_response()
}

async fn api_post_power_config(Json(payload): Json<PowerConfigRequest>) -> Response {
    match save_power_config(&payload) {
        Ok(updated) => Json(PowerConfigSaveResponse {
            ok: true,
            resume_pct: updated.resume_pct,
            pause_pct: updated.pause_pct,
            max_temp_c: updated.max_temp_c,
            telegram_configured: updated.telegram_configured,
            telegram_chat_id: updated.telegram_chat_id,
        })
        .into_response(),
        Err(e) => driver_error_to_response(e),
    }
}

async fn api_services(State(state): State<AppState>) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.get_services()).await {
        Ok(data) => Json(data).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_control_systemd(
    State(state): State<AppState>,
    Path((name, action)): Path<(String, String)>,
) -> Response {
    if !is_allowed_systemd_unit(&name) {
        return json_error(
            StatusCode::FORBIDDEN,
            format!("Unit systemd '{name}' tidak termasuk dalam daftar yang diizinkan."),
        );
    }
    if !is_allowed_service_action(&action) {
        return json_error(
            StatusCode::BAD_REQUEST,
            format!("Aksi '{action}' tidak valid. Gunakan start, stop, atau restart."),
        );
    }
    let driver = state.driver.clone();
    let n = name.clone();
    let a = action.clone();
    match tokio::task::spawn_blocking(move || driver.control_systemd(&n, &a)).await {
        Ok(Ok(service)) => Json(crate::models::SystemdControlResponse {
            ok: true,
            name,
            action,
            service,
        })
        .into_response(),
        Ok(Err(DriverError::Execution(m))) => json_error(StatusCode::BAD_GATEWAY, m),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_control_docker(
    State(state): State<AppState>,
    Path((name, action)): Path<(String, String)>,
) -> Response {
    if let Err(msg) = validate_docker_name(&name) {
        return json_error(StatusCode::BAD_REQUEST, msg);
    }
    if !is_allowed_service_action(&action) {
        return json_error(
            StatusCode::BAD_REQUEST,
            format!("Aksi '{action}' tidak valid. Gunakan start, stop, atau restart."),
        );
    }
    let driver = state.driver.clone();
    let n = name.clone();
    let a = action.clone();
    match tokio::task::spawn_blocking(move || driver.control_docker(&n, &a)).await {
        Ok(Ok(container)) => Json(crate::models::DockerControlResponse {
            ok: true,
            name,
            action,
            container,
        })
        .into_response(),
        Ok(Err(DriverError::Execution(m))) => json_error(StatusCode::BAD_GATEWAY, m),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_logs(State(state): State<AppState>, Query(q): Query<LogsQuery>) -> Response {
    if !is_allowed_log_source(&q.source) {
        return json_error(
            StatusCode::BAD_REQUEST,
            format!("Sumber log '{}' tidak valid.", q.source),
        );
    }
    let clamped = q.lines.clamp(10, 300) as usize;
    let driver = state.driver.clone();
    let src = q.source;
    match tokio::task::spawn_blocking(move || driver.get_logs(&src, clamped)).await {
        Ok(Ok(data)) => Json(data).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_backups(State(state): State<AppState>) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.get_backups()).await {
        Ok(data) => Json(data).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_run_action(
    State(state): State<AppState>,
    Path(action): Path<String>,
    body: Option<Json<ActionRequest>>,
) -> Response {
    if !is_allowed_action(&action) {
        return json_error(
            StatusCode::BAD_REQUEST,
            format!("Aksi '{action}' tidak dikenal."),
        );
    }
    if action == "reboot" {
        let confirmed = body.map(|Json(p)| p.confirm).unwrap_or(false);
        if !confirmed {
            return json_error(
                StatusCode::BAD_REQUEST,
                "Konfirmasi eksplisit diperlukan untuk reboot (kirim {\"confirm\": true}).",
            );
        }
    }
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.run_action(&action)).await {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_get_links() -> Response {
    Json(load_links()).into_response()
}

async fn api_post_links(Json(payload): Json<LinksRequest>) -> Response {
    match save_links(&payload) {
        Ok(updated) => Json(LinksSaveResponse {
            ok: true,
            tailnet_host: updated.tailnet_host,
            hermes_webui: updated.hermes_webui,
            nine_router: updated.nine_router,
            uptime_kuma: updated.uptime_kuma,
            n8n: updated.n8n,
            adguard: updated.adguard,
            vaultwarden: updated.vaultwarden,
            stirling_pdf: updated.stirling_pdf,
        })
        .into_response(),
        Err(e) => driver_error_to_response(e),
    }
}

async fn api_metrics_history(
    State(state): State<AppState>,
    Query(q): Query<MetricsQuery>,
) -> Response {
    Json(state.metrics.query(q.range.as_deref())).into_response()
}

async fn api_hosting_status(State(state): State<AppState>) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.get_hosting_status()).await {
        Ok(data) => Json(data).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_hosting_save_caddyfile(
    State(state): State<AppState>,
    Json(payload): Json<CaddyfileRequest>,
) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.save_caddyfile(&payload.content)).await {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_hosting_reload(State(state): State<AppState>) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.reload_caddy()).await {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_hosting_toggle(
    State(state): State<AppState>,
    Json(payload): Json<ToggleRequest>,
) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.toggle_hosting(payload.enabled)).await {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_update_check(State(state): State<AppState>) -> Response {
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.check_update()).await {
        Ok(data) => Json(data).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_update_apply(
    State(state): State<AppState>,
    body: Option<Json<ActionRequest>>,
) -> Response {
    let confirmed = body.map(|Json(p)| p.confirm).unwrap_or(false);
    if !confirmed {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Konfirmasi eksplisit diperlukan untuk update binary (kirim {\"confirm\": true}).",
        );
    }
    let driver = state.driver.clone();
    match tokio::task::spawn_blocking(move || driver.apply_update()).await {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => driver_error_to_response(e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_terminal_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    let driver = state.driver.clone();
    ws.on_upgrade(move |socket| pty::handle_terminal_socket(socket, driver))
}

// ---------------------------------------------------------------------------
// Static PWA Assets (Embedded + Optional Disk Override with Traversal Guard)
// ---------------------------------------------------------------------------

fn content_type_for(name: &str) -> &'static str {
    if name.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if name.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if name.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if name.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if name.ends_with(".svg") {
        "image/svg+xml"
    } else if name.ends_with(".png") {
        "image/png"
    } else if name.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

fn serve_asset_bytes(rel: &str) -> Response {
    if rel.is_empty()
        || rel == "api"
        || rel.starts_with("api/")
        || rel.contains("..")
        || rel.contains('\\')
        || rel.starts_with('/')
    {
        return json_error(StatusCode::NOT_FOUND, "Not Found");
    }

    if let Ok(override_dir) = std::env::var("POCO_PANEL_STATIC_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            if let Ok(root) = PathBuf::from(trimmed).canonicalize() {
                if let Ok(candidate) = root.join(rel).canonicalize() {
                    if candidate.starts_with(&root) && candidate.is_file() {
                        if let Ok(bytes) = std::fs::read(&candidate) {
                            return (
                                StatusCode::OK,
                                [(header::CONTENT_TYPE, content_type_for(rel))],
                                bytes,
                            )
                                .into_response();
                        }
                    }
                }
            }
            return json_error(StatusCode::NOT_FOUND, "Not Found");
        }
    }

    let embedded: Option<&'static [u8]> = match rel {
        "index.html" => Some(EMBED_INDEX_HTML),
        "styles.css" => Some(EMBED_STYLES_CSS),
        "app.js" => Some(EMBED_APP_JS),
        "manifest.json" => Some(EMBED_MANIFEST_JSON),
        "icon.svg" => Some(EMBED_ICON_SVG),
        _ => None,
    };

    match embedded {
        Some(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, content_type_for(rel))],
            bytes,
        )
            .into_response(),
        None => json_error(StatusCode::NOT_FOUND, "Not Found"),
    }
}

async fn serve_index() -> Response {
    serve_asset_bytes("index.html")
}

async fn serve_static_asset(Path(asset_path): Path<String>) -> Response {
    serve_asset_bytes(&asset_path)
}

pub fn build_router(state: AppState) -> Router {
    let protected_api = Router::new()
        .route("/api/overview", get(api_overview))
        .route("/api/metrics/history", get(api_metrics_history))
        .route("/api/power/bypass", post(api_power_bypass))
        .route("/api/power/fast-charge", post(api_power_fast_charge))
        .route("/api/power/profile", post(api_power_profile))
        .route(
            "/api/power/config",
            get(api_get_power_config).post(api_post_power_config),
        )
        .route("/api/services", get(api_services))
        .route(
            "/api/services/systemd/{name}/{action}",
            post(api_control_systemd),
        )
        .route(
            "/api/services/docker/{name}/{action}",
            post(api_control_docker),
        )
        .route("/api/logs", get(api_logs))
        .route("/api/backups", get(api_backups))
        .route("/api/actions/{action}", post(api_run_action))
        .route("/api/links", get(api_get_links).post(api_post_links))
        .route("/api/hosting/status", get(api_hosting_status))
        .route("/api/hosting/caddyfile", post(api_hosting_save_caddyfile))
        .route("/api/hosting/reload", post(api_hosting_reload))
        .route("/api/hosting/toggle", post(api_hosting_toggle))
        .route("/api/update/check", get(api_update_check))
        .route("/api/update/apply", post(api_update_apply))
        .route_layer(middleware::from_fn(require_auth_middleware));

    let terminal_ws = Router::new()
        .route("/api/terminal/ws", get(api_terminal_ws))
        .route_layer(middleware::from_fn(require_ws_auth_middleware));

    Router::new()
        .route("/api/health", get(api_health))
        .route("/api/auth/status", get(api_auth_status))
        .route("/api/auth/login", post(api_auth_login))
        .route("/api/auth/logout", post(api_auth_logout))
        .merge(protected_api)
        .merge(terminal_ws)
        .route("/", get(serve_index))
        .route("/{*asset_path}", get(serve_static_asset))
        .layer(middleware::from_fn(security_headers_middleware))
        .with_state(state)
}

pub fn create_default_router() -> Router {
    build_router(AppState::new(build_driver()))
}
