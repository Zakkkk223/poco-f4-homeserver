pub mod drivers;
pub mod files;
pub mod metrics;
pub mod models;
pub mod pty;

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use subtle::ConstantTimeEq;
use url::Url;

use crate::drivers::{
    build_driver, detect_mode, load_links, load_power_config, save_links, save_power_config,
    DriverError, SystemDriver,
};
use crate::files::FileManager;
use crate::metrics::MetricsStore;
use crate::models::{
    is_allowed_action, is_allowed_log_source, is_allowed_service_action, is_allowed_systemd_unit,
    validate_docker_name, ActionRequest, AuthActionResponse, AuthStatusResponse, CaddyfileRequest,
    FileContentSaveRequest, FileDeleteRequest, FileMkdirRequest, FileRenameRequest,
    FilesDownloadQuery, FilesListQuery, FilesPathQuery, FilesUploadQuery, HealthResponse,
    LinksRequest, LinksSaveResponse, LoginRequest, LogsQuery, MetricsQuery, PowerConfigRequest,
    PowerConfigSaveResponse, PowerUpdateResponse, ProfileRequest, ToggleRequest, APP_VERSION,
    AUTH_COOKIE_NAME,
};

// Embedded PWA frontend assets (single-binary deployment on POCO F4!)
const EMBED_INDEX_HTML: &[u8] = include_bytes!("../static/index.html");
const EMBED_STYLES_CSS: &[u8] = include_bytes!("../static/styles.css");
const EMBED_APP_JS: &[u8] = include_bytes!("../static/app.js");
const EMBED_MANIFEST_JSON: &[u8] = include_bytes!("../static/manifest.json");
const EMBED_ICON_SVG: &[u8] = include_bytes!("../static/icon.svg");

const SESSION_TTL_SECS: u64 = 604_800; // 7 days
const MAX_ACTIVE_SESSIONS: usize = 64;
const LOGIN_WINDOW_SECS: u64 = 900; // 15 minutes
const LOGIN_MAX_ATTEMPTS: usize = 10;

const PANEL_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; font-src 'self' https://fonts.gstatic.com; img-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; base-uri 'self'; frame-ancestors 'self'; form-action 'self'";

#[derive(Clone)]
pub struct AppState {
    pub driver: Arc<dyn SystemDriver>,
    pub metrics: Arc<MetricsStore>,
    pub files: Arc<FileManager>,
    sessions: Arc<Mutex<HashMap<String, Instant>>>,
    login_failures: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl AppState {
    pub fn new(driver: Arc<dyn SystemDriver>) -> Self {
        let mode = driver.mode();
        let metrics = Arc::new(MetricsStore::new_for_mode(mode));
        let files = Arc::new(FileManager::new_for_mode(mode));
        Self {
            driver,
            metrics,
            files,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            login_failures: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn start_background_tasks(&self) {
        self.metrics.spawn_collector(Arc::clone(&self.driver));
    }

    fn create_session(&self) -> String {
        let token = generate_session_token();
        let now = Instant::now();
        let ttl = Duration::from_secs(SESSION_TTL_SECS);
        if let Ok(mut map) = self.sessions.lock() {
            map.retain(|_, created| now.duration_since(*created) < ttl);
            if map.len() >= MAX_ACTIVE_SESSIONS {
                if let Some(oldest_key) = map
                    .iter()
                    .min_by_key(|(_, created)| *created)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest_key);
                }
            }
            map.insert(token.clone(), now);
        }
        token
    }

    fn verify_session(&self, candidate: &str) -> bool {
        if candidate.len() != 64 || !candidate.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        let now = Instant::now();
        let ttl = Duration::from_secs(SESSION_TTL_SECS);
        if let Ok(mut map) = self.sessions.lock() {
            map.retain(|_, created| now.duration_since(*created) < ttl);
            return map.keys().any(|stored| ct_eq_str(stored, candidate));
        }
        false
    }

    fn revoke_session(&self, candidate: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            map.retain(|stored, _| !ct_eq_str(stored, candidate));
        }
    }

