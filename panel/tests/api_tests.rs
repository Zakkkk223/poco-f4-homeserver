use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;

use poco_panel::drivers::DemoSystemDriver;
use poco_panel::{build_router, AppState};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn demo_app() -> axum::Router {
    build_router(AppState::new(Arc::new(DemoSystemDriver::new())))
}

async fn send_req(
    app: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    let req = if let Some(json_val) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json_val.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, bytes)
}

fn parse_json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("valid JSON response")
}

#[tokio::test]
async fn test_static_assets_and_traversal_blocked() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    for (path, expected_ct) in [
        ("/", "text/html"),
        ("/styles.css", "text/css"),
        ("/app.js", "application/javascript"),
        ("/manifest.json", "application/json"),
        ("/icon.svg", "image/svg+xml"),
    ] {
        let (status, headers, bytes) = send_req(&app, Method::GET, path, None, &[]).await;
        assert_eq!(status, StatusCode::OK, "path {path} should return 200");
        assert!(!bytes.is_empty());
        let ct = headers
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(ct.contains(expected_ct), "{path}: got {ct}");
        assert_eq!(
            headers.get("x-content-type-options").unwrap(),
            "nosniff"
        );
    }

    for bad in ["/../Cargo.toml", "/..%2F..%2Fetc/passwd", "/api/nonexistent"] {
        let (status, _, _) = send_req(&app, Method::GET, bad, None, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "path {bad} should be 404");
    }
}

