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
    assert_eq!(h["version"], "1.0.0");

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