    fn is_rate_limited(&self, client_key: &str) -> bool {
        let now = Instant::now();
        let window = Duration::from_secs(LOGIN_WINDOW_SECS);
        if let Ok(mut map) = self.login_failures.lock() {
            if let Some(attempts) = map.get_mut(client_key) {
                attempts.retain(|ts| now.duration_since(*ts) < window);
                return attempts.len() >= LOGIN_MAX_ATTEMPTS;
            }
        }
        false
    }

    fn record_login_failure(&self, client_key: &str) {
        let now = Instant::now();
        let window = Duration::from_secs(LOGIN_WINDOW_SECS);
        if let Ok(mut map) = self.login_failures.lock() {
            if map.len() > 256 {
                map.retain(|_, v| {
                    v.retain(|ts| now.duration_since(*ts) < window);
                    !v.is_empty()
                });
            }
            let entry = map.entry(client_key.to_string()).or_default();
            entry.retain(|ts| now.duration_since(*ts) < window);
            entry.push(now);
        }
    }

    fn clear_login_failures(&self, client_key: &str) {
        if let Ok(mut map) = self.login_failures.lock() {
            map.remove(client_key);
        }
    }
}

fn generate_session_token() -> String {
    let mut buf = [0u8; 32];
    let mut filled = false;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_ok() {
            filled = true;
        }
    }
    if !filled {
        // Portable fallback using OS-seeded RandomState (for non-Unix test hosts)
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        for chunk in buf.chunks_mut(8) {
            let mut h = RandomState::new().build_hasher();
            h.write_u64(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0),
            );
            let val = h.finish().to_le_bytes();
            chunk.copy_from_slice(&val[..chunk.len()]);
        }
    }
    let mut hex = String::with_capacity(64);
    for b in buf {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn client_ip_key(headers: &HeaderMap) -> String {
    if let Some(ip) = headers
        .get("cf-connecting-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return ip.to_string();
    }
    if let Some(xff) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return xff.to_string();
    }
    "local".to_string()
}

fn request_is_https(headers: &HeaderMap) -> bool {
    if headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
    {
        return true;
    }
    headers
        .get("cf-visitor")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.contains("\"https\""))
        .unwrap_or(false)
}

fn csrf_check_passed(method: &Method, headers: &HeaderMap) -> bool {
    if matches!(method, &Method::GET | &Method::HEAD | &Method::OPTIONS) {
        return true;
    }
    // 1. Fetch Metadata check: reject both cross-site and same-site (sibling subdomains)
    if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        let val = sfs.trim().to_ascii_lowercase();
        return val == "same-origin" || val == "none";
    }
    // 2. Origin header fallback when Sec-Fetch-Site is absent
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let Ok(parsed) = Url::parse(origin.trim()) else {
            return false;
        };
        let Some(origin_host) = parsed.host_str() else {
            return false;
        };
        let origin_authority = match parsed.port() {
            Some(p) => format!("{origin_host}:{p}"),
            None => origin_host.to_string(),
        };
        let expected_host = headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .unwrap_or("");
        return !expected_host.is_empty() && origin_authority.eq_ignore_ascii_case(expected_host);
    }
    true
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

