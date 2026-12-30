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

    // Overview & /api/links expose all homelab/AI/subdomain link fields
    let (st, _, body) = send_req(&app, Method::GET, "/api/overview", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let links = &parse_json(&body)["links"];
    for key in [
        "n8n",
        "adguard",
        "vaultwarden",
        "stirling_pdf",
        "poco_panel",
        "public_site",
        "orca_server",
    ] {
        assert!(
            links[key].as_str().unwrap().starts_with("https://"),
            "missing default link for {key}"
        );
    }
    assert!(links["custom_links"].is_array());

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

    // Custom links reject invalid scheme or empty name
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/links",
        Some(json!({
            "custom_links": [{ "name": "Bad", "url": "javascript:alert(1)", "port": ":443" }]
        })),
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
            "stirling_pdf": "https://poco-f4.ts.net:8043",
            "poco_panel": "https://panel.example.test",
            "public_site": "https://example.test",
            "orca_server": "https://orca.example.test",
            "custom_links": [
                { "name": "Website www", "url": "https://www.example.test", "port": ":8080" }
            ]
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
    assert_eq!(saved["poco_panel"], "https://panel.example.test");
    assert_eq!(saved["public_site"], "https://example.test");
    assert_eq!(saved["orca_server"], "https://orca.example.test");
    assert_eq!(saved["custom_links"][0]["name"], "Website www");
    assert_eq!(saved["custom_links"][0]["url"], "https://www.example.test");
    assert_eq!(saved["custom_links"][0]["port"], ":8080");

    let (st, _, body) = send_req(&app, Method::GET, "/api/links", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let reloaded = parse_json(&body);
    assert_eq!(reloaded["stirling_pdf"], "https://poco-f4.ts.net:8043");
    assert_eq!(reloaded["orca_server"], "https://orca.example.test");
    assert_eq!(reloaded["custom_links"][0]["url"], "https://www.example.test");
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

// ---------------------------------------------------------------------------
// POCO Panel v3.1.0 Integration & Security Tests
// ---------------------------------------------------------------------------

fn build_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    let mut cur = Cursor::new(Vec::new());
    {
        let mut w = ZipWriter::new(&mut cur);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in entries {
            if name.ends_with('/') {
                w.add_directory(*name, opts).unwrap();
            } else {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
        }
        w.finish().unwrap();
    }
    cur.into_inner()
}

async fn send_multipart_mixed(
    app: &axum::Router,
    uri: &str,
    boundary: &str,
    text_fields: &[(&str, &str)],
    file_parts: &[(&str, &str, &[u8])],
    extra_headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut payload = Vec::new();
    for (k, v) in text_fields {
        payload.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        payload.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes(),
        );
    }
    for (field_name, filename, content) in file_parts {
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
async fn test_v31_metrics_history_7d_downsampling_and_persistence() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    let (st, _, body) =
        send_req(&app, Method::GET, "/api/metrics/history?range=7d", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let m7 = parse_json(&body);
    assert_eq!(m7["range"], "7d");
    let p7 = m7["points"].as_array().unwrap();
    assert!(!p7.is_empty());
    assert!(
        p7.len() <= 168,
        "7d points must be downsampled to <= 168, got {}",
        p7.len()
    );

    // Verify 7d spans well beyond 24h (earliest point should be > 48h older than latest)
    let first_ts = chrono::DateTime::parse_from_rfc3339(p7[0]["ts"].as_str().unwrap()).unwrap();
    let last_ts =
        chrono::DateTime::parse_from_rfc3339(p7.last().unwrap()["ts"].as_str().unwrap()).unwrap();
    assert!(
        (last_ts - first_ts).num_hours() >= 140,
        "7d range should span ~7 days, got {} hours",
        (last_ts - first_ts).num_hours()
    );

    // Verify disk persistence round-trip via MetricsStore::new_with_path
    let td = TempDir::new().unwrap();
    let hist_path = td.path().join("poco-metrics-history.json");
    let store = poco_panel::metrics::MetricsStore::new_with_path(hist_path.clone());
    for i in 0..6 {
        store.record_point(poco_panel::models::MetricPoint {
            ts: poco_panel::drivers::now_iso(),
            cpu_percent: 10.0 + i as f64,
            ram_percent: 32.0,
            temp_c: 33.0,
            battery_pct: 52,
        });
    }
    let reloaded = poco_panel::metrics::MetricsStore::new_with_path(hist_path);
    assert_eq!(reloaded.len(), 6);
}

#[tokio::test]
async fn test_v31_events_bell_center_and_auto_recording() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // 1. Seeded demo events (4 total, 1 unread)
    let (st, _, body) = send_req(&app, Method::GET, "/api/events", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let initial = parse_json(&body);
    assert_eq!(initial["unread_count"], 1);
    let evs = initial["events"].as_array().unwrap();
    assert_eq!(evs.len(), 4);
    assert_eq!(evs[0]["read"], false);

    // 2. Actions automatically record events (service restart, backup, docker prune)
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/services/systemd/hermes-webui/restart",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, _) = send_req(&app, Method::POST, "/api/actions/backup-now", None, &[]).await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/prune",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, body) = send_req(&app, Method::GET, "/api/events", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let after = parse_json(&body);
    assert_eq!(after["events"].as_array().unwrap().len(), 7);
    assert_eq!(after["unread_count"], 4);

    // 3. Mark single event read
    let top_id = after["events"][0]["id"].as_str().unwrap().to_string();
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/events/read",
        Some(json!({ "id": top_id })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);
    assert_eq!(parse_json(&body)["unread_count"], 3);

    // 4. Mark all events read
    let (st, _, body) = send_req(&app, Method::POST, "/api/events/read", Some(json!({})), &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["unread_count"], 0);

    // 5. Clear all events
    let (st, _, body) = send_req(&app, Method::POST, "/api/events/clear", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);

    let (st, _, body) = send_req(&app, Method::GET, "/api/events", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["events"].as_array().unwrap().len(), 0);
    assert_eq!(parse_json(&body)["unread_count"], 0);
}

#[tokio::test]
async fn test_v31_logs_sse_stream_and_download() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // 1. Invalid source rejected on both download & stream
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/logs/download?source=../../etc/passwd&lines=10",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/logs/stream?source=invalid-src&lines=10",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 2. Valid log download
    let (st, headers, bytes) = send_req(
        &app,
        Method::GET,
        "/api/logs/download?source=9router&lines=50",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "text/plain; charset=utf-8"
    );
    assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    let cd = headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(cd, "attachment; filename=\"9router.log\"");
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("9Router"));

    // 3. Live SSE stream over real TCP connection
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET /api/logs/stream?source=9router&lines=5 HTTP/1.1\r\nHost: {addr}\r\nAccept: text/event-stream\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();

    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    let mut found_data = false;
    for _ in 0..8 {
        match tokio::time::timeout(std::time::Duration::from_secs(3), stream.read(&mut tmp)).await {
            Ok(Ok(n)) if n > 0 => {
                buf.extend_from_slice(&tmp[..n]);
                let s = String::from_utf8_lossy(&buf);
                if s.contains("data:") && s.contains("9Router") {
                    found_data = true;
                    break;
                }
            }
            _ => break,
        }
    }
    let response_text = String::from_utf8_lossy(&buf).to_string();
    assert!(
        response_text.starts_with("HTTP/1.1 200"),
        "expected 200 OK SSE response, got:\n{response_text}"
    );
    assert!(
        response_text.to_ascii_lowercase().contains("text/event-stream"),
        "expected text/event-stream header, got:\n{response_text}"
    );
    assert!(
        found_data,
        "expected initial SSE data payload with 9Router logs, got:\n{response_text}"
    );

    // Verify SSE data line parses as JSON with `line` and `ts`
    let data_line = response_text
        .lines()
        .find(|l| l.starts_with("data:"))
        .expect("SSE data line")
        .trim_start_matches("data:")
        .trim();
    let evt_json: Value = serde_json::from_str(data_line).expect("SSE JSON payload");
    assert!(evt_json["line"].as_str().unwrap().contains("9Router"));
    assert!(evt_json["ts"].as_str().unwrap().contains('T'));

    drop(stream);
    server.abort();
}

#[tokio::test]
async fn test_v31_processes_and_cgroup_mem_safe() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // 1. CPU sort
    let (st, _, body) = send_req(&app, Method::GET, "/api/processes?sort=cpu", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let cpu_res = parse_json(&body);
    assert_eq!(cpu_res["sort"], "cpu");
    let procs = cpu_res["processes"].as_array().unwrap();
    assert_eq!(procs.len(), 10);
    for w in procs.windows(2) {
        assert!(
            w[0]["cpu_percent"].as_f64().unwrap() >= w[1]["cpu_percent"].as_f64().unwrap(),
            "CPU sort order violated"
        );
    }

    // All 8 containers present & Kernel 4.19 memcg-safe
    let containers = cpu_res["containers"].as_array().unwrap();
    assert_eq!(containers.len(), 8);
    let cnames: Vec<&str> = containers
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    for expected in [
        "9router",
        "uptime-kuma",
        "caddy",
        "cloudflared",
        "n8n",
        "adguardhome",
        "vaultwarden",
        "stirling-pdf",
    ] {
        assert!(cnames.contains(&expected), "missing container {expected}");
    }
    for c in containers {
        assert_eq!(c["mem_limit_bytes"], 0);
        assert_eq!(c["cgroup_mem_safe"], true);
    }

    // 2. RAM sort
    let (st, _, body) = send_req(&app, Method::GET, "/api/processes?sort=mem", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let mem_res = parse_json(&body);
    assert_eq!(mem_res["sort"], "mem");
    let mem_procs = mem_res["processes"].as_array().unwrap();
    for w in mem_procs.windows(2) {
        assert!(
            w[0]["mem_mb"].as_f64().unwrap() >= w[1]["mem_mb"].as_f64().unwrap(),
            "RAM sort order violated"
        );
    }
}

#[tokio::test]
async fn test_v31_files_compress_extract_and_zip_slip_guard() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");

    let sandbox = TempDir::new().unwrap();
    std::fs::create_dir_all(sandbox.path().join("notes")).unwrap();
    std::fs::create_dir_all(sandbox.path().join(".config")).unwrap();
    std::fs::create_dir_all(sandbox.path().join(".ssh")).unwrap();
    std::fs::write(sandbox.path().join("notes/a.txt"), "Alpha content").unwrap();
    std::fs::write(sandbox.path().join("notes/b.txt"), "Beta content").unwrap();
    std::fs::write(
        sandbox.path().join(".config/poco-panel.env"),
        "POCO_PANEL_PASSWORD=secret\n",
    )
    .unwrap();
    std::fs::write(sandbox.path().join(".ssh/id_ed25519"), "PRIVATE KEY").unwrap();

    // Plant Zip-Slip & sensitive-target malicious archives
    let evil_slip = build_test_zip(&[("../escaped.txt", b"hacked")]);
    std::fs::write(sandbox.path().join("notes/zipslip.zip"), &evil_slip).unwrap();

    let evil_sens = build_test_zip(&[(".ssh/authorized_keys", b"ssh-rsa attacker")]);
    std::fs::write(sandbox.path().join("notes/sens.zip"), &evil_sens).unwrap();

    std::env::set_var("POCO_PANEL_FILES_ROOT", sandbox.path());
    let app = demo_app();

    // 1. Compress valid files
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/files/compress",
        Some(json!({
            "paths": ["notes/a.txt", "notes/b.txt"],
            "archive_name": "bundle.zip",
            "dest_dir": "notes"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let comp = parse_json(&body);
    assert_eq!(comp["ok"], true);
    assert_eq!(comp["path"], "notes/bundle.zip");
    assert_eq!(comp["file_count"], 2);
    assert!(comp["size_bytes"].as_u64().unwrap() > 0);

    // 2. Extract newly created ZIP into subfolder
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/files/extract",
        Some(json!({
            "path": "notes/bundle.zip",
            "dest_dir": "notes/extracted"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let ext = parse_json(&body);
    assert_eq!(ext["ok"], true);
    assert_eq!(ext["dest_dir"], "notes/extracted");
    assert_eq!(ext["extracted_files"], 2);
    assert_eq!(
        std::fs::read_to_string(sandbox.path().join("notes/extracted/a.txt")).unwrap(),
        "Alpha content"
    );
    assert_eq!(
        std::fs::read_to_string(sandbox.path().join("notes/extracted/b.txt")).unwrap(),
        "Beta content"
    );

    // 3. Empty paths rejected (400)
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/compress",
        Some(json!({ "paths": [] })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 4. Sensitive files & containers rejected from compression (403)
    for bad in [".config/poco-panel.env", ".ssh/id_ed25519", ".ssh"] {
        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/files/compress",
            Some(json!({ "paths": [bad] })),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "compress {bad} must be 403");
    }

    // 5. Zip-Slip archive rejected (400) and nothing written outside
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/extract",
        Some(json!({ "path": "notes/zipslip.zip", "dest_dir": "notes" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(!sandbox.path().join("escaped.txt").exists());

    // 6. Archive containing sensitive path rejected (403)
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/files/extract",
        Some(json!({ "path": "notes/sens.zip", "dest_dir": "" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert!(!sandbox.path().join(".ssh/authorized_keys").exists());

    std::env::remove_var("POCO_PANEL_FILES_ROOT");
}

#[tokio::test]
async fn test_v31_backup_download_inspect_and_traversal_guard() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    let (_, _, list_body) = send_req(&app, Method::GET, "/api/backups", None, &[]).await;
    let first_name = parse_json(&list_body)["backups"][0]["filename"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Download returns valid GZIP tar.gz attachment + nosniff
    let (st, headers, bytes) = send_req(
        &app,
        Method::GET,
        &format!("/api/backups/{first_name}/download"),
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
    assert!(cd.starts_with("attachment;"), "got {cd}");
    assert!(bytes.starts_with(&[0x1f, 0x8b]), "must be valid gzip magic");

    // 2. Inspect lists realistic homelab snapshot contents
    let (st, _, body) = send_req(
        &app,
        Method::GET,
        &format!("/api/backups/{first_name}/inspect"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let insp = parse_json(&body);
    assert_eq!(insp["filename"], first_name);
    assert_eq!(insp["truncated"], false);
    let paths: Vec<&str> = insp["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap())
        .collect();
    for expected in [
        "9router/db.sqlite",
        "vaultwarden/db.sqlite3",
        "n8n/database.sqlite",
        "adguard/AdGuardHome.yaml",
        ".hermes/config.yaml",
    ] {
        assert!(paths.contains(&expected), "missing backup entry {expected}");
    }

    // 3. Missing backup -> 404
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/backups/nonexistent-2026.tar.gz/inspect",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 4. Traversal & disallowed extension rejected (400)
    for bad in [
        "foo..bar.tar.gz",
        "..%2Fetc%2Fpasswd",
        "not-an-archive.sh",
    ] {
        let (st1, _, _) = send_req(
            &app,
            Method::GET,
            &format!("/api/backups/{bad}/download"),
            None,
            &[],
        )
        .await;
        assert_eq!(st1, StatusCode::BAD_REQUEST, "download {bad} should be 400");

        let (st2, _, _) = send_req(
            &app,
            Method::GET,
            &format!("/api/backups/{bad}/inspect"),
            None,
            &[],
        )
        .await;
        assert_eq!(st2, StatusCode::BAD_REQUEST, "inspect {bad} should be 400");
    }
}

#[tokio::test]
async fn test_v31_cron_manager_crud_run_and_validation() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // 1. Pre-seeded 4 real homelab cron jobs
    let (st, _, body) = send_req(&app, Method::GET, "/api/cron", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let list = parse_json(&body);
    let jobs = list["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 4);
    let scripts: Vec<&str> = jobs
        .iter()
        .map(|j| j["script_name"].as_str().unwrap())
        .collect();
    assert!(scripts.contains(&"backup-homeserver.sh"));
    assert!(scripts.contains(&"battery-watchdog.sh"));
    assert!(scripts.contains(&"obsidian-sync.sh"));
    assert!(scripts.contains(&"docker-maintenance.sh"));

    // 2. Invalid schedule / command rejected with 400
    for bad_payload in [
        json!({ "schedule": "* * *", "command": "echo hi" }),
        json!({ "schedule": "0 3 * * ;id", "command": "echo hi" }),
        json!({ "schedule": "*/5 * * * *\nid", "command": "echo hi" }),
        json!({ "schedule": "*/5 * * * *", "command": "" }),
        json!({ "schedule": "*/5 * * * *", "command": "echo ok\nrm -rf /" }),
    ] {
        let (st, _, _) = send_req(&app, Method::POST, "/api/cron", Some(bad_payload), &[]).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }

    // 3. Add new cron job
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/cron",
        Some(json!({
            "schedule": "*/30 * * * *",
            "command": "/home/server/scripts/health-ping.sh",
            "enabled": true
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let created = parse_json(&body);
    assert_eq!(created["ok"], true);
    assert_eq!(created["job"]["human_label"], "Tiap 30 menit");
    assert_eq!(created["job"]["script_name"], "health-ping.sh");
    let job_id = created["job"]["id"].as_str().unwrap().to_string();

    // 4. Toggle disabled then re-enabled
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        &format!("/api/cron/{job_id}/toggle"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["job"]["enabled"], false);

    // 5. Update schedule & command
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        &format!("/api/cron/{job_id}/update"),
        Some(json!({
            "schedule": "0 5 * * *",
            "command": "/home/server/scripts/health-ping-v2.sh",
            "enabled": true
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let updated = parse_json(&body);
    assert_eq!(updated["job"]["human_label"], "Harian 05:00");
    assert_eq!(updated["job"]["enabled"], true);
    let updated_id = updated["job"]["id"].as_str().unwrap().to_string();

    // 6. Run existing job manually
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        &format!("/api/cron/{updated_id}/run"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let run = parse_json(&body);
    assert_eq!(run["ok"], true);
    assert_eq!(run["exit_code"], 0);
    assert!(run["output"].as_str().unwrap().contains("health-ping-v2.sh"));

    // 7. Delete job & verify 404 afterwards
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        &format!("/api/cron/{updated_id}/delete"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/cron/{updated_id}/run"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_v31_docker_update_and_prune_confirmation() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // 1. Update requires confirm: true
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/9router/update",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/9router/update",
        Some(json!({ "confirm": false })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 2. Non-allowlisted container rejected
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/untrusted-container/update",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 3. Valid allowlisted update succeeds
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/9router/update",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let upd = parse_json(&body);
    assert_eq!(upd["ok"], true);
    assert_eq!(upd["name"], "9router");
    assert!(!upd["output"].as_str().unwrap().is_empty());

    // 4. Existing restart route still works alongside /update
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/9router/restart",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // 5. Docker prune requires confirm: true
    let (st, _, _) = send_req(&app, Method::POST, "/api/services/docker/prune", None, &[]).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/services/docker/prune",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pr = parse_json(&body);
    assert_eq!(pr["ok"], true);
    assert!(!pr["reclaimed"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn test_v31_network_ports_and_auth_sessions_management() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("POCO_PANEL_PASSWORD", "sessions-secret-31");
    let app = demo_app();

    // 1. Protected endpoints require auth
    let (st, _, _) = send_req(&app, Method::GET, "/api/network/ports", None, &[]).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _, _) = send_req(&app, Method::GET, "/api/auth/sessions", None, &[]).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // 2. Failed login attempt recorded in audit
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({ "password": "wrong" })),
        &[
            ("cf-connecting-ip", "198.51.100.7"),
            ("user-agent", "BadBot/1.0"),
        ],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // 3. Create two distinct sessions
    let (st1, h1, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({ "password": "sessions-secret-31" })),
        &[
            ("cf-connecting-ip", "100.88.42.10"),
            ("user-agent", "DesktopBrowser/1.0"),
        ],
    )
    .await;
    assert_eq!(st1, StatusCode::OK);
    let cookie1 = h1
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let raw_token1 = cookie1.split('=').nth(1).unwrap().to_string();

    let (st2, h2, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({ "password": "sessions-secret-31" })),
        &[
            ("cf-connecting-ip", "100.88.42.20"),
            ("user-agent", "MobilePWA/1.0"),
        ],
    )
    .await;
    assert_eq!(st2, StatusCode::OK);
    let cookie2 = h2
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let raw_token2 = cookie2.split('=').nth(1).unwrap().to_string();

    // 4. Inspect active network ports
    let (st, _, body) = send_req(
        &app,
        Method::GET,
        "/api/network/ports",
        None,
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let ports_json = parse_json(&body);
    let ports = ports_json["ports"].as_array().unwrap();
    assert!(!ports.is_empty());
    for w in ports.windows(2) {
        assert!(w[0]["port"].as_u64().unwrap() <= w[1]["port"].as_u64().unwrap());
    }
    assert!(ports
        .iter()
        .any(|p| p["port"] == 7777 && p["known_service"] == "POCO Panel" && p["exposure"] == "local"));
    assert!(ports
        .iter()
        .any(|p| p["port"] == 2222 && p["exposure"] == "lan"));

    // 5. Inspect sessions & audit log — MUST NEVER leak raw 64-hex tokens
    let (st, _, body) = send_req(
        &app,
        Method::GET,
        "/api/auth/sessions",
        None,
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let body_str = String::from_utf8_lossy(&body);
    assert!(!body_str.contains(&raw_token1), "session token 1 leaked!");
    assert!(!body_str.contains(&raw_token2), "session token 2 leaked!");

    let sess_json = parse_json(&body);
    assert_eq!(sess_json["auth_required"], true);
    let cur_id = sess_json["current_session_id"].as_str().unwrap().to_string();
    assert_eq!(cur_id.len(), 8);
    let sessions = sess_json["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0]["current"], true);
    assert_eq!(sessions[0]["id"], cur_id);

    let audit = sess_json["recent_logins"].as_array().unwrap();
    assert_eq!(audit.len(), 3);
    assert!(audit.iter().any(|a| a["ok"] == false && a["ip"] == "198.51.100.7"));
    assert!(audit.iter().any(|a| a["ok"] == true && a["ip"] == "100.88.42.10"));

    // 6. Revoke session 2 by ID -> cookie2 invalidated, cookie1 stays valid
    let other_id = sessions
        .iter()
        .find(|s| s["current"] == false)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        &format!("/api/auth/sessions/{other_id}/revoke"),
        None,
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);

    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("cookie", &cookie2)],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Unknown session ID -> 404
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/sessions/deadbeef/revoke",
        None,
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 7. Create session 3, revoke-all with keep_current=true -> revokes session 3 only
    let (_, h3, _) = send_req(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json!({ "password": "sessions-secret-31" })),
        &[("cf-connecting-ip", "100.88.42.30")],
    )
    .await;
    let cookie3 = h3
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/auth/sessions/revoke-all",
        Some(json!({ "keep_current": true })),
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["revoked"], 1);

    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("cookie", &cookie3)],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // 8. Revoke-all with keep_current=false revokes current session too
    let (st, _, body) = send_req(
        &app,
        Method::POST,
        "/api/auth/sessions/revoke-all",
        Some(json!({ "keep_current": false })),
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["revoked"], 1);

    let (st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/overview",
        None,
        &[("cookie", &cookie1)],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    std::env::remove_var("POCO_PANEL_PASSWORD");
}

#[tokio::test]
async fn test_v31_hosting_static_site_deploy_wizard() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let app = demo_app();

    // 1. Valid ZIP with nested `dist/` folder flattens automatically & updates Caddyfile with SPA try_files
    let site_zip = build_test_zip(&[
        ("dist/", b""),
        ("dist/index.html", b"<!doctype html><h1>My SPA</h1>"),
        ("dist/assets/app.js", b"console.log('poco')"),
    ]);

    let (st, _, body) = send_multipart_mixed(
        &app,
        "/api/hosting/sites/deploy",
        "SITEBOUND1",
        &[
            ("name", "my-spa"),
            ("hostname", "spa.example.com"),
            ("spa", "true"),
        ],
        &[("file", "build.zip", &site_zip)],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let dep = parse_json(&body);
    assert_eq!(dep["ok"], true);
    assert_eq!(dep["site_name"], "my-spa");
    assert_eq!(dep["hostname"], "spa.example.com");
    assert_eq!(dep["spa"], true);
    assert_eq!(dep["extracted_files"], 2);
    assert_eq!(dep["caddy_reloaded"], true);
    assert!(dep["cloudflare_hint"]
        .as_str()
        .unwrap()
        .contains("spa.example.com"));

    // Verify hosting status reflects new site + Caddyfile SPA block
    let (st, _, status_body) = send_req(&app, Method::GET, "/api/hosting/status", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let hst = parse_json(&status_body);
    let cf = hst["caddyfile"].as_str().unwrap();
    assert!(cf.contains("http://spa.example.com {"));
    assert!(cf.contains("/srv/sites/my-spa"));
    assert!(cf.contains("try_files {path} /index.html"));
    assert!(hst["sites"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["name"] == "my-spa" && s["files_count"] == 2));

    // 2. Single HTML deploy without hostname skips Caddyfile reload
    let (st, _, body) = send_multipart_mixed(
        &app,
        "/api/hosting/sites/deploy",
        "SITEBOUND2",
        &[("name", "landing-page"), ("hostname", ""), ("spa", "false")],
        &[("file", "index.html", b"<h1>Halo</h1>")],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let dep2 = parse_json(&body);
    assert_eq!(dep2["ok"], true);
    assert_eq!(dep2["extracted_files"], 1);
    assert_eq!(dep2["caddy_reloaded"], false);

    // 3. Invalid slug rejected (400)
    for bad_slug in ["Bad_Slug", "-leading-dash", "../escape"] {
        let (st, _, _) = send_multipart_mixed(
            &app,
            "/api/hosting/sites/deploy",
            "SITEBOUND3",
            &[("name", bad_slug), ("hostname", ""), ("spa", "false")],
            &[("file", "index.html", b"<h1>No</h1>")],
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "slug {bad_slug} must be 400");
    }

    // 4. Invalid hostname rejected (400)
    for bad_host in ["not-a-domain", "evil.com:7777", "evil.com { reverse_proxy :7777"] {
        let (st, _, _) = send_multipart_mixed(
            &app,
            "/api/hosting/sites/deploy",
            "SITEBOUND4",
            &[("name", "ok-site"), ("hostname", bad_host), ("spa", "false")],
            &[("file", "index.html", b"<h1>No</h1>")],
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "host {bad_host} must be 400");
    }

    // 5. Zip-Slip archive uploaded to site deploy wizard rejected (400)
    let evil_zip = build_test_zip(&[("../../evil.html", b"pwn")]);
    let (st, _, _) = send_multipart_mixed(
        &app,
        "/api/hosting/sites/deploy",
        "SITEBOUND5",
        &[("name", "evil-site"), ("hostname", ""), ("spa", "false")],
        &[("file", "evil.zip", &evil_zip)],
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_v32_hosting_analytics_ranges_filters_enable_and_clear() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::remove_var("POCO_PANEL_PASSWORD");
    std::env::remove_var("POCO_PANEL_CADDY_LOG");
    let app = demo_app();

    // 1. Verify 24h, 7d, 30d ranges & complete JSON schema
    let (st, _, b24) = send_req(
        &app,
        Method::GET,
        "/api/hosting/analytics?range=24h&host=all&include_bots=0",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let a24 = parse_json(&b24);
    assert_eq!(a24["logging_enabled"], true);
    assert_eq!(a24["log_file_exists"], true);
    assert!(a24["log_path"].as_str().unwrap().ends_with("access.log"));
    assert_eq!(a24["range"], "24h");
    assert_eq!(a24["selected_host"], "all");
    assert_eq!(a24["include_bots"], false);
    assert_eq!(a24["series"].as_array().unwrap().len(), 24);
    assert!(a24["series"][0]["label"].as_str().unwrap().ends_with(":00"));
    assert_eq!(a24["hosts"], json!(["porto.tagihyuk.my.id", "tagihyuk.my.id"]));

    let (st, _, b7) = send_req(
        &app,
        Method::GET,
        "/api/hosting/analytics?range=7d&host=all&include_bots=0",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let a7 = parse_json(&b7);
    assert_eq!(a7["range"], "7d");
    assert_eq!(a7["series"].as_array().unwrap().len(), 7);
    assert!(a7["summary"]["page_views"].as_u64().unwrap() > a24["summary"]["page_views"].as_u64().unwrap());
    assert!(a7["summary"]["unique_visitors"].as_u64().unwrap() > 0);
    assert!(a7["summary"]["bot_views"].as_u64().unwrap() > 0);
    assert!(a7["summary"]["total_requests"].as_u64().unwrap() > a7["summary"]["page_views"].as_u64().unwrap());
    assert!(a7["summary"]["bandwidth_bytes"].as_u64().unwrap() > 0);
    assert!(a7["summary"]["error_4xx_5xx"].is_u64());

    // Validate top_* and recent_visitors item schemas
    let top_page = &a7["top_pages"].as_array().unwrap()[0];
    assert!(top_page["host"].is_string());
    assert!(top_page["path"].is_string());
    assert!(top_page["views"].as_u64().unwrap() > 0);
    assert!(top_page["unique_visitors"].as_u64().unwrap() > 0);

    let top_country = &a7["top_countries"].as_array().unwrap()[0];
    assert!(top_country["code"].is_string());
    assert!(top_country["name"].is_string());
    assert!(top_country["views"].as_u64().unwrap() > 0);
    assert!(top_country["unique_visitors"].as_u64().unwrap() > 0);

    let top_dev = &a7["top_devices"].as_array().unwrap()[0];
    assert!(top_dev["label"].is_string());
    assert!(top_dev["views"].as_u64().unwrap() > 0);
    assert!(top_dev["percent"].as_f64().unwrap() > 0.0);

    let top_br = &a7["top_browsers"].as_array().unwrap()[0];
    assert!(top_br["label"].is_string());
    assert!(top_br["views"].as_u64().unwrap() > 0);
    assert!(top_br["percent"].as_f64().unwrap() > 0.0);

    let top_ref = &a7["top_referers"].as_array().unwrap()[0];
    assert!(top_ref["source"].is_string());
    assert!(top_ref["views"].as_u64().unwrap() > 0);

    let recent = a7["recent_visitors"].as_array().unwrap();
    assert!(!recent.is_empty());
    assert!(recent.len() <= 50);
    assert!(recent.iter().all(|v| v["is_bot"] == false));
    let sample_v = &recent[0];
    for key in [
        "ts",
        "ip",
        "country_code",
        "country_name",
        "host",
        "path",
        "device",
        "os",
        "browser",
        "referer",
        "user_agent",
    ] {
        assert!(sample_v[key].is_string(), "missing string field {key}");
    }
    assert!(sample_v["status"].is_u64());
    assert!(sample_v["is_bot"].is_boolean());

    let (st, _, b30) = send_req(
        &app,
        Method::GET,
        "/api/hosting/analytics?range=30d",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let a30 = parse_json(&b30);
    assert_eq!(a30["range"], "30d");
    assert_eq!(a30["series"].as_array().unwrap().len(), 30);
    assert!(a30["summary"]["page_views"].as_u64().unwrap() > a7["summary"]["page_views"].as_u64().unwrap());

    // 2. Host filter isolates selected host while returning all observed hosts
    let (st, _, b_host) = send_req(
        &app,
        Method::GET,
        "/api/hosting/analytics?range=7d&host=porto.tagihyuk.my.id&include_bots=0",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let a_host = parse_json(&b_host);
    assert_eq!(a_host["selected_host"], "porto.tagihyuk.my.id");
    assert_eq!(a_host["hosts"], json!(["porto.tagihyuk.my.id", "tagihyuk.my.id"]));
    assert!(a_host["summary"]["page_views"].as_u64().unwrap() > 0);
    assert!(a_host["summary"]["page_views"].as_u64().unwrap() < a7["summary"]["page_views"].as_u64().unwrap());
    assert!(a_host["recent_visitors"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["host"] == "porto.tagihyuk.my.id"));

    // 3. include_bots=1 includes bots in page_views & recent_visitors
    let (st, _, b_bots) = send_req(
        &app,
        Method::GET,
        "/api/hosting/analytics?range=7d&host=all&include_bots=1",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let a_bots = parse_json(&b_bots);
    assert_eq!(a_bots["include_bots"], true);
    assert_eq!(
        a_bots["summary"]["page_views"].as_u64().unwrap(),
        a7["summary"]["page_views"].as_u64().unwrap() + a7["summary"]["bot_views"].as_u64().unwrap()
    );
    assert!(a_bots["recent_visitors"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["is_bot"] == true));

    // 4. Disable analytics in Caddyfile then re-enable via POST /api/hosting/analytics/enable
    let plain_caddyfile = "{\n\tauto_https off\n}\n\n:80 {\n\troot * /srv/sites/default\n\tfile_server\n}\n";
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/hosting/caddyfile",
        Some(json!({ "content": plain_caddyfile })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, b_off) = send_req(&app, Method::GET, "/api/hosting/analytics", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&b_off)["logging_enabled"], false);

    let (st, _, b_en) = send_req(
        &app,
        Method::POST,
        "/api/hosting/analytics/enable",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let en = parse_json(&b_en);
    assert_eq!(en["ok"], true);
    assert_eq!(en["logging_enabled"], true);
    assert!(!en["output"].as_str().unwrap().is_empty());

    let (st, _, b_status) = send_req(&app, Method::GET, "/api/hosting/status", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let updated_cf = parse_json(&b_status)["caddyfile"].as_str().unwrap().to_string();
    assert!(updated_cf.contains("(poco_analytics) {"));
    assert!(updated_cf.contains("\timport poco_analytics"));

    // 5. Clear requires confirm: true
    let (st, _, _) = send_req(&app, Method::POST, "/api/hosting/analytics/clear", None, &[]).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/hosting/analytics/clear",
        Some(json!({ "confirm": false })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, b_clr) = send_req(
        &app,
        Method::POST,
        "/api/hosting/analytics/clear",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let clr = parse_json(&b_clr);
    assert_eq!(clr["ok"], true);
    assert!(!clr["message"].as_str().unwrap().is_empty());

    let (st, _, b_after) = send_req(&app, Method::GET, "/api/hosting/analytics?range=7d", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let after = parse_json(&b_after);
    assert_eq!(after["summary"]["page_views"], 0);
    assert_eq!(after["summary"]["total_requests"], 0);
    assert!(after["recent_visitors"].as_array().unwrap().is_empty());
    assert_eq!(after["series"].as_array().unwrap().len(), 7);

    // Events recorded for enable + clear
    let (st, _, b_ev) = send_req(&app, Method::GET, "/api/events", None, &[]).await;
    assert_eq!(st, StatusCode::OK);
    let events = parse_json(&b_ev)["events"].as_array().unwrap().clone();
    assert!(events.iter().any(|e| e["category"] == "hosting" && e["title"].as_str().unwrap().contains("Statistik")));
    assert!(events.iter().any(|e| e["category"] == "hosting" && e["title"].as_str().unwrap().contains("dibersihkan")));
}

#[tokio::test]
async fn test_v32_hosting_analytics_auth_csrf_and_live_log_file() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("POCO_PANEL_PASSWORD", "analytics-secret-32");
    std::env::remove_var("POCO_PANEL_CADDY_LOG");
    let app = demo_app();

    // 1. Unauthenticated access blocked with 401 on all 3 routes
    let (st, _, _) = send_req(&app, Method::GET, "/api/hosting/analytics", None, &[]).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _, _) = send_req(&app, Method::POST, "/api/hosting/analytics/enable", None, &[]).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/hosting/analytics/clear",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // 2. Cross-site POST blocked by CSRF guard with 403 even with valid token
    for uri in ["/api/hosting/analytics/enable", "/api/hosting/analytics/clear"] {
        let (st, _, _) = send_req(
            &app,
            Method::POST,
            uri,
            Some(json!({ "confirm": true })),
            &[
                ("X-Panel-Token", "analytics-secret-32"),
                ("sec-fetch-site", "cross-site"),
            ],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "CSRF must reject cross-site POST to {uri}");
    }

    // 3. Authenticated same-origin request succeeds
    let (st, _, body) = send_req(
        &app,
        Method::GET,
        "/api/hosting/analytics?range=7d",
        None,
        &[("X-Panel-Token", "analytics-secret-32")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(parse_json(&body)["summary"]["page_views"].as_u64().unwrap() > 0);

    // 4. LiveSystemDriver parses real Caddy JSON access.log via POCO_PANEL_CADDY_LOG and clears it
    std::env::remove_var("POCO_PANEL_PASSWORD");
    let tmp = TempDir::new().unwrap();
    let log_file = tmp.path().join("access.log");
    let rolled_file = tmp.path().join("access-2026-12-26.log");
    let now_ts = chrono::Utc::now().timestamp() as f64 - 120.0;
    let line = format!(
        r#"{{"level":"info","ts":{now_ts},"msg":"handled request","request":{{"remote_ip":"172.18.0.2","host":"tagihyuk.my.id","uri":"/live-test","headers":{{"Cf-Connecting-Ip":["114.124.210.99"],"Cf-Ipcountry":["ID"],"User-Agent":["Mozilla/5.0 (Linux; Android 14; POCO F4) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"]}}}},"status":200,"size":4096}}"#
    );
    std::fs::write(&log_file, format!("{line}\n")).unwrap();
    std::fs::write(&rolled_file, format!("{line}\n")).unwrap();
    std::env::set_var("POCO_PANEL_CADDY_LOG", &log_file);

    let live_app = build_router(AppState::new(Arc::new(
        poco_panel::drivers::LiveSystemDriver::new(),
    )));
    let (st, _, body) = send_req(
        &live_app,
        Method::GET,
        "/api/hosting/analytics?range=24h",
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let parsed = parse_json(&body);
    assert_eq!(parsed["log_file_exists"], true);
    assert_eq!(parsed["log_path"], log_file.to_string_lossy().as_ref());
    assert_eq!(parsed["summary"]["page_views"], 2);
    assert_eq!(parsed["summary"]["unique_visitors"], 1);
    assert_eq!(parsed["recent_visitors"][0]["path"], "/live-test");
    assert_eq!(parsed["recent_visitors"][0]["country_name"], "Indonesia");

    // Clear truncates primary access.log and removes rolled sibling
    let (st, _, body) = send_req(
        &live_app,
        Method::POST,
        "/api/hosting/analytics/clear",
        Some(json!({ "confirm": true })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json(&body)["ok"], true);
    assert!(!rolled_file.exists());
    assert_eq!(std::fs::read_to_string(&log_file).unwrap(), "");

    std::env::remove_var("POCO_PANEL_CADDY_LOG");
}