#[tokio::test]
async fn test_health_and_overview_schema() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("POCO_PANEL_DEMO", "1");
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let tmp = TempDir::new().unwrap();
    std::env::set_var("HOME", tmp.path());

    let app = demo_app();
    let (st, headers, body) = send_req(&app, Method::GET, "/api/health", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    let h = parse_json(&body);
    assert_eq!(h["status"], "ok");
    assert_eq!(h["mode"], "demo");
    assert_eq!(h["version"], poco_panel::models::APP_VERSION);

    let (st, _, body) = send_req(&app, Method::GET, "/api/overview", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let ov = parse_json(&body);
    assert_eq!(ov["mode"], "demo");
    assert_eq!(ov["hostname"], "poco-server");
    assert!(ov["ram"]["total_mb"].as_u64().unwrap() > 0);
    assert!(ov["zram"]["algo"].as_str().unwrap() == "zstd");
    assert!(ov["battery"]["bypass_charging"].as_bool().unwrap());
    assert!(ov["links"]["hermes_webui"].as_str().unwrap().starts_with("https://"));
}

#[tokio::test]
async fn test_power_controls_and_validation() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // Toggle bypass OFF
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/power/bypass",
        Some(json!({"enabled": false})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let j = parse_json(&body);
    assert_eq!(j["ok"], true);
    assert_eq!(j["battery"]["bypass_charging"], false);
    assert_eq!(j["battery"]["status"], "Charging");

    // Toggle fast charge ON
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/power/fast-charge",
        Some(json!({"enabled": true})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["battery"]["fast_charge"], true);

    // Valid Ki-Profile 2
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/power/profile",
        Some(json!({"profile": 2})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["battery"]["ki_profile"], 2);

    // Invalid Ki-Profile values rejected
    for bad in [json!({"profile": 9}), json!({"profile": -1}), json!({"profile": true}), json!({"profile": "fast"})] {
        let (st, _, _) = send_req(&app, Method::POST, "/api/power/profile", Some(bad), &[]).await;
        assert!(
            st == StatusCode::BAD_REQUEST || st == StatusCode::UNPROCESSABLE_ENTITY,
            "expected 400/422, got {st}"
        );
    }
}

#[tokio::test]
async fn test_power_config_persistence_and_secret_protection() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let tmp = TempDir::new().unwrap();
    std::env::set_var("HOME", tmp.path());
    let app = demo_app();

    // Invalid threshold (resume >= pause) rejected
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/power/config",
        Some(json!({"resume_pct": 60, "pause_pct": 55, "max_temp_c": 40})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Valid save with Telegram secret
    let secret = "123456:SUPER_SECRET_BOT_TOKEN";
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/power/config",
        Some(json!({
            "resume_pct": 40,
            "pause_pct": 60,
            "max_temp_c": 41,
            "telegram_bot_token": secret,
            "telegram_chat_id": "-100998877"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let saved = parse_json(&body);
    assert_eq!(saved["ok"], true);
    assert_eq!(saved["resume_pct"], 40);
    assert_eq!(saved["pause_pct"], 60);
    assert_eq!(saved["max_temp_c"], 41);
    assert_eq!(saved["telegram_configured"], true);
    assert_eq!(saved["telegram_chat_id"], "-100998877");
    assert!(!String::from_utf8_lossy(&body).contains(secret));

    // Check chmod 0600 on watchdog env file
    let env_file = tmp.path().join(".config/poco-watchdog.env");
    let mode = std::fs::metadata(&env_file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    // GET never leaks raw token
    let (st, _, body) = send_req(&app, Method::GET, "/api/power/config", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["telegram_configured"], true);
    assert!(!String::from_utf8_lossy(&body).contains(secret));
}

#[tokio::test]
async fn test_services_allowlist_and_injection_blocked() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    let (st, _, body) = send_req(&app, Method::GET, "/api/services", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let j = parse_json(&body);
    assert_eq!(j["systemd"].as_array().unwrap().len(), 6);
    assert!(j["docker"].as_array().unwrap().len() >= 2);

    // Valid systemd restart
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/services/systemd/hermes-webui/restart",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["service"]["active"], true);

    // Injection & disallowed unit rejected
    for bad_uri in [
        "/api/services/systemd/hermes-webui;id/restart",
        "/api/services/systemd/networking/stop",
        "/api/services/systemd/hermes-webui/reload",
        "/api/services/docker/9router;id/restart",
        "/api/services/docker/-rf/stop",
        "/api/services/docker/9router/rm",
    ] {
        let (st, _, _) = send_req(&app, Method::POST, bad_uri, None, &[]).await;
        assert!(
            st == StatusCode::BAD_REQUEST || st == StatusCode::FORBIDDEN,
            "expected 400/403 for {bad_uri}, got {st}"
        );
    }

    // Valid docker restart
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/9router/restart",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["container"]["state"], "running");
}

#[tokio::test]
async fn test_logs_backups_actions_and_links() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let tmp = TempDir::new().unwrap();
    std::env::set_var("HOME", tmp.path());
    let app = demo_app();

    // Valid logs (including new caddy & cloudflared sources)
    for src in ["hermes-webui", "9router", "caddy", "cloudflared", "poco-panel"] {
        let (st, _, body) = send_req(
            &app,
            Method::GET,
            &format!("/api/logs?source={src}&lines=50"),
            None,
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(parse_json(&body)["source"], src);
    }

    // Invalid log source rejected
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/logs?source=../../etc/shadow&lines=10",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Backups & backup-now
    let (_, _, b1) = send_req(&app, Method::GET, "/api/backups", None, &[]).await;
    let initial_count = parse_json(&b1)["backups"].as_array().unwrap().len();
    let (st, _, body) =
        send_req(&app, Method::POST, "/api/actions/backup-now", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);
    let (_, _, b2) = send_req(&app, Method::GET, "/api/backups", None, &[]).await;
    assert_eq!(
        parse_json(&b2)["backups"].as_array().unwrap().len(),
        initial_count + 1
    );

    // Reboot requires confirm: true
    let (st, _, _) = send_req(&app, Method::POST, "/api/actions/reboot", None, &[]).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/actions/reboot",
        Some(json!({"confirm": false})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/actions/reboot",
        Some(json!({"confirm": true})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);

    // Links validation & persistence
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/links",
        Some(json!({"hermes_webui": "javascript:alert(1)"})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/links",
        Some(json!({
            "tailnet_host": "poco-server.demo.ts.net",
            "hermes_webui": "https://poco-server.demo.ts.net",
            "nine_router": "https://poco-server.demo.ts.net:8443",
            "uptime_kuma": "https://poco-server.demo.ts.net:9443"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["nine_router"], "https://poco-server.demo.ts.net:8443");
}

#[tokio::test]
async fn test_optional_password_auth_flow() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("POCO_PANEL_PASSWORD", "super-secret-pass");
    let app = demo_app();

    // Unauthenticated blocked
    let (st, _, _) = send_req(&app, Method::GET, "/api/overview", None, &[]).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Wrong password rejected
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({"password": "wrong"})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Correct password returns opaque httponly session cookie (NOT plaintext password)
    let (st, headers, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({"password": "super-secret-pass"})),
        &[("x-forwarded-proto", "https")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(headers.get("content-security-policy").is_some());
    assert!(headers.get("permissions-policy").is_some());
    assert!(headers.get("strict-transport-security").is_some());
    let set_cookie = headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.starts_with("poco_panel_token="));
    assert!(!set_cookie.contains("super-secret-pass"));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains("Secure"));

    // Cookie unlocks protected endpoints
    let cookie_pair = set_cookie.split(';').next().unwrap();
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("cookie", cookie_pair)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Raw password in cookie is rejected (must be server-issued session token)
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("cookie", "poco_panel_token=super-secret-pass")],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Logout revokes session token immediately
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/logout",
        None,
        &[("cookie", cookie_pair)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("cookie", cookie_pair)],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Header token also works for scripted clients
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("X-Panel-Token", "super-secret-pass")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    std::env::remove_var("POCO_PANEL_PASSWORD");
}

#[tokio::test]
async fn test_metrics_history_ranges_and_schema() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    let (st1, _, b1) = send_req(&app, Method::GET, "/api/metrics/history?range=1h", None, &[]).await;
    assert_eq!(st1, StatusCode::OK);
    let m1 = parse_json(&b1);
    assert_eq!(m1["range"], "1h");
    let p1 = m1["points"].as_array().unwrap();
    assert!(!p1.is_empty(), "1h history should have demo points");

    let (st6, _, b6) = send_req(&app, Method::GET, "/api/metrics/history?range=6h", None, &[]).await;
    assert_eq!(st6, StatusCode::OK);
    let m6 = parse_json(&b6);
    assert_eq!(m6["range"], "6h");
    let p6 = m6["points"].as_array().unwrap();
    assert!(p6.len() > p1.len(), "6h should have more points than 1h");

    let (st24, _, b24) =
        send_req(&app, Method::GET, "/api/metrics/history?range=24h", None, &[]).await;
    assert_eq!(st24, StatusCode::OK);
    let m24 = parse_json(&b24);
    assert_eq!(m24["range"], "24h");
    let p24 = m24["points"].as_array().unwrap();
    assert!(p24.len() > p6.len(), "24h should have more points than 6h");
    assert_eq!(p24.len(), 144);

    // Verify point schema fields
    let sample = &p24[0];
    assert!(sample["ts"].as_str().unwrap().contains('T'));
    assert!(sample["cpu_percent"].as_f64().is_some());
    assert!(sample["ram_percent"].as_f64().is_some());
    assert!(sample["temp_c"].as_f64().is_some());
    assert!(sample["battery_pct"].as_i64().is_some());

    // Invalid range defaults gracefully to 24h
    let (st_def, _, b_def) =
        send_req(&app, Method::GET, "/api/metrics/history?range=invalid", None, &[]).await;
    assert_eq!(st_def, StatusCode::OK);
    assert_eq!(parse_json(&b_def)["range"], "24h");
}

#[tokio::test]
async fn test_hosting_status_caddyfile_security_reload_and_toggle() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // Initial hosting status schema
    let (st, _, body) = send_req(&app, Method::GET, "/api/hosting/status", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let status = parse_json(&body);
    assert_eq!(status["mode"], "demo");
    assert!(status["caddy"]["running"].is_boolean());
    assert!(status["cloudflared"]["running"].is_boolean());
    assert!(status["tunnel_configured"].is_boolean());
    assert!(!status["caddyfile"].as_str().unwrap().is_empty());
    assert!(status["sites"].as_array().is_some());

    // MUST REJECT private admin port proxies with 400
    for forbidden_port in ["7777", "8787", "20128", "3001", "5678", "8222", "3000"] {
        let bad_cfg = format!(
            ":80 {{\n  reverse_proxy 127.0.0.1:{forbidden_port}\n}}\n"
        );
        let (st, _, err_body) = send_req(
            &app,
            Method::POST,
            "/api/hosting/caddyfile",
            Some(json!({ "content": bad_cfg })),
            &[],
        )
        .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "private port :{forbidden_port} must be rejected with 400"
        );
        let detail = parse_json(&err_body)["detail"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            detail.contains(forbidden_port),
            "error detail should mention blocked port {forbidden_port}: {detail}"
        );
    }

    // Empty Caddyfile rejected
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/hosting/caddyfile",
        Some(json!({ "content": "   \n  " })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Valid Caddyfile update (including comment mentioning private ports) succeeds & persists
    let valid_cfg = "# Jangan expose :7777 atau :8787\n:80 {\n  encode zstd gzip\n  root * /srv/sites/default\n  file_server\n}\nhttp://demo.example.com {\n  reverse_proxy host.docker.internal:4000\n}\n";
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/hosting/caddyfile",
        Some(json!({ "content": valid_cfg })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);

    let (st, _, body) = send_req(&app, Method::GET, "/api/hosting/status", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["caddyfile"], valid_cfg);

    // Reload Caddy
    let (st, _, body) = send_req(&app, Method::POST, "/api/hosting/reload", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let rel = parse_json(&body);
    assert_eq!(rel["ok"], true);
    assert!(!rel["output"].as_str().unwrap().is_empty());

    // Toggle hosting OFF then ON
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/hosting/toggle",
        Some(json!({ "enabled": false })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let t_off = parse_json(&body);
    assert_eq!(t_off["ok"], true);
    assert_eq!(t_off["status"]["caddy"]["running"], false);
    assert_eq!(t_off["status"]["cloudflared"]["running"], false);

    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/hosting/toggle",
        Some(json!({ "enabled": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let t_on = parse_json(&body);
    assert_eq!(t_on["ok"], true);
    assert_eq!(t_on["status"]["caddy"]["running"], true);
    assert_eq!(t_on["status"]["cloudflared"]["running"], true);
}

#[tokio::test]
async fn test_update_check_and_apply_confirmation() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // Check update schema
    let (st, _, body) = send_req(&app, Method::GET, "/api/update/check", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let chk = parse_json(&body);
    assert_eq!(chk["current_version"], poco_panel::models::APP_VERSION);
    assert!(chk["latest_version"].as_str().is_some());
    assert!(chk["update_available"].is_boolean());
    assert!(!chk["repo"].as_str().unwrap().is_empty());
    assert!(!chk["arch"].as_str().unwrap().is_empty());
    assert!(chk["release_url"].as_str().unwrap().starts_with("https://"));

    // Apply rejected without confirm: true
    let (st, _, _) = send_req(&app, Method::POST, "/api/update/apply", None, &[]).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/update/apply",
        Some(json!({ "confirm": false })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Apply succeeds with confirm: true
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/update/apply",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let applied = parse_json(&body);
    assert_eq!(applied["ok"], true);
    assert!(!applied["output"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn test_v2_log_sources_and_homelab_links() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let tmp = TempDir::new().unwrap();
    std::env::set_var("HOME", tmp.path());
    let app = demo_app();

    // All new v2 log sources must succeed and return non-empty demo lines
    for src in [
        "caddy",
        "cloudflared",
        "n8n",
        "adguardhome",
        "vaultwarden",
        "stirling-pdf",
    ] {
        let (st, _, body) = send_req(
            &app,
            Method::GET,
            &format!("/api/logs?source={src}&lines=30"),
            None,
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::OK, "log source {src} should return 200");
        let parsed = parse_json(&body);
        assert_eq!(parsed["source"], src);
        assert!(
            !parsed["lines"].as_array().unwrap().is_empty(),
            "log source {src} should return lines"
        );
    }

    // Overview & /api/links expose all 4 new homelab/AI link fields
    let (st, _, body) = send_req(&app, Method::GET, "/api/overview", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let links = &parse_json(&body)["links"];
    for key in ["n8n", "adguard", "vaultwarden", "stirling_pdf"] {
        assert!(
            links[key].as_str().unwrap().starts_with("https://"),
            "missing default link for {key}"
        );
    }

    // Saving new link fields persists & rejects javascript: URLs
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/links",
        Some(json!({ "vaultwarden": "javascript:alert(1)" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/links",
        Some(json!({
            "tailnet_host": "poco-f4.ts.net",
            "n8n": "https://poco-f4.ts.net:5443",
            "adguard": "https://poco-f4.ts.net:3443",
            "vaultwarden": "https://poco-f4.ts.net:8243",
            "stirling_pdf": "https://poco-f4.ts.net:8043"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let saved = parse_json(&body);
    assert_eq!(saved["ok"], true);
    assert_eq!(saved["n8n"], "https://poco-f4.ts.net:5443");
    assert_eq!(saved["adguard"], "https://poco-f4.ts.net:3443");
    assert_eq!(saved["vaultwarden"], "https://poco-f4.ts.net:8243");
    assert_eq!(saved["stirling_pdf"], "https://poco-f4.ts.net:8043");

    let (st, _, body) = send_req(&app, Method::GET, "/api/links", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let reloaded = parse_json(&body);
    assert_eq!(reloaded["stirling_pdf"], "https://poco-f4.ts.net:8043");
}

// ---------------------------------------------------------------------------
// Minimal RFC 6455 WebSocket Client Helper (zero extra dev-dependencies)
// ---------------------------------------------------------------------------

async fn ws_send_text_frame(
    stream: &mut tokio::net::TcpStream,
    text: &str,
) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;

    let payload = text.as_bytes();
    let mask_key: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];
    let mut frame = Vec::with_capacity(14 + payload.len());
    frame.push(0x81); // FIN + text opcode
    if payload.len() <= 125 {
        frame.push(0x80 | (payload.len() as u8));
    } else if payload.len() <= 65535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask_key);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask_key[i % 4]);
    }
    stream.write_all(&frame).await?;
    stream.flush().await
}

async fn ws_read_text_frame(
    stream: &mut tokio::net::TcpStream,
    buffered: &mut Vec<u8>,
) -> Option<String> {
    use tokio::io::AsyncReadExt;

    async fn ensure_bytes(
        stream: &mut tokio::net::TcpStream,
        buf: &mut Vec<u8>,
        need: usize,
    ) -> bool {
        let mut tmp = [0u8; 1024];
        while buf.len() < need {
            match tokio::time::timeout(
                std::time::Duration::from_secs(3),
                stream.read(&mut tmp),
            )
            .await
            {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return false,
                Ok(Ok(n)) => buf.extend_from_slice(&tmp[..n]),
            }
        }
        true
    }

    loop {
        if !ensure_bytes(stream, buffered, 2).await {
            return None;
        }
        let opcode = buffered[0] & 0x0f;
        let masked = (buffered[1] & 0x80) != 0;
        let len_code = buffered[1] & 0x7f;
        let mut header_len = 2usize;

        let payload_len: usize = if len_code <= 125 {
            len_code as usize
        } else if len_code == 126 {
            header_len += 2;
            if !ensure_bytes(stream, buffered, header_len).await {
                return None;
            }
            u16::from_be_bytes([buffered[2], buffered[3]]) as usize
        } else {
            header_len += 8;
            if !ensure_bytes(stream, buffered, header_len).await {
                return None;
            }
            let mut arr = [0u8; 8];
            arr.copy_from_slice(&buffered[2..10]);
            u64::from_be_bytes(arr) as usize
        };

        let mask_offset = header_len;
        if masked {
            header_len += 4;
        }
        if !ensure_bytes(stream, buffered, header_len + payload_len).await {
            return None;
        }
        let mut data = buffered[header_len..header_len + payload_len].to_vec();
        if masked {
            let mk = &buffered[mask_offset..mask_offset + 4];
            for (i, b) in data.iter_mut().enumerate() {
                *b ^= mk[i % 4];
            }
        }
        buffered.drain(..header_len + payload_len);

        match opcode {
            0x1 => return Some(String::from_utf8_lossy(&data).to_string()),
            0x8 => return None, // Close
            _ => continue,      // Skip ping/pong/etc.
        }
    }
}

async fn ws_handshake(
    addr: std::net::SocketAddr,
    path_and_query: &str,
    extra_header: Option<&str>,
) -> (String, tokio::net::TcpStream, Vec<u8>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut req = format!(
        "GET {path_and_query} HTTP/1.1\r\n\
         Host: {addr}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\n"
    );
    if let Some(h) = extra_header {
        req.push_str(h);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();

    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    let header_end = loop {
        let n = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            stream.read(&mut tmp),
        )
        .await
        .expect("handshake timeout")
        .unwrap();
        assert!(n > 0, "connection closed before HTTP response headers");
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };

    let headers_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let leftover = buf[header_end..].to_vec();
    (headers_str, stream, leftover)
}

#[tokio::test]
async fn test_terminal_websocket_auth_and_demo_shell() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("POCO_PANEL_PASSWORD", "ws-secret-42");

    let app = demo_app();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // 1. Unauthorized WebSocket upgrade MUST be blocked with 401
    let (hdr_unauth, _, _) = ws_handshake(addr, "/api/terminal/ws", None).await;
    assert!(
        hdr_unauth.starts_with("HTTP/1.1 401"),
        "expected 401 for unauthenticated WS, got:\n{hdr_unauth}"
    );

    // 2. Wrong token query param MUST be blocked with 401
    let (hdr_wrong, _, _) = ws_handshake(addr, "/api/terminal/ws?token=wrong", None).await;
    assert!(
        hdr_wrong.starts_with("HTTP/1.1 401"),
        "expected 401 for wrong token WS, got:\n{hdr_wrong}"
    );

    // 3. Valid token upgrades to 101 Switching Protocols
    let (hdr_ok, mut stream, mut leftover) =
        ws_handshake(addr, "/api/terminal/ws?token=ws-secret-42", None).await;
    assert!(
        hdr_ok.starts_with("HTTP/1.1 101"),
        "expected 101 Switching Protocols, got:\n{hdr_ok}"
    );

    // Read initial banner output frame
    let banner_raw = ws_read_text_frame(&mut stream, &mut leftover)
        .await
        .expect("expected initial banner WS frame");
    let banner_json: Value = serde_json::from_str(&banner_raw).unwrap();
    assert_eq!(banner_json["type"], "output");
    assert!(
        banner_json["data"]
            .as_str()
            .unwrap()
            .contains("server@poco-server"),
        "banner should contain demo prompt: {banner_json}"
    );

    // Send `uname -a\n` and verify `Ki-Kernel` output!
    ws_send_text_frame(&mut stream, r#"{"type":"input","data":"uname -a\n"}"#)
        .await
        .unwrap();

    let mut combined_out = String::new();
    for _ in 0..5 {
        if let Some(frame_raw) = ws_read_text_frame(&mut stream, &mut leftover).await {
            let v: Value = serde_json::from_str(&frame_raw).unwrap();
            if v["type"] == "output" {
                combined_out.push_str(v["data"].as_str().unwrap_or(""));
                if combined_out.contains("Ki-Kernel") {
                    break;
                }
            }
        } else {
            break;
        }
    }
    assert!(
        combined_out.contains("Ki-Kernel"),
        "expected Ki-Kernel in terminal output, got: {combined_out:?}"
    );

    // Send resize message + `whoami\n`
    ws_send_text_frame(&mut stream, r#"{"type":"resize","cols":120,"rows":32}"#)
        .await
        .unwrap();
    ws_send_text_frame(&mut stream, r#"{"type":"input","data":"whoami\n"}"#)
        .await
        .unwrap();
    let whoami_raw = ws_read_text_frame(&mut stream, &mut leftover)
        .await
        .expect("expected whoami output");
    let whoami_json: Value = serde_json::from_str(&whoami_raw).unwrap();
    assert!(
        whoami_json["data"].as_str().unwrap().contains("server"),
        "expected 'server' in whoami output: {whoami_json}"
    );

    // Send `exit\n` and verify clean exit event
    ws_send_text_frame(&mut stream, r#"{"type":"input","data":"exit\n"}"#)
        .await
        .unwrap();
    let mut saw_exit = false;
    for _ in 0..4 {
        if let Some(frame_raw) = ws_read_text_frame(&mut stream, &mut leftover).await {
            let v: Value = serde_json::from_str(&frame_raw).unwrap();
            if v["type"] == "exit" && v["code"] == 0 {
                saw_exit = true;
                break;
            }
        } else {
            break;
        }
    }
    assert!(saw_exit, "expected clean exit code 0 frame on exit command");

    server.abort();
    std::env::remove_var("POCO_PANEL_PASSWORD");
}

#[tokio::test]
async fn test_login_rate_limiting_and_csrf_protection() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("POCO_PANEL_PASSWORD", "super-secret-pass");
    let app = demo_app();

    // Cross-site & sibling same-site POST blocked by Fetch Metadata CSRF guard
    for site in ["cross-site", "same-site"] {
        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/auth/login",
            Some(json!({"password": "super-secret-pass"})),
            &[("sec-fetch-site", site)],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "sec-fetch-site={site} must be 403");
    }

    // Mismatched Origin fallback blocked
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({"password": "super-secret-pass"})),
        &[("host", "panel.tagihyuk.my.id"), ("origin", "https://evil.invalid")],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 10 failed login attempts from same IP trigger 429 on 11th attempt
    for _ in 0..10 {
        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/auth/login",
            Some(json!({"password": "wrong"})),
            &[("cf-connecting-ip", "203.0.113.10"), ("sec-fetch-site", "same-origin")],
        )
        .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({"password": "super-secret-pass"})),
        &[("cf-connecting-ip", "203.0.113.10"), ("sec-fetch-site", "same-origin")],
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);

    std::env::remove_var("POCO_PANEL_PASSWORD");
}

// ---------------------------------------------------------------------------
// File Manager ("Berkas") v2.1.0 Integration & Security Tests
// ---------------------------------------------------------------------------

async fn send_multipart(
    app: &axum::Router,
    uri: &str,
    boundary: &str,
    parts: &[(&str, &str, &[u8])],
    extra_headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut payload = Vec::new();
    for (field_name, filename, content) in parts {
        payload.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        payload.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\n"
            )
            .as_bytes(),
        );
        payload.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
        payload.extend_from_slice(content);
        payload.extend_from_slice(b"\r\n");
    }
    payload.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        );
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    let req = builder.body(Body::from(payload)).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, bytes)
}

#[tokio::test]
async fn test_files_list_seeded_demo_and_sorting() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    std::env::remove_var("POCO_PANEL_FILES_ROOT");
    std::env::remove_var("POCO_PANEL_MAX_UPLOAD_MB");
    let app = demo_app();

    // 1. Root listing
    let (st, _, body) = send_req(&app, Method::GET, "/api/files/list", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let root = parse_json(&body);
    assert_eq!(root["path"], "");
    assert!(root["parent"].is_null());
    assert_eq!(root["max_upload_mb"], 100);
    assert!(root["root_label"].as_str().unwrap().contains("Demo"));
    assert_eq!(root["breadcrumbs"].as_array().unwrap().len(), 1);
    assert_eq!(root["breadcrumbs"][0]["path"], "");

    let entries = root["entries"].as_array().unwrap();
    let names: Vec<&str> = entries
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["backups", "notes", "scripts", "stacks", "www"]);
    assert_eq!(root["total_dirs"], 5);
    assert_eq!(root["total_files"], 0);

    // 2. Nested directory listing & breadcrumbs
    let (st, _, body) = send_req(
        &app,
        Method::GET,
        "/api/files/list?path=stacks/homeserver",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let sub = parse_json(&body);
    assert_eq!(sub["path"], "stacks/homeserver");
    assert_eq!(sub["parent"], "stacks");
    let crumbs = sub["breadcrumbs"].as_array().unwrap();
    assert_eq!(crumbs.len(), 3);
    assert_eq!(crumbs[1]["path"], "stacks");
    assert_eq!(crumbs[2]["path"], "stacks/homeserver");

    // Dirs first (caddy), then files (docker-compose.yml)
    let sub_entries = sub["entries"].as_array().unwrap();
    assert_eq!(sub_entries.len(), 2);
    assert_eq!(sub_entries[0]["name"], "caddy");
    assert_eq!(sub_entries[0]["is_dir"], true);
    assert_eq!(sub_entries[1]["name"], "docker-compose.yml");
    assert_eq!(sub_entries[1]["is_dir"], false);
    assert_eq!(sub_entries[1]["is_text"], true);
    assert_eq!(sub_entries[1]["is_image"], false);
    assert_eq!(sub_entries[1]["extension"], "yml");
    assert!(!sub_entries[1]["permissions"].as_str().unwrap().is_empty());

    // 3. www directory verifies image vs HTML flags
    let (st, _, body) = send_req(&app, Method::GET, "/api/files/list?path=www", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let www = parse_json(&body);
    let www_entries = www["entries"].as_array().unwrap();
    let index = www_entries.iter().find(|e| e["name"] == "index.html").unwrap();
    let logo = www_entries.iter().find(|e| e["name"] == "logo.png").unwrap();
    assert_eq!(index["is_text"], true);
    assert_eq!(index["is_image"], false);
    assert_eq!(logo["is_text"], false);
    assert_eq!(logo["is_image"], true);
}

#[tokio::test]
async fn test_files_upload_single_multi_subfolder_and_overwrite() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    std::env::remove_var("POCO_PANEL_FILES_ROOT");
    let app = demo_app();

    // 1. Single file upload via `file` field
    let (st, _, body) = send_multipart(
        &app,
        "/api/files/upload?path=notes&overwrite=false",
        "BOUND1",
        &[("file", "hello.txt", b"Halo POCO F4!")],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let u1 = parse_json(&body);
    assert_eq!(u1["ok"], true);
    assert_eq!(u1["uploaded"].as_array().unwrap().len(), 1);
    assert_eq!(u1["uploaded"][0]["name"], "hello.txt");
    assert_eq!(u1["uploaded"][0]["path"], "notes/hello.txt");
    assert_eq!(u1["uploaded"][0]["size_bytes"], b"Halo POCO F4!".len());

    // 2. Duplicate upload with overwrite=false auto-suffixes ` (1)`
    let (st, _, body) = send_multipart(
        &app,
        "/api/files/upload?path=notes&overwrite=false",
        "BOUND2",
        &[("files", "hello.txt", b"Versi kedua")],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let u2 = parse_json(&body);
    assert_eq!(u2["uploaded"][0]["name"], "hello (1).txt");
    assert_eq!(u2["uploaded"][0]["path"], "notes/hello (1).txt");

    // 3. Duplicate upload with overwrite=true replaces existing content
    let (st, _, body) = send_multipart(
        &app,
        "/api/files/upload?path=notes&overwrite=true",
        "BOUND3",
        &[("files", "hello.txt", b"Ditimpakan!")],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["uploaded"][0]["name"], "hello.txt");
    let (st, _, content_body) = send_req(
        &app,
        Method::GET,
        "/api/files/content?path=notes/hello.txt",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&content_body)["content"], "Ditimpakan!");

    // 4. Multi-file upload + folder drag-and-drop relative subpath
    let (st, _, body) = send_multipart(
        &app,
        "/api/files/upload?path=notes&overwrite=true",
        "BOUND4",
        &[
            ("files", "alpha.md", b"# Alpha"),
            ("files", "nested/sub/beta.md", b"# Beta"),
        ],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let multi = parse_json(&body);
    assert_eq!(multi["uploaded"].as_array().unwrap().len(), 2);
    assert_eq!(multi["uploaded"][0]["path"], "notes/alpha.md");
    assert_eq!(multi["uploaded"][1]["path"], "notes/nested/sub/beta.md");

    // 5. Upload traversal filename blocked with 400
    let (st, _, _) = send_multipart(
        &app,
        "/api/files/upload?path=notes&overwrite=true",
        "BOUND5",
        &[("files", "../../escape.txt", b"evil")],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_files_download_attachment_and_inline_xss_guard() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    std::env::remove_var("POCO_PANEL_FILES_ROOT");
    let app = demo_app();

    // 1. Safe raster PNG with inline=1 -> Content-Disposition: inline + image/png + nosniff
    let (st, headers, bytes) = send_req(
        &app,
        Method::GET,
        "/api/files/download?path=www/logo.png&inline=1",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "image/png");
    assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    let cd = headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cd.starts_with("inline;"), "expected inline, got {cd}");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    // 2. Safe raster PNG with inline=0 -> Content-Disposition: attachment
    let (st, headers, _) = send_req(
        &app,
        Method::GET,
        "/api/files/download?path=www/logo.png&inline=0",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cd = headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cd.starts_with("attachment;"), "expected attachment, got {cd}");

    // 3. HTML with inline=1 MUST be forced to attachment (stored XSS prevention)
    let (st, headers, _) = send_req(
        &app,
        Method::GET,
        "/api/files/download?path=www/index.html&inline=1",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    let cd = headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        cd.starts_with("attachment;"),
        "HTML must force attachment even with inline=1, got {cd}"
    );

    // 4. SVG with inline=1 MUST also be forced to attachment
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/content",
        Some(json!({
            "path": "www/xss.svg",
            "content": "<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, headers, _) = send_req(
        &app,
        Method::GET,
        "/api/files/download?path=www/xss.svg&inline=1",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cd = headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        cd.starts_with("attachment;"),
        "SVG must force attachment even with inline=1, got {cd}"
    );

    // 5. Binary tar.gz with inline=1 MUST force attachment
    let (st, headers, _) = send_req(
        &app,
        Method::GET,
        "/api/files/download?path=backups/poco-backup-2026-12-24.tar.gz&inline=1",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cd = headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cd.starts_with("attachment;"), "binary archive must force attachment, got {cd}");
}

#[tokio::test]
async fn test_files_content_mkdir_rename_move_and_delete() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    std::env::remove_var("POCO_PANEL_FILES_ROOT");
    let app = demo_app();

    // 1. Read existing text file
    let (st, _, body) = send_req(
        &app,
        Method::GET,
        "/api/files/content?path=notes/catatan-server.md",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let c = parse_json(&body);
    assert_eq!(c["name"], "catatan-server.md");
    assert_eq!(c["truncated"], false);
    assert!(c["content"].as_str().unwrap().contains("POCO F4"));

    // 2. Binary file rejected by UTF-8 content endpoint
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/files/content?path=backups/poco-backup-2026-12-24.tar.gz",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 3. Create new folder via mkdir
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/files/mkdir",
        Some(json!({ "path": "notes", "name": "arsip" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["path"], "notes/arsip");

    // Duplicate mkdir returns 409 Conflict
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/mkdir",
        Some(json!({ "path": "notes", "name": "arsip" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // 4. Create & update text file atomically via POST /api/files/content
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/files/content",
        Some(json!({ "path": "notes/baru.txt", "content": "Isi awal\nBaris 2" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);
    assert_eq!(parse_json(&body)["size_bytes"], 16);

    // Oversized text (> 512 KiB) rejected with 400
    let huge = "x".repeat(512 * 1024 + 1);
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/content",
        Some(json!({ "path": "notes/huge.txt", "content": huge })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 5. Rename in place
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/files/rename",
        Some(json!({ "path": "notes/baru.txt", "new_name": "catatan-baru.txt" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["path"], "notes/catatan-baru.txt");

    // 6. Move into subfolder (dest_dir)
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/files/rename",
        Some(json!({ "path": "notes/catatan-baru.txt", "dest_dir": "notes/arsip" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["path"], "notes/arsip/catatan-baru.txt");

    // Moving a folder into itself rejected with 400
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/rename",
        Some(json!({ "path": "notes", "dest_dir": "notes/arsip" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Renaming root "" rejected with 403
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/rename",
        Some(json!({ "path": "", "new_name": "hacked" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 7. Delete file and folder recursively
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/files/delete",
        Some(json!({ "paths": ["notes/arsip"] })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["deleted"], 1);

    // Deleting root "" rejected with 403
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/delete",
        Some(json!({ "paths": [""] })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_files_traversal_symlink_escape_and_sensitive_paths_blocked() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");

    let sandbox = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let secret_outside = outside.path().join("outside-secret.txt");
    std::fs::write(&secret_outside, "TOP_SECRET_OUTSIDE_DATA").unwrap();

    // Seed protected sensitive files inside sandbox
    std::fs::create_dir_all(sandbox.path().join(".config")).unwrap();
    std::fs::write(
        sandbox.path().join(".config/poco-panel.env"),
        "POCO_PANEL_PASSWORD=super-secret\n",
    )
    .unwrap();
    std::fs::create_dir_all(sandbox.path().join(".ssh")).unwrap();
    std::fs::write(sandbox.path().join(".ssh/id_ed25519"), "PRIVATE KEY").unwrap();
    std::fs::write(sandbox.path().join(".ssh/authorized_keys"), "ssh-ed25519 AAA").unwrap();
    std::fs::write(sandbox.path().join("safe.txt"), "hello").unwrap();

    // Create escaping symlink + symlink pointing at sensitive env file
    std::os::unix::fs::symlink(&secret_outside, sandbox.path().join("escape_link.txt")).unwrap();
    std::os::unix::fs::symlink(
        sandbox.path().join(".config/poco-panel.env"),
        sandbox.path().join("env_alias.txt"),
    )
    .unwrap();

    std::env::set_var("POCO_PANEL_FILES_ROOT", sandbox.path());
    let app = demo_app();

    // 1. Listing hides escaping & sensitive symlinks
    let (st, _, body) = send_req(&app, Method::GET, "/api/files/list", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let names: Vec<String> = parse_json(&body)["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"safe.txt".to_string()));
    assert!(!names.contains(&"escape_link.txt".to_string()));
    assert!(!names.contains(&"env_alias.txt".to_string()));

    // 2. Path traversal attempts blocked (400)
    for bad_path in ["..", "../outside-secret.txt", "/etc/passwd", "a/../../etc/passwd"] {
        let encoded = bad_path.replace('/', "%2F");
        let (st, _, _) = send_req(
            &app,
            Method::GET,
            &format!("/api/files/list?path={encoded}"),
            None,
            &[],
        )
        .await;
        assert!(
            st == StatusCode::BAD_REQUEST || st == StatusCode::FORBIDDEN,
            "traversal list '{bad_path}' should be 400/403, got {st}"
        );

        let (st, _, _) = send_req(
            &app,
            Method::GET,
            &format!("/api/files/content?path={encoded}"),
            None,
            &[],
        )
        .await;
        assert!(
            st == StatusCode::BAD_REQUEST || st == StatusCode::FORBIDDEN,
            "traversal content '{bad_path}' should be 400/403, got {st}"
        );
    }

    // 3. Symlink escape blocked (403) across read/download/write/rename/delete
    for uri in [
        "/api/files/content?path=escape_link.txt",
        "/api/files/download?path=escape_link.txt",
        "/api/files/content?path=env_alias.txt",
        "/api/files/download?path=env_alias.txt",
    ] {
        let (st, _, _) = send_req(&app, Method::GET, uri, None, &[]).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{uri} must be 403");
    }

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/content",
        Some(json!({ "path": "escape_link.txt", "content": "overwrite" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(
        std::fs::read_to_string(&secret_outside).unwrap(),
        "TOP_SECRET_OUTSIDE_DATA"
    );

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/delete",
        Some(json!({ "paths": ["escape_link.txt"] })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert!(secret_outside.exists());

    // 4. Sensitive paths blocked (403) across read, download, overwrite, rename, delete
    for sensitive in [
        ".config/poco-panel.env",
        ".ssh/id_ed25519",
        ".ssh/authorized_keys",
    ] {
        let (st, _, _) = send_req(
            &app,
            Method::GET,
            &format!("/api/files/content?path={sensitive}"),
            None,
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "read {sensitive} must be 403");

        let (st, _, _) = send_req(
            &app,
            Method::GET,
            &format!("/api/files/download?path={sensitive}"),
            None,
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "download {sensitive} must be 403");

        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/files/content",
            Some(json!({ "path": sensitive, "content": "pwned" })),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "write {sensitive} must be 403");

        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/files/rename",
            Some(json!({ "path": sensitive, "new_name": "stolen.txt" })),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "rename {sensitive} must be 403");

        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/files/delete",
            Some(json!({ "paths": [sensitive] })),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "delete {sensitive} must be 403");
    }

    // 5. Deleting/renaming `.config` or `.ssh` containing protected files is also blocked (403)
    for dir in [".config", ".ssh"] {
        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/files/rename",
            Some(json!({ "path": dir, "new_name": "renamed_dir" })),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "renaming {dir} must be 403");

        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/files/delete",
            Some(json!({ "paths": ["safe.txt", dir] })),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "batch delete containing {dir} must be 403");
        // Atomic validation ensures safe.txt was NOT deleted when batch failed
        assert!(sandbox.path().join("safe.txt").exists());
    }

    std::env::remove_var("POCO_PANEL_FILES_ROOT");
}

#[tokio::test]
async fn test_files_auth_and_csrf_enforcement() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("POCO_PANEL_PASSWORD", "files-secret-pass");
    std::env::remove_var("POCO_PANEL_FILES_ROOT");
    let app = demo_app();

    // 1. Unauthenticated GET & POST on /api/files/* blocked with 401
    let (st, _, _) = send_req(&app, Method::GET, "/api/files/list", None, &[]).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/files/download?path=notes/catatan-server.md",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/mkdir",
        Some(json!({ "path": "", "name": "unauth" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // 2. Cross-site POST to /api/files/* blocked with 403 by CSRF guard
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/mkdir",
        Some(json!({ "path": "", "name": "csrf" })),
        &[
            ("X-Panel-Token", "files-secret-pass"),
            ("sec-fetch-site", "cross-site"),
        ],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _, _) = send_multipart(
        &app,
        "/api/files/upload?path=notes",
        "CSRFBOUND",
        &[("file", "csrf.txt", b"no")],
        &[
            ("X-Panel-Token", "files-secret-pass"),
            ("host", "panel.example.com"),
            ("origin", "https://evil.invalid"),
        ],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 3. Authenticated same-origin request succeeds
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/mkdir",
        Some(json!({ "path": "", "name": "authorized-folder" })),
        &[
            ("X-Panel-Token", "files-secret-pass"),
            ("sec-fetch-site", "same-origin"),
        ],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    std::env::remove_var("POCO_PANEL_PASSWORD");
}

#[tokio::test]
async fn test_files_upload_limit_truncation_and_permission_preservation() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");

    let sandbox = TempDir::new().unwrap();
    // Create executable script (0755) and >512 KiB text file
    let script = sandbox.path().join("run.sh");
    std::fs::write(&script, "#!/usr/bin/env bash\necho old\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let big_text = "A".repeat(600 * 1024);
    std::fs::write(sandbox.path().join("big.log"), &big_text).unwrap();

    std::env::set_var("POCO_PANEL_FILES_ROOT", sandbox.path());
    std::env::set_var("POCO_PANEL_MAX_UPLOAD_MB", "1");
    let app = demo_app();

    // 1. Reading >512 KiB text file returns truncated=true and exact 512 KiB content
    let (st, _, body) =
        send_req(&app, Method::GET, "/api/files/content?path=big.log", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let parsed = parse_json(&body);
    assert_eq!(parsed["truncated"], true);
    assert_eq!(parsed["size_bytes"], 600 * 1024);
    assert_eq!(parsed["content"].as_str().unwrap().len(), 512 * 1024);

    // 2. Saving an existing executable script preserves 0755 mode
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/content",
        Some(json!({ "path": "run.sh", "content": "#!/usr/bin/env bash\necho new\n" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let mode = std::fs::metadata(&script).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755, "atomic save must preserve executable permissions");

    // 3. Uploading >1 MiB when POCO_PANEL_MAX_UPLOAD_MB=1 returns 413 Payload Too Large
    let oversized = vec![b'Z'; 1024 * 1024 + 16];
    let (st, _, _) = send_multipart(
        &app,
        "/api/files/upload?path=&overwrite=true",
        "LIMITBOUND",
        &[("files", "too-big.bin", &oversized)],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);

    std::env::remove_var("POCO_PANEL_FILES_ROOT");
    std::env::remove_var("POCO_PANEL_MAX_UPLOAD_MB");
}