fn is_authenticated(state: &AppState, headers: &HeaderMap) -> bool {
    let expected = configured_password();
    if expected.is_empty() {
        return true;
    }
    if let Some(tok) = headers.get("X-Panel-Token").and_then(|v| v.to_str().ok()) {
        if !tok.is_empty() && (ct_eq_str(tok, &expected) || state.verify_session(tok)) {
            return true;
        }
    }
    if let Some(cookie_tok) = extract_cookie(headers, AUTH_COOKIE_NAME) {
        if !cookie_tok.is_empty() && state.verify_session(&cookie_tok) {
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
    let is_https = request_is_https(req.headers());
    if is_api && !csrf_check_passed(req.method(), req.headers()) {
        return json_error(
            StatusCode::FORBIDDEN,
            "Permintaan lintas-origin ditolak (CSRF protection).",
        );
    }
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers
        .entry("content-security-policy")
        .or_insert(HeaderValue::from_static(PANEL_CSP));
    headers
        .entry("permissions-policy")
        .or_insert(HeaderValue::from_static(
            "camera=(), microphone=(), geolocation=()",
        ));
    headers
        .entry("x-content-type-options")
        .or_insert(HeaderValue::from_static("nosniff"));
    headers
        .entry("x-frame-options")
        .or_insert(HeaderValue::from_static("SAMEORIGIN"));
    headers
        .entry("referrer-policy")
        .or_insert(HeaderValue::from_static("no-referrer"));
    if is_https {
        headers
            .entry("strict-transport-security")
            .or_insert(HeaderValue::from_static(
                "max-age=31536000; includeSubDomains",
            ));
    }
    if is_api {
        headers
            .entry(header::CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-store"));
    }
    res
}

async fn require_auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if !is_authenticated(&state, req.headers()) {
        return json_error(StatusCode::UNAUTHORIZED, "Autentikasi diperlukan.");
    }
    next.run(req).await
}

fn is_ws_authenticated(state: &AppState, req: &Request) -> bool {
    if is_authenticated(state, req.headers()) {
        return true;
    }
    let expected = configured_password();
    if expected.is_empty() {
        return true;
    }
    if let Some(query) = req.uri().query() {
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            if k == "token" && !v.is_empty() && (ct_eq_str(&v, &expected) || state.verify_session(&v))
            {
                return true;
            }
        }
    }
    false
}

async fn require_ws_auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if !csrf_check_passed(&Method::POST, req.headers()) {
        return json_error(
            StatusCode::FORBIDDEN,
            "Koneksi WebSocket lintas-origin ditolak.",
        );
    }
    if !is_ws_authenticated(&state, &req) {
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

async fn api_auth_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<AuthStatusResponse> {
    let auth_required = !configured_password().is_empty();
    Json(AuthStatusResponse {
        auth_required,
        authenticated: is_authenticated(&state, &headers),
    })
}

async fn api_auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Response {
    let expected = configured_password();
    if expected.is_empty() {
        return Json(AuthActionResponse {
            ok: true,
            authenticated: true,
        })
        .into_response();
    }

    let ip_key = client_ip_key(&headers);
    if state.is_rate_limited(&ip_key) {
        return json_error(
            StatusCode::TOO_MANY_REQUESTS,
            "Terlalu banyak percobaan login gagal. Coba lagi nanti.",
        );
    }

    if !ct_eq_str(&payload.password, &expected) {
        state.record_login_failure(&ip_key);
        return json_error(StatusCode::UNAUTHORIZED, "Password tidak valid.");
    }

    state.clear_login_failures(&ip_key);
    let session_token = state.create_session();

    let mut cookie = format!(
        "{AUTH_COOKIE_NAME}={session_token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_TTL_SECS}"
    );
    if request_is_https(&headers) {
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

async fn api_auth_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(cookie_tok) = extract_cookie(&headers, AUTH_COOKIE_NAME) {
        state.revoke_session(&cookie_tok);
    }
    let mut clear_cookie =
        format!("{AUTH_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0");
    if request_is_https(&headers) {
        clear_cookie.push_str("; Secure");
    }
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
// File Manager API Handlers (Sandboxed)
// ---------------------------------------------------------------------------

async fn api_files_list(
    State(state): State<AppState>,
    Query(q): Query<FilesListQuery>,
) -> Response {
    let files = state.files.clone();
    let path = q.path;
    match tokio::task::spawn_blocking(move || files.list_dir(&path)).await {
        Ok(Ok(data)) => Json(data).into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_files_upload(
    State(state): State<AppState>,
    Query(q): Query<FilesUploadQuery>,
    multipart: Multipart,
) -> Response {
    match state
        .files
        .handle_upload(&q.path, q.overwrite, multipart)
        .await
    {
        Ok(res) => Json(res).into_response(),
        Err(e) => e.into_response(),
    }
}

async fn api_files_download(
    State(state): State<AppState>,
    Query(q): Query<FilesDownloadQuery>,
) -> Response {
    let files = state.files.clone();
    let path = q.path;
    let inline = q.inline;
    match tokio::task::spawn_blocking(move || files.prepare_download(&path, inline)).await {
        Ok(Ok(prepared)) => prepared.into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_files_get_content(
    State(state): State<AppState>,
    Query(q): Query<FilesPathQuery>,
) -> Response {
    let files = state.files.clone();
    let path = q.path;
    match tokio::task::spawn_blocking(move || files.read_content(&path)).await {
        Ok(Ok(data)) => Json(data).into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_files_save_content(
    State(state): State<AppState>,
    Json(payload): Json<FileContentSaveRequest>,
) -> Response {
    let files = state.files.clone();
    match tokio::task::spawn_blocking(move || files.save_content(&payload.path, &payload.content))
        .await
    {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_files_mkdir(
    State(state): State<AppState>,
    Json(payload): Json<FileMkdirRequest>,
) -> Response {
    let files = state.files.clone();
    match tokio::task::spawn_blocking(move || files.mkdir(&payload.path, &payload.name)).await {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_files_rename(
    State(state): State<AppState>,
    Json(payload): Json<FileRenameRequest>,
) -> Response {
    let files = state.files.clone();
    match tokio::task::spawn_blocking(move || {
        files.rename_or_move(
            &payload.path,
            payload.new_name.as_deref(),
            payload.dest_dir.as_deref(),
        )
    })
    .await
    {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_files_delete(
    State(state): State<AppState>,
    Json(payload): Json<FileDeleteRequest>,
) -> Response {
    let files = state.files.clone();
    match tokio::task::spawn_blocking(move || files.delete_paths(&payload.paths)).await {
        Ok(Ok(res)) => Json(res).into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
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

    let asset_headers = |rel_name: &str| {
        [
            (header::CONTENT_TYPE, content_type_for(rel_name)),
            (header::CACHE_CONTROL, "no-store, must-revalidate"),
        ]
    };

    let render_html = |raw: &[u8]| -> Vec<u8> {
        if let Ok(text) = std::str::from_utf8(raw) {
            text.replace(
                "href=\"/styles.css\"",
                &format!("href=\"/styles.css?v={APP_VERSION}\""),
            )
            .replace(
                "src=\"/app.js\"",
                &format!("src=\"/app.js?v={APP_VERSION}\""),
            )
            .into_bytes()
        } else {
            raw.to_vec()
        }
    };

    if let Ok(override_dir) = std::env::var("POCO_PANEL_STATIC_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            if let Ok(root) = PathBuf::from(trimmed).canonicalize() {
                if let Ok(candidate) = root.join(rel).canonicalize() {
                    if candidate.starts_with(&root) && candidate.is_file() {
                        if let Ok(bytes) = std::fs::read(&candidate) {
                            let body = if rel == "index.html" {
                                render_html(&bytes)
                            } else {
                                bytes
                            };
                            return (StatusCode::OK, asset_headers(rel), body).into_response();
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
        Some(bytes) => {
            if rel == "index.html" {
                (StatusCode::OK, asset_headers(rel), render_html(bytes)).into_response()
            } else {
                (StatusCode::OK, asset_headers(rel), bytes).into_response()
            }
        }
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
    // Allow 256 KiB multipart framing overhead above the configured file payload cap;
    // the upload handler also enforces the exact file payload byte cap.
    let upload_body_limit = state.files.max_upload_bytes().saturating_add(256 * 1024);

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
        .route("/api/files/list", get(api_files_list))
        .route(
            "/api/files/upload",
            post(api_files_upload).layer(DefaultBodyLimit::max(upload_body_limit)),
        )
        .route("/api/files/download", get(api_files_download))
        .route(
            "/api/files/content",
            get(api_files_get_content).post(api_files_save_content),
        )
        .route("/api/files/mkdir", post(api_files_mkdir))
        .route("/api/files/rename", post(api_files_rename))
        .route("/api/files/delete", post(api_files_delete))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_auth_middleware,
        ));

    let terminal_ws = Router::new()
        .route("/api/terminal/ws", get(api_terminal_ws))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_ws_auth_middleware,
        ));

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
