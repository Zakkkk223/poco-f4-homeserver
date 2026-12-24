use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::net::UdpSocket;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use sysinfo::{Disks, Networks, System};

use crate::models::{
    is_allowed_action, is_allowed_log_source, is_allowed_service_action, is_allowed_systemd_unit,
    validate_caddyfile_content, validate_docker_name, validate_http_url, validate_tailnet_host,
    ActionResponse, BackupEntry, BackupsResponse, BatteryInfo, DiskInfo, DockerContainerInfo,
    HostingActionResponse, HostingContainerStatus, HostingSiteInfo, HostingStatusResponse,
    HostingToggleResponse, LinksConfig, LinksRequest, LogsResponse, NetworkInfo, OverviewResponse,
    PowerConfigRequest, PowerConfigResponse, RamInfo, ServicesResponse, SystemdServiceInfo,
    UpdateApplyResponse, UpdateCheckResponse, ZramInfo, APP_VERSION, SYSTEMD_UNITS,
};

#[derive(Debug)]
pub enum DriverError {
    Validation(String),
    Forbidden(String),
    NotFound(String),
    Execution(String),
}

impl std::fmt::Display for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Validation(m) | Self::Forbidden(m) | Self::NotFound(m) | Self::Execution(m) => {
                write!(f, "{m}")
            }
        }
    }
}

pub fn now_iso() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn home_dir() -> PathBuf {
    if let Ok(h) = std::env::var("HOME") {
        let trimmed = h.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    PathBuf::from("/home/server")
}

fn config_dir() -> PathBuf {
    home_dir().join(".config")
}

fn power_guard_path() -> PathBuf {
    config_dir().join("poco-power-guard.json")
}

fn watchdog_env_path() -> PathBuf {
    config_dir().join("poco-watchdog.env")
}

fn links_config_path() -> PathBuf {
    config_dir().join("poco-panel-links.json")
}

pub fn detect_mode() -> &'static str {
    if let Ok(val) = std::env::var("POCO_PANEL_DEMO") {
        match val.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => return "demo",
            "0" | "false" | "no" | "off" => return "live",
            _ => {}
        }
    }
    let has_bypass = Path::new("/proc/bypass_charging").exists();
    let has_systemd = Path::new("/run/systemd/system").exists();
    if !has_bypass && !has_systemd {
        "demo"
    } else {
        "live"
    }
}

fn shell_single_quote(val: &str) -> String {
    format!("'{}'", val.replace('\'', "'\"'\"'"))
}

fn parse_env_file(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(content) = fs::read_to_string(path) else {
        return map;
    };
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().trim_start_matches("export ").trim().to_string();
        let val = unquote_shell_value(v.trim());
        map.insert(key, val);
    }
    map
}

fn unquote_shell_value(raw: &str) -> String {
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        return raw[1..raw.len() - 1].to_string();
    }
    if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        return raw[1..raw.len() - 1].replace("'\"'\"'", "'");
    }
    raw.to_string()
}

pub fn load_power_config() -> PowerConfigResponse {
    let mut resume_pct = 45;
    let mut pause_pct = 55;
    let mut max_temp_c = 40;

    if let Ok(raw) = fs::read_to_string(power_guard_path()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(x) = v.get("resume_pct").and_then(|n| n.as_i64()) {
                resume_pct = x as i32;
            }
            if let Some(x) = v.get("pause_pct").and_then(|n| n.as_i64()) {
                pause_pct = x as i32;
            }
            if let Some(x) = v.get("max_temp_c").and_then(|n| n.as_i64()) {
                max_temp_c = x as i32;
            }
        }
    }

    let env_map = parse_env_file(&watchdog_env_path());
    let token = env_map
        .get("TELEGRAM_BOT_TOKEN")
        .map(|s| s.trim())
        .unwrap_or("");
    let telegram_configured = !token.is_empty() && token != "ISI_TOKEN_BOT_TELEGRAM_ANDA";
    let chat_id_raw = env_map
        .get("TELEGRAM_CHAT_ID")
        .map(|s| s.trim())
        .unwrap_or("");
    let telegram_chat_id = if chat_id_raw == "ISI_NUMERIC_CHAT_ID_ANDA" {
        String::new()
    } else {
        chat_id_raw.to_string()
    };

    PowerConfigResponse {
        resume_pct,
        pause_pct,
        max_temp_c,
        telegram_configured,
        telegram_chat_id,
    }
}

pub fn save_power_config(req: &PowerConfigRequest) -> Result<PowerConfigResponse, DriverError> {
    if !(20..=70).contains(&req.resume_pct) {
        return Err(DriverError::Validation(
            "resume_pct harus berada di antara 20 dan 70.".to_string(),
        ));
    }
    if !(40..=85).contains(&req.pause_pct) {
        return Err(DriverError::Validation(
            "pause_pct harus berada di antara 40 dan 85.".to_string(),
        ));
    }
    if req.resume_pct >= req.pause_pct {
        return Err(DriverError::Validation(
            "resume_pct harus lebih kecil dari pause_pct.".to_string(),
        ));
    }
    if !(35..=50).contains(&req.max_temp_c) {
        return Err(DriverError::Validation(
            "max_temp_c harus berada di antara 35 dan 50.".to_string(),
        ));
    }

    let cfg_dir = config_dir();
    fs::create_dir_all(&cfg_dir)
        .map_err(|e| DriverError::Execution(format!("Gagal membuat ~/.config: {e}")))?;

    let guard_json = serde_json::json!({
        "resume_pct": req.resume_pct,
        "pause_pct": req.pause_pct,
        "max_temp_c": req.max_temp_c,
    });
    fs::write(
        power_guard_path(),
        serde_json::to_string_pretty(&guard_json).unwrap() + "\n",
    )
    .map_err(|e| DriverError::Execution(format!("Gagal menyimpan power guard: {e}")))?;

    let env_path = watchdog_env_path();
    let existing = parse_env_file(&env_path);
    let mut final_token = existing
        .get("TELEGRAM_BOT_TOKEN")
        .cloned()
        .unwrap_or_default();
    let mut final_chat = existing
        .get("TELEGRAM_CHAT_ID")
        .cloned()
        .unwrap_or_default();

    if let Some(ref t) = req.telegram_bot_token {
        let trimmed = t.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().any(|c| matches!(c, '\n' | '\r' | '\0')) {
                return Err(DriverError::Validation(
                    "telegram_bot_token mengandung karakter tidak valid.".to_string(),
                ));
            }
            final_token = trimmed.to_string();
        }
    }
    if let Some(ref c) = req.telegram_chat_id {
        let trimmed = c.trim();
        if trimmed.chars().any(|ch| matches!(ch, '\n' | '\r' | '\0')) {
            return Err(DriverError::Validation(
                "telegram_chat_id mengandung karakter tidak valid.".to_string(),
            ));
        }
        if !trimmed.is_empty()
            && !trimmed
                .trim_start_matches('-')
                .chars()
                .all(|ch| ch.is_ascii_digit())
        {
            return Err(DriverError::Validation(
                "telegram_chat_id harus berupa angka (boleh diawali tanda minus untuk grup)."
                    .to_string(),
            ));
        }
        final_chat = trimmed.to_string();
    }

    if req.telegram_bot_token.is_some() || req.telegram_chat_id.is_some() || env_path.exists() {
        let env_body = format!(
            "# Managed by POCO Panel — chmod 600\nTELEGRAM_BOT_TOKEN={}\nTELEGRAM_CHAT_ID={}\nMAX_TEMP_C={}\n",
            shell_single_quote(&final_token),
            shell_single_quote(&final_chat),
            req.max_temp_c
        );
        fs::write(&env_path, env_body)
            .map_err(|e| DriverError::Execution(format!("Gagal menyimpan watchdog env: {e}")))?;
        let _ = fs::set_permissions(&env_path, fs::Permissions::from_mode(0o600));
    }

    Ok(load_power_config())
}

pub fn load_links() -> LinksConfig {
    let mut cfg = LinksConfig::default();
    if let Ok(raw) = fs::read_to_string(links_config_path()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(s) = v.get("tailnet_host").and_then(|x| x.as_str()) {
                if validate_tailnet_host(s).is_ok() {
                    cfg.tailnet_host = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("hermes_webui").and_then(|x| x.as_str()) {
                if validate_http_url(s, "hermes_webui").is_ok() {
                    cfg.hermes_webui = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("nine_router").and_then(|x| x.as_str()) {
                if validate_http_url(s, "nine_router").is_ok() {
                    cfg.nine_router = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("uptime_kuma").and_then(|x| x.as_str()) {
                if validate_http_url(s, "uptime_kuma").is_ok() {
                    cfg.uptime_kuma = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("n8n").and_then(|x| x.as_str()) {
                if validate_http_url(s, "n8n").is_ok() {
                    cfg.n8n = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("adguard").and_then(|x| x.as_str()) {
                if validate_http_url(s, "adguard").is_ok() {
                    cfg.adguard = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("vaultwarden").and_then(|x| x.as_str()) {
                if validate_http_url(s, "vaultwarden").is_ok() {
                    cfg.vaultwarden = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("stirling_pdf").and_then(|x| x.as_str()) {
                if validate_http_url(s, "stirling_pdf").is_ok() {
                    cfg.stirling_pdf = s.trim().to_string();
                }
            }
        }
    }
    cfg
}

pub fn save_links(req: &LinksRequest) -> Result<LinksConfig, DriverError> {
    let mut cfg = load_links();
    if let Some(ref host) = req.tailnet_host {
        if !host.trim().is_empty() {
            cfg.tailnet_host = validate_tailnet_host(host).map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.hermes_webui {
        if !u.trim().is_empty() {
            cfg.hermes_webui =
                validate_http_url(u, "hermes_webui").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.nine_router {
        if !u.trim().is_empty() {
            cfg.nine_router =
                validate_http_url(u, "nine_router").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.uptime_kuma {
        if !u.trim().is_empty() {
            cfg.uptime_kuma =
                validate_http_url(u, "uptime_kuma").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.n8n {
        if !u.trim().is_empty() {
            cfg.n8n = validate_http_url(u, "n8n").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.adguard {
        if !u.trim().is_empty() {
            cfg.adguard = validate_http_url(u, "adguard").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.vaultwarden {
        if !u.trim().is_empty() {
            cfg.vaultwarden =
                validate_http_url(u, "vaultwarden").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.stirling_pdf {
        if !u.trim().is_empty() {
            cfg.stirling_pdf =
                validate_http_url(u, "stirling_pdf").map_err(DriverError::Validation)?;
        }
    }

    fs::create_dir_all(config_dir())
        .map_err(|e| DriverError::Execution(format!("Gagal membuat ~/.config: {e}")))?;
    fs::write(
        links_config_path(),
        serde_json::to_string_pretty(&cfg).unwrap() + "\n",
    )
    .map_err(|e| DriverError::Execution(format!("Gagal menyimpan links: {e}")))?;

    Ok(cfg)
}

pub fn configured_panel_repo() -> String {
    if let Ok(raw) = std::env::var("POCO_PANEL_REPO") {
        let trimmed = raw.trim();
        if !trimmed.is_empty()
            && trimmed.contains('/')
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
        {
            return trimmed.to_string();
        }
    }
    "Zakkkk223/poco-f4-homeserver".to_string()
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let cleaned = raw.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = cleaned.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

fn count_files_recursive(dir: &Path, depth: usize) -> usize {
    if depth > 8 {
        return 0;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0usize;
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_file() {
            count += 1;
        } else if ft.is_dir() {
            count += count_files_recursive(&entry.path(), depth + 1);
        }
    }
    count
}

// ---------------------------------------------------------------------------
// Driver Trait & Implementations
// ---------------------------------------------------------------------------

pub trait SystemDriver: Send + Sync {
    fn mode(&self) -> &'static str;
    fn get_overview(&self) -> OverviewResponse;
    fn set_bypass(&self, enabled: bool) -> Result<BatteryInfo, DriverError>;
    fn set_fast_charge(&self, enabled: bool) -> Result<BatteryInfo, DriverError>;
    fn set_profile(&self, profile: i32) -> Result<BatteryInfo, DriverError>;
    fn get_services(&self) -> ServicesResponse;
    fn control_systemd(&self, name: &str, action: &str) -> Result<SystemdServiceInfo, DriverError>;
    fn control_docker(&self, name: &str, action: &str) -> Result<DockerContainerInfo, DriverError>;
    fn get_logs(&self, source: &str, lines: usize) -> Result<LogsResponse, DriverError>;
    fn get_backups(&self) -> BackupsResponse;
    fn run_action(&self, action: &str) -> Result<ActionResponse, DriverError>;
    fn get_hosting_status(&self) -> HostingStatusResponse;
    fn save_caddyfile(&self, content: &str) -> Result<HostingActionResponse, DriverError>;
    fn reload_caddy(&self) -> Result<HostingActionResponse, DriverError>;
    fn toggle_hosting(&self, enabled: bool) -> Result<HostingToggleResponse, DriverError>;
    fn check_update(&self) -> UpdateCheckResponse;
    fn apply_update(&self) -> Result<UpdateApplyResponse, DriverError>;
}

// ---------------------------------------------------------------------------
// DemoSystemDriver — Realistic POCO F4 (munch) Mutable Telemetry for Testing
// ---------------------------------------------------------------------------

struct DemoState {
    started_at: Instant,
    bypass_charging: bool,
    fast_charge: bool,
    ki_profile: i32,
    battery_capacity: i32,
    battery_temp_c: f64,
    systemd_state: HashMap<String, (bool, f64)>,
    docker_state: Vec<DockerContainerInfo>,
    backups: Vec<BackupEntry>,
    logs: HashMap<String, Vec<String>>,
    caddy_running: bool,
    caddy_status: String,
    cloudflared_running: bool,
    cloudflared_status: String,
    tunnel_configured: bool,
    caddyfile: String,
    sites: Vec<HostingSiteInfo>,
}

pub struct DemoSystemDriver {
    state: Mutex<DemoState>,
}

impl Default for DemoSystemDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl DemoSystemDriver {
    pub fn new() -> Self {
        let mut systemd_state = HashMap::new();
        systemd_state.insert("hermes-webui".to_string(), (true, 312.4));
        systemd_state.insert("hermes-gateway".to_string(), (true, 148.2));
        systemd_state.insert("docker".to_string(), (true, 96.5));
        systemd_state.insert("tailscaled".to_string(), (true, 41.8));
        systemd_state.insert("ssh".to_string(), (true, 8.4));
        systemd_state.insert("cron".to_string(), (true, 4.1));

        let docker_state = vec![
            DockerContainerInfo {
                name: "9router".to_string(),
                image: "decolua/9router:latest".to_string(),
                status: "Up 4 days (healthy)".to_string(),
                state: "running".to_string(),
                ports: "127.0.0.1:20128->20128/tcp, 127.0.0.1:1455->1455/tcp".to_string(),
            },
            DockerContainerInfo {
                name: "uptime-kuma".to_string(),
                image: "louislam/uptime-kuma:1".to_string(),
                status: "Up 4 days".to_string(),
                state: "running".to_string(),
                ports: "127.0.0.1:3001->3001/tcp".to_string(),
            },
        ];

        let backups = vec![
            BackupEntry {
                filename: "poco-homeserver-20261223-030001.tar.gz".to_string(),
                size_bytes: 18_420_736,
                modified_iso: "2026-12-23T03:00:05Z".to_string(),
            },
            BackupEntry {
                filename: "poco-homeserver-20261222-030002.tar.gz".to_string(),
                size_bytes: 17_910_200,
                modified_iso: "2026-12-22T03:00:04Z".to_string(),
            },
            BackupEntry {
                filename: "poco-homeserver-20261221-030001.tar.gz".to_string(),
                size_bytes: 17_302_512,
                modified_iso: "2026-12-21T03:00:03Z".to_string(),
            },
        ];

        let mut logs = HashMap::new();
        logs.insert(
            "hermes-webui".to_string(),
            vec![
                "2026-12-23 11:40:01 [INFO] Hermes WebUI listening on 127.0.0.1:8787".to_string(),
                "2026-12-23 11:44:12 [INFO] Loaded 14 saved sessions from ~/.hermes/sessions"
                    .to_string(),
                "2026-12-23 11:51:04 [INFO] Connected upstream OpenAI-compatible gateway: http://127.0.0.1:20128/v1".to_string(),
            ],
        );
        logs.insert(
            "hermes-gateway".to_string(),
            vec![
                "2026-12-23 11:30:00 [INFO] Hermes Gateway active (systemd)".to_string(),
                "2026-12-23 11:45:00 [INFO] Cron scheduler tick OK (0 pending jobs)".to_string(),
            ],
        );
        logs.insert(
            "9router".to_string(),
            vec![
                "2026-12-23 11:42:10 [INFO] 9Router ready on 0.0.0.0:20128 (SQLite WAL mode)"
                    .to_string(),
                "2026-12-23 11:50:19 [INFO] POST /v1/chat/completions combo=hermes-auto 200 OK (RTK saved 31% tokens)".to_string(),
            ],
        );
        logs.insert(
            "uptime-kuma".to_string(),
            vec![
                "2026-12-23 11:50:00 [INFO] Monitor [9Router] UP (12ms)".to_string(),
                "2026-12-23 11:50:01 [INFO] Monitor [Hermes WebUI] UP (9ms)".to_string(),
            ],
        );
        logs.insert(
            "caddy".to_string(),
            vec![
                "2026-12-23 11:40:02 [INFO] Caddy v2 serving :80 behind Cloudflare Tunnel"
                    .to_string(),
            ],
        );
        logs.insert(
            "cloudflared".to_string(),
            vec![
                "2026-12-23 11:40:03 [INFO] Registered tunnel connection connIndex=0 location=sin01"
                    .to_string(),
            ],
        );
        logs.insert(
            "n8n".to_string(),
            vec![
                "2026-12-23 11:38:10 [INFO] n8n ready on 0.0.0.0:5678 (SQLite mode)".to_string(),
                "2026-12-23 11:48:02 [INFO] Executed workflow 'Daily Hermes Digest' in 412ms"
                    .to_string(),
            ],
        );
        logs.insert(
            "adguardhome".to_string(),
            vec![
                "2026-12-23 11:35:00 [INFO] AdGuard Home web UI listening on 127.0.0.1:3000"
                    .to_string(),
                "2026-12-23 11:49:15 [INFO] DNS queries blocked today: 1,842 (23.4%)".to_string(),
            ],
        );
        logs.insert(
            "vaultwarden".to_string(),
            vec![
                "2026-12-23 11:36:12 [INFO] Rocket has launched from http://0.0.0.0:80 (mapped 127.0.0.1:8222)".to_string(),
                "2026-12-23 11:47:41 [INFO] Sync vault completed for user@tailnet (200 OK)"
                    .to_string(),
            ],
        );
        logs.insert(
            "stirling-pdf".to_string(),
            vec![
                "2026-12-23 11:37:05 [INFO] Stirling-PDF started on port 8080 (mapped 127.0.0.1:8085)"
                    .to_string(),
                "2026-12-23 11:46:19 [INFO] PDF merge job completed (3 files -> 1.4MB)".to_string(),
            ],
        );
        logs.insert(
            "backup".to_string(),
            vec![
                "[2026-12-23 03:00:01] Memulai backup POCO F4 Home Server...".to_string(),
                " - Database SQLite 9Router berhasil di-snapshot.".to_string(),
                " - Data ~/.hermes berhasil disalin.".to_string(),
                " - Arsip dibuat: poco-homeserver-20261223-030001.tar.gz (17.6M)".to_string(),
                " - Upload rclone ke 'gdrive:poco-f4-backups' selesai.".to_string(),
            ],
        );
        logs.insert(
            "docker-maintenance".to_string(),
            vec![
                "[2026-12-20 04:00:01] Membersihkan image dan cache Docker yang tidak terpakai..."
                    .to_string(),
                "Total reclaimed space: 412.5MB".to_string(),
            ],
        );
        logs.insert(
            "poco-panel".to_string(),
            vec![
                "2026-12-23 11:55:00 [INFO] POCO Panel (Rust/Axum) running on 127.0.0.1:7777 (mode=demo)".to_string(),
            ],
        );

        let default_caddyfile = concat!(
            "# Caddyfile — Reverse Proxy POCO F4 Home Server (di belakang Cloudflare Tunnel)\n",
            "# JANGAN proxy port admin privat (7777, 8787, 20128, 3001, 5678, 8222, 3000)!\n",
            "\n",
            "{\n",
            "\tauto_https off\n",
            "}\n",
            "\n",
            ":80 {\n",
            "\tencode zstd gzip\n",
            "\troot * /srv/sites/default\n",
            "\tfile_server\n",
            "\n",
            "\theader {\n",
            "\t\tX-Content-Type-Options \"nosniff\"\n",
            "\t\tX-Frame-Options \"SAMEORIGIN\"\n",
            "\t\tReferrer-Policy \"strict-origin-when-cross-origin\"\n",
            "\t}\n",
            "}\n",
        )
        .to_string();

        let sites = vec![
            HostingSiteInfo {
                name: "default".to_string(),
                files_count: 3,
            },
            HostingSiteInfo {
                name: "portfolio".to_string(),
                files_count: 8,
            },
        ];

        Self {
            state: Mutex::new(DemoState {
                started_at: Instant::now(),
                bypass_charging: true,
                fast_charge: false,
                ki_profile: 1,
                battery_capacity: 52,
                battery_temp_c: 32.4,
                systemd_state,
                docker_state,
                backups,
                logs,
                caddy_running: true,
                caddy_status: "Up 4 days".to_string(),
                cloudflared_running: true,
                cloudflared_status: "Up 4 days".to_string(),
                tunnel_configured: true,
                caddyfile: default_caddyfile,
                sites,
            }),
        }
    }

    fn build_battery(st: &DemoState) -> BatteryInfo {
        let status = if st.bypass_charging {
            "Not charging".to_string()
        } else {
            "Charging".to_string()
        };
        let current_ma = if st.bypass_charging {
            0
        } else if st.fast_charge {
            2400
        } else {
            850
        };
        BatteryInfo {
            capacity: st.battery_capacity,
            status,
            temp_c: (st.battery_temp_c * 10.0).round() / 10.0,
            voltage_mv: 3920,
            current_ma,
            bypass_charging: st.bypass_charging,
            fast_charge: st.fast_charge,
            ki_profile: st.ki_profile,
        }
    }
}

impl SystemDriver for DemoSystemDriver {
    fn mode(&self) -> &'static str {
        "demo"
    }

    fn get_overview(&self) -> OverviewResponse {
        let st = self.state.lock().unwrap();
        let elapsed = st.started_at.elapsed().as_secs();
        let base_cpu = match st.ki_profile {
            0 => 5.4,
            2 => 14.8,
            _ => 8.6,
        };
        let jitter = ((elapsed % 7) as f64) * 0.4;
        let cpu_percent = ((base_cpu + jitter) * 10.0).round() / 10.0;

        OverviewResponse {
            mode: "demo".to_string(),
            hostname: "poco-server".to_string(),
            uptime_seconds: 382_440 + elapsed,
            kernel: "4.19.325-Ki-Kernel-munch".to_string(),
            cpu_percent,
            load_avg: [0.42, 0.36, 0.31],
            ram: RamInfo {
                used_mb: 2340,
                total_mb: 7680,
                percent: 30.5,
            },
            zram: ZramInfo {
                used_mb: 384,
                total_mb: 3072,
                percent: 12.5,
                algo: "zstd".to_string(),
            },
            disk: DiskInfo {
                used_gb: 28.4,
                total_gb: 226.5,
                percent: 12.5,
            },
            network: NetworkInfo {
                rx_mb: 1428.6 + (elapsed as f64) * 0.05,
                tx_mb: 612.3 + (elapsed as f64) * 0.02,
                tailscale_ip: "100.88.42.14".to_string(),
                wifi_ip: "192.168.1.50".to_string(),
            },
            battery: Self::build_battery(&st),
            links: load_links(),
        }
    }

    fn set_bypass(&self, enabled: bool) -> Result<BatteryInfo, DriverError> {
        let mut st = self.state.lock().unwrap();
        st.bypass_charging = enabled;
        st.battery_temp_c = if enabled { 32.4 } else { 35.1 };
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] Hardware Bypass Charging diatur ke {}",
            now_iso(),
            if enabled { "ON (1)" } else { "OFF (0)" }
        ));
        Ok(Self::build_battery(&st))
    }

    fn set_fast_charge(&self, enabled: bool) -> Result<BatteryInfo, DriverError> {
        let mut st = self.state.lock().unwrap();
        st.fast_charge = enabled;
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] Fast Charge diatur ke {}",
            now_iso(),
            if enabled { "ON (1)" } else { "OFF (0)" }
        ));
        Ok(Self::build_battery(&st))
    }

    fn set_profile(&self, profile: i32) -> Result<BatteryInfo, DriverError> {
        if !matches!(profile, 0 | 1 | 2) {
            return Err(DriverError::Validation(
                "Profil Ki-Kernel harus 0, 1, atau 2.".to_string(),
            ));
        }
        let mut st = self.state.lock().unwrap();
        st.ki_profile = profile;
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] Ki-Profile diubah ke {}",
            now_iso(),
            profile
        ));
        Ok(Self::build_battery(&st))
    }

    fn get_services(&self) -> ServicesResponse {
        let st = self.state.lock().unwrap();
        let systemd = SYSTEMD_UNITS
            .iter()
            .map(|meta| {
                let (active, mem) = st
                    .systemd_state
                    .get(meta.name)
                    .copied()
                    .unwrap_or((false, 0.0));
                SystemdServiceInfo {
                    name: meta.name.to_string(),
                    label: meta.label.to_string(),
                    active,
                    status: if active {
                        "active".to_string()
                    } else {
                        "inactive".to_string()
                    },
                    memory_mb: if active { mem } else { 0.0 },
                    description: meta.description.to_string(),
                }
            })
            .collect();

        ServicesResponse {
            mode: "demo".to_string(),
            systemd,
            docker: st.docker_state.clone(),
        }
    }

    fn control_systemd(&self, name: &str, action: &str) -> Result<SystemdServiceInfo, DriverError> {
        if !is_allowed_systemd_unit(name) {
            return Err(DriverError::Forbidden(format!(
                "Unit systemd '{name}' tidak termasuk dalam daftar yang diizinkan."
            )));
        }
        if !is_allowed_service_action(action) {
            return Err(DriverError::Validation(format!(
                "Aksi '{action}' tidak valid."
            )));
        }
        let mut st = self.state.lock().unwrap();
        let entry = st.systemd_state.entry(name.to_string()).or_insert((true, 64.0));
        match action {
            "start" | "restart" => {
                entry.0 = true;
                if entry.1 <= 0.0 {
                    entry.1 = 48.0;
                }
            }
            "stop" => {
                entry.0 = false;
            }
            _ => {}
        }
        let (active, mem) = *entry;
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] systemd '{}' -> {} (status={})",
            now_iso(),
            name,
            action,
            if active { "active" } else { "inactive" }
        ));

        let meta = SYSTEMD_UNITS.iter().find(|u| u.name == name).unwrap();
        Ok(SystemdServiceInfo {
            name: meta.name.to_string(),
            label: meta.label.to_string(),
            active,
            status: if active {
                "active".to_string()
            } else {
                "inactive".to_string()
            },
            memory_mb: if active { mem } else { 0.0 },
            description: meta.description.to_string(),
        })
    }

    fn control_docker(&self, name: &str, action: &str) -> Result<DockerContainerInfo, DriverError> {
        validate_docker_name(name).map_err(DriverError::Validation)?;
        if !is_allowed_service_action(action) {
            return Err(DriverError::Validation(format!(
                "Aksi '{action}' tidak valid."
            )));
        }
        let mut st = self.state.lock().unwrap();
        let Some(c) = st.docker_state.iter_mut().find(|c| c.name == name) else {
            return Err(DriverError::NotFound(format!(
                "Container Docker '{name}' tidak ditemukan."
            )));
        };
        match action {
            "start" => {
                c.state = "running".to_string();
                c.status = "Up Less than a second".to_string();
            }
            "restart" => {
                c.state = "running".to_string();
                c.status = "Up 1 second (restarted)".to_string();
            }
            "stop" => {
                c.state = "exited".to_string();
                c.status = "Exited (0) Just now".to_string();
            }
            _ => {}
        }
        let updated = c.clone();
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] docker '{}' -> {} (state={})",
            now_iso(),
            name,
            action,
            updated.state
        ));
        Ok(updated)
    }

    fn get_logs(&self, source: &str, lines: usize) -> Result<LogsResponse, DriverError> {
        if !is_allowed_log_source(source) {
            return Err(DriverError::Validation(format!(
                "Sumber log '{source}' tidak valid."
            )));
        }
        let st = self.state.lock().unwrap();
        let all = st.logs.get(source).cloned().unwrap_or_default();
        let start = all.len().saturating_sub(lines);
        Ok(LogsResponse {
            source: source.to_string(),
            lines: all[start..].to_vec(),
        })
    }

    fn get_backups(&self) -> BackupsResponse {
        let st = self.state.lock().unwrap();
        BackupsResponse {
            backups: st.backups.clone(),
            rclone_configured: true,
            rclone_remote: "gdrive:poco-f4-backups".to_string(),
        }
    }

    fn run_action(&self, action: &str) -> Result<ActionResponse, DriverError> {
        if !is_allowed_action(action) {
            return Err(DriverError::Validation(format!(
                "Aksi '{action}' tidak dikenal."
            )));
        }
        let ts = now_iso();
        let mut st = self.state.lock().unwrap();
        let output = match action {
            "backup-now" => {
                let fname = format!(
                    "poco-homeserver-{}.tar.gz",
                    Utc::now().format("%Y%m%d-%H%M%S")
                );
                st.backups.insert(
                    0,
                    BackupEntry {
                        filename: fname.clone(),
                        size_bytes: 18_712_040,
                        modified_iso: ts.clone(),
                    },
                );
                format!(
                    "[DEMO] Memulai backup...\n - Snapshot SQLite 9Router OK\n - Arsip ~/.hermes OK\n - File dibuat: {fname} (17.8M)\n - Sync rclone OK"
                )
            }
            "docker-prune" => {
                "[DEMO] docker image prune -f & builder prune selesai.\nTotal reclaimed space: 184.2MB"
                    .to_string()
            }
            "update-stack" => {
                "[DEMO] docker compose pull && docker compose up -d selesai.\nContainer 9router & uptime-kuma sudah versi terbaru."
                    .to_string()
            }
            "hermes-doctor" => {
                "[DEMO] hermes doctor\n[PASS] Python runtime\n[PASS] Custom endpoint http://127.0.0.1:20128/v1 reachable\n[PASS] Gateway service active\nAll checks passed."
                    .to_string()
            }
            "hermes-update" => {
                "[DEMO] hermes update\nHermes Agent sudah pada versi terbaru."
                    .to_string()
            }
            "reboot" => {
                "[DEMO] Perintah reboot disimulasikan (mode demo tidak benar-benar me-reboot host)."
                    .to_string()
            }
            _ => unreachable!(),
        };
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{ts} [INFO] Aksi '{action}' selesai dijalankan (mode demo)"
        ));
        Ok(ActionResponse {
            ok: true,
            action: action.to_string(),
            output,
            timestamp: ts,
        })
    }

    fn get_hosting_status(&self) -> HostingStatusResponse {
        let st = self.state.lock().unwrap();
        HostingStatusResponse {
            mode: "demo".to_string(),
            caddy: HostingContainerStatus {
                running: st.caddy_running,
                status: st.caddy_status.clone(),
            },
            cloudflared: HostingContainerStatus {
                running: st.cloudflared_running,
                status: st.cloudflared_status.clone(),
            },
            tunnel_configured: st.tunnel_configured,
            caddyfile: st.caddyfile.clone(),
            caddyfile_path: "/home/server/stacks/homeserver/caddy/Caddyfile".to_string(),
            sites: st.sites.clone(),
        }
    }

    fn save_caddyfile(&self, content: &str) -> Result<HostingActionResponse, DriverError> {
        validate_caddyfile_content(content).map_err(DriverError::Validation)?;
        let mut st = self.state.lock().unwrap();
        st.caddyfile = content.to_string();
        st.logs.entry("caddy".to_string()).or_default().push(format!(
            "{} [INFO] Caddyfile diperbarui & konfigurasi di-reload (mode demo)",
            now_iso()
        ));
        Ok(HostingActionResponse {
            ok: true,
            output: "[DEMO] Caddyfile disimpan (backup Caddyfile.bak), validasi OK, dan Caddy berhasil di-reload."
                .to_string(),
        })
    }

    fn reload_caddy(&self) -> Result<HostingActionResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        if !st.caddy_running {
            return Ok(HostingActionResponse {
                ok: false,
                output: "[DEMO] Container caddy sedang berhenti. Aktifkan Hosting terlebih dahulu."
                    .to_string(),
            });
        }
        st.logs.entry("caddy".to_string()).or_default().push(format!(
            "{} [INFO] Caddy configuration reloaded cleanly (mode demo)",
            now_iso()
        ));
        Ok(HostingActionResponse {
            ok: true,
            output: "[DEMO] Caddy berhasil di-reload tanpa downtime.".to_string(),
        })
    }

    fn toggle_hosting(&self, enabled: bool) -> Result<HostingToggleResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        st.caddy_running = enabled;
        st.cloudflared_running = enabled;
        if enabled {
            st.caddy_status = "Up Less than a second".to_string();
            st.cloudflared_status = "Up Less than a second".to_string();
        } else {
            st.caddy_status = "Exited (0) Just now".to_string();
            st.cloudflared_status = "Exited (0) Just now".to_string();
        }
        let action_label = if enabled { "diaktifkan" } else { "dihentikan" };
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] Hosting profile (caddy + cloudflared) {} (mode demo)",
            now_iso(),
            action_label
        ));
        let status = HostingStatusResponse {
            mode: "demo".to_string(),
            caddy: HostingContainerStatus {
                running: st.caddy_running,
                status: st.caddy_status.clone(),
            },
            cloudflared: HostingContainerStatus {
                running: st.cloudflared_running,
                status: st.cloudflared_status.clone(),
            },
            tunnel_configured: st.tunnel_configured,
            caddyfile: st.caddyfile.clone(),
            caddyfile_path: "/home/server/stacks/homeserver/caddy/Caddyfile".to_string(),
            sites: st.sites.clone(),
        };
        Ok(HostingToggleResponse {
            ok: true,
            output: format!("[DEMO] Stack Hosting (Caddy & Cloudflare Tunnel) berhasil {action_label}."),
            status,
        })
    }

    fn check_update(&self) -> UpdateCheckResponse {
        let repo = configured_panel_repo();
        UpdateCheckResponse {
            current_version: APP_VERSION.to_string(),
            latest_version: APP_VERSION.to_string(),
            update_available: false,
            repo: repo.clone(),
            arch: "aarch64".to_string(),
            release_url: format!("https://github.com/{repo}/releases"),
            notes: "Mode demo: POCO Panel sudah menggunakan versi terbaru.".to_string(),
        }
    }

    fn apply_update(&self) -> Result<UpdateApplyResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] Simulasi auto-update POCO Panel selesai (mode demo)",
            now_iso()
        ));
        Ok(UpdateApplyResponse {
            ok: true,
            output: format!(
                "[DEMO] Simulasi auto-update POCO Panel v{APP_VERSION} selesai. Binary tidak diganti pada mode demo."
            ),
            restarting: false,
        })
    }
}

// ---------------------------------------------------------------------------
// LiveSystemDriver — Real POCO F4 (Ki-Kernel + Droidspaces Ubuntu 24.04)
// ---------------------------------------------------------------------------

pub struct LiveSystemDriver {
    sys: Mutex<System>,
}

impl Default for LiveSystemDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveSystemDriver {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        Self {
            sys: Mutex::new(sys),
        }
    }

    fn run_cmd(program: &str, args: &[&str], timeout_secs: u64) -> Result<(i32, String, String), DriverError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| DriverError::Execution(format!("Gagal menjalankan '{program}': {e}")))?;

        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => {
                    let out = child
                        .wait_with_output()
                        .map_err(|e| DriverError::Execution(format!("Gagal membaca output '{program}': {e}")))?;
                    let code = out.status.code().unwrap_or(-1);
                    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                    return Ok((code, stdout, stderr));
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(DriverError::Execution(format!(
                            "Perintah '{program}' melebihi batas waktu ({timeout_secs}s)."
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                Err(e) => {
                    return Err(DriverError::Execution(format!(
                        "Error menunggu proses '{program}': {e}"
                    )));
                }
            }
        }
    }

    fn read_proc_int(path: &str, default_val: i32) -> i32 {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(v) = raw.trim().parse::<i32>() {
                return v;
            }
        }
        if let Ok((0, out, _)) = Self::run_cmd("sudo", &["-n", "cat", path], 3) {
            if let Ok(v) = out.trim().parse::<i32>() {
                return v;
            }
        }
        default_val
    }

    fn write_proc_int(path: &str, value: i32) -> Result<(), DriverError> {
        let payload = format!("{value}\n");
        if fs::write(path, &payload).is_ok() {
            return Ok(());
        }
        let mut child = Command::new("sudo")
            .args(["-n", "tee", path])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| DriverError::Execution(format!("Gagal menulis {path}: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(payload.as_bytes());
        }
        let out = child
            .wait_with_output()
            .map_err(|e| DriverError::Execution(format!("Gagal menyelesaikan tulis {path}: {e}")))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(DriverError::Execution(format!(
                "Tidak dapat menulis ke {path}: {err}"
            )));
        }
        Ok(())
    }

    fn read_battery(&self) -> BatteryInfo {
        let bat = Path::new("/sys/class/power_supply/battery");
        let read_i32 = |file: &str, def: i32| -> i32 {
            fs::read_to_string(bat.join(file))
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(def)
        };
        let capacity = read_i32("capacity", 50);
        let status = fs::read_to_string(bat.join("status"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "Unknown".to_string());
        let temp_raw = read_i32("temp", 320);
        let temp_c = ((temp_raw as f64) / 10.0 * 10.0).round() / 10.0;
        let voltage_raw = read_i32("voltage_now", 3_900_000);
        let voltage_mv = if voltage_raw > 100_000 {
            voltage_raw / 1000
        } else {
            voltage_raw
        };
        let current_raw = read_i32("current_now", 0);
        let current_ma = if current_raw.abs() > 10_000 {
            current_raw / 1000
        } else {
            current_raw
        };
        let bypass_charging = Self::read_proc_int("/proc/bypass_charging", 0) == 1;
        let fast_charge = Self::read_proc_int("/proc/fast_charge", 0) == 1;
        let ki_profile = Self::read_proc_int("/proc/ki_profile", 1).clamp(0, 2);

        BatteryInfo {
            capacity,
            status,
            temp_c,
            voltage_mv,
            current_ma,
            bypass_charging,
            fast_charge,
            ki_profile,
        }
    }

    fn read_zram(swap_used_mb: u64, swap_total_mb: u64) -> ZramInfo {
        let mut algo = "zstd".to_string();
        if let Ok(raw) = fs::read_to_string("/sys/block/zram0/comp_algorithm") {
            if let Some(active) = raw
                .split_whitespace()
                .find(|t| t.starts_with('[') && t.ends_with(']'))
            {
                algo = active.trim_matches(|c| c == '[' || c == ']').to_string();
            }
        }
        let mut total_mb = swap_total_mb;
        let mut used_mb = swap_used_mb;
        if let Ok(ds) = fs::read_to_string("/sys/block/zram0/disksize") {
            if let Ok(bytes) = ds.trim().parse::<u64>() {
                if bytes > 0 {
                    total_mb = bytes / (1024 * 1024);
                }
            }
        }
        if let Ok(mm) = fs::read_to_string("/sys/block/zram0/mm_stat") {
            if let Some(orig) = mm.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                used_mb = orig / (1024 * 1024);
            }
        }
        let percent = if total_mb > 0 {
            ((used_mb as f64 / total_mb as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        ZramInfo {
            used_mb,
            total_mb,
            percent,
            algo,
        }
    }

    fn read_tailscale_ip() -> String {
        if let Ok((0, out, _)) = Self::run_cmd("tailscale", &["ip", "-4"], 3) {
            if let Some(first) = out.lines().next() {
                let ip = first.trim();
                if !ip.is_empty() {
                    return ip.to_string();
                }
            }
        }
        "-".to_string()
    }

    fn read_wifi_ip() -> String {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect("1.1.1.1:80").is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    return addr.ip().to_string();
                }
            }
        }
        "-".to_string()
    }

    fn read_systemd_unit(name: &str) -> SystemdServiceInfo {
        let meta = SYSTEMD_UNITS
            .iter()
            .find(|u| u.name == name)
            .expect("allowlisted unit");

        let status = Self::run_cmd("systemctl", &["is-active", name], 4)
            .map(|(_, out, _)| {
                let t = out.trim();
                if t.is_empty() {
                    "unknown".to_string()
                } else {
                    t.to_string()
                }
            })
            .unwrap_or_else(|_| "unknown".to_string());

        let active = status == "active";
        let mut memory_mb = 0.0;
        if active {
            if let Ok((0, out, _)) =
                Self::run_cmd("systemctl", &["show", name, "-p", "MemoryCurrent", "--value"], 4)
            {
                if let Ok(bytes) = out.trim().parse::<u64>() {
                    if bytes < u64::MAX / 2 {
                        memory_mb = ((bytes as f64 / (1024.0 * 1024.0)) * 10.0).round() / 10.0;
                    }
                }
            }
        }

        SystemdServiceInfo {
            name: meta.name.to_string(),
            label: meta.label.to_string(),
            active,
            status,
            memory_mb,
            description: meta.description.to_string(),
        }
    }

    fn read_docker_containers() -> Vec<DockerContainerInfo> {
        let fmt = "{{.Names}}\t{{.Image}}\t{{.Status}}\t{{.State}}\t{{.Ports}}";
        let Ok((0, out, _)) = Self::run_cmd("docker", &["ps", "-a", "--format", fmt], 6) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 4 {
                items.push(DockerContainerInfo {
                    name: parts[0].trim().to_string(),
                    image: parts[1].trim().to_string(),
                    status: parts[2].trim().to_string(),
                    state: parts[3].trim().to_ascii_lowercase(),
                    ports: parts.get(4).copied().unwrap_or("").trim().to_string(),
                });
            }
        }
        items
    }

    fn find_compose_dir() -> PathBuf {
        let candidates = [
            home_dir().join("stacks/homeserver"),
            home_dir().join("poco-f4-homeserver/ubuntu"),
        ];
        for c in &candidates {
            if c.join("docker-compose.yml").is_file() {
                return c.clone();
            }
        }
        candidates[0].clone()
    }
}

impl SystemDriver for LiveSystemDriver {
    fn mode(&self) -> &'static str {
        "live"
    }

    fn get_overview(&self) -> OverviewResponse {
        let mut sys = self.sys.lock().unwrap();
        sys.refresh_cpu_usage();
        sys.refresh_memory();

        let cpu_percent = (sys.global_cpu_usage() as f64 * 10.0).round() / 10.0;
        let load = System::load_average();
        let total_ram_mb = sys.total_memory() / (1024 * 1024);
        let used_ram_mb = sys.used_memory() / (1024 * 1024);
        let ram_pct = if total_ram_mb > 0 {
            ((used_ram_mb as f64 / total_ram_mb as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let swap_used_mb = sys.used_swap() / (1024 * 1024);
        let swap_total_mb = sys.total_swap() / (1024 * 1024);
        drop(sys);

        let disks = Disks::new_with_refreshed_list();
        let root_disk = disks
            .iter()
            .find(|d| d.mount_point() == Path::new("/"))
            .or_else(|| disks.iter().next());
        let (disk_used_gb, disk_total_gb, disk_pct) = if let Some(d) = root_disk {
            let total = d.total_space() as f64 / 1_073_741_824.0;
            let used = (d.total_space().saturating_sub(d.available_space())) as f64 / 1_073_741_824.0;
            let pct = if total > 0.0 {
                (used / total * 1000.0).round() / 10.0
            } else {
                0.0
            };
            ((used * 10.0).round() / 10.0, (total * 10.0).round() / 10.0, pct)
        } else {
            (0.0, 0.0, 0.0)
        };

        let networks = Networks::new_with_refreshed_list();
        let mut rx_bytes: u64 = 0;
        let mut tx_bytes: u64 = 0;
        for (iface, data) in &networks {
            if iface != "lo" {
                rx_bytes = rx_bytes.saturating_add(data.total_received());
                tx_bytes = tx_bytes.saturating_add(data.total_transmitted());
            }
        }

        let hostname = System::host_name().unwrap_or_else(|| "poco-server".to_string());
        let kernel = System::kernel_version().unwrap_or_else(|| "linux".to_string());

        OverviewResponse {
            mode: "live".to_string(),
            hostname,
            uptime_seconds: System::uptime(),
            kernel,
            cpu_percent,
            load_avg: [
                (load.one * 100.0).round() / 100.0,
                (load.five * 100.0).round() / 100.0,
                (load.fifteen * 100.0).round() / 100.0,
            ],
            ram: RamInfo {
                used_mb: used_ram_mb,
                total_mb: total_ram_mb,
                percent: ram_pct,
            },
            zram: Self::read_zram(swap_used_mb, swap_total_mb),
            disk: DiskInfo {
                used_gb: disk_used_gb,
                total_gb: disk_total_gb,
                percent: disk_pct,
            },
            network: NetworkInfo {
                rx_mb: ((rx_bytes as f64 / (1024.0 * 1024.0)) * 10.0).round() / 10.0,
                tx_mb: ((tx_bytes as f64 / (1024.0 * 1024.0)) * 10.0).round() / 10.0,
                tailscale_ip: Self::read_tailscale_ip(),
                wifi_ip: Self::read_wifi_ip(),
            },
            battery: self.read_battery(),
            links: load_links(),
        }
    }

    fn set_bypass(&self, enabled: bool) -> Result<BatteryInfo, DriverError> {
        Self::write_proc_int("/proc/bypass_charging", if enabled { 1 } else { 0 })?;
        Ok(self.read_battery())
    }

    fn set_fast_charge(&self, enabled: bool) -> Result<BatteryInfo, DriverError> {
        Self::write_proc_int("/proc/fast_charge", if enabled { 1 } else { 0 })?;
        Ok(self.read_battery())
    }

    fn set_profile(&self, profile: i32) -> Result<BatteryInfo, DriverError> {
        if !matches!(profile, 0 | 1 | 2) {
            return Err(DriverError::Validation(
                "Profil Ki-Kernel harus 0, 1, atau 2.".to_string(),
            ));
        }
        Self::write_proc_int("/proc/ki_profile", profile)?;
        Ok(self.read_battery())
    }

    fn get_services(&self) -> ServicesResponse {
        let systemd = SYSTEMD_UNITS
            .iter()
            .map(|u| Self::read_systemd_unit(u.name))
            .collect();
        let docker = Self::read_docker_containers();
        ServicesResponse {
            mode: "live".to_string(),
            systemd,
            docker,
        }
    }

    fn control_systemd(&self, name: &str, action: &str) -> Result<SystemdServiceInfo, DriverError> {
        if !is_allowed_systemd_unit(name) {
            return Err(DriverError::Forbidden(format!(
                "Unit systemd '{name}' tidak termasuk dalam daftar yang diizinkan."
            )));
        }
        if !is_allowed_service_action(action) {
            return Err(DriverError::Validation(format!(
                "Aksi '{action}' tidak valid."
            )));
        }
        let (code, _, stderr) = Self::run_cmd("sudo", &["-n", "systemctl", action, name], 20)?;
        if code != 0 {
            return Err(DriverError::Execution(format!(
                "Gagal menjalankan systemctl {action} {name}: {}",
                stderr.trim()
            )));
        }
        Ok(Self::read_systemd_unit(name))
    }

    fn control_docker(&self, name: &str, action: &str) -> Result<DockerContainerInfo, DriverError> {
        validate_docker_name(name).map_err(DriverError::Validation)?;
        if !is_allowed_service_action(action) {
            return Err(DriverError::Validation(format!(
                "Aksi '{action}' tidak valid."
            )));
        }
        let existing = Self::read_docker_containers();
        if !existing.iter().any(|c| c.name == name) {
            return Err(DriverError::NotFound(format!(
                "Container Docker '{name}' tidak ditemukan."
            )));
        }
        let (code, _, stderr) = Self::run_cmd("docker", &[action, name], 30)?;
        if code != 0 {
            return Err(DriverError::Execution(format!(
                "Gagal menjalankan docker {action} {name}: {}",
                stderr.trim()
            )));
        }
        Self::read_docker_containers()
            .into_iter()
            .find(|c| c.name == name)
            .ok_or_else(|| {
                DriverError::NotFound(format!("Container Docker '{name}' tidak ditemukan."))
            })
    }

    fn get_logs(&self, source: &str, lines: usize) -> Result<LogsResponse, DriverError> {
        if !is_allowed_log_source(source) {
            return Err(DriverError::Validation(format!(
                "Sumber log '{source}' tidak valid."
            )));
        }
        let n_str = lines.to_string();
        let collected = match source {
            "hermes-webui" | "hermes-gateway" | "poco-panel" => {
                match Self::run_cmd(
                    "journalctl",
                    &["-u", source, "-n", &n_str, "--no-pager"],
                    6,
                ) {
                    Ok((_, out, err)) => {
                        let combined = if out.trim().is_empty() { err } else { out };
                        combined.lines().map(|l| l.to_string()).collect()
                    }
                    Err(e) => vec![format!("Gagal membaca journalctl: {e}")],
                }
            }
            "9router" | "uptime-kuma" | "caddy" | "cloudflared" | "n8n" | "adguardhome"
            | "vaultwarden" | "stirling-pdf" => {
                match Self::run_cmd("docker", &["logs", "--tail", &n_str, source], 6) {
                    Ok((_, out, err)) => {
                        let mut v: Vec<String> = out.lines().map(|l| l.to_string()).collect();
                        v.extend(err.lines().map(|l| l.to_string()));
                        let start = v.len().saturating_sub(lines);
                        v[start..].to_vec()
                    }
                    Err(e) => vec![format!("Gagal membaca log Docker '{source}': {e}")],
                }
            }
            "backup" | "docker-maintenance" => {
                let filename = if source == "backup" {
                    "backup.log"
                } else {
                    "docker-maintenance.log"
                };
                let log_path = home_dir().join("logs").join(filename);
                match fs::read_to_string(&log_path) {
                    Ok(raw) => {
                        let all: Vec<String> = raw.lines().map(|l| l.to_string()).collect();
                        let start = all.len().saturating_sub(lines);
                        all[start..].to_vec()
                    }
                    Err(_) => vec![format!("File log belum tersedia: {}", log_path.display())],
                }
            }
            _ => Vec::new(),
        };

        Ok(LogsResponse {
            source: source.to_string(),
            lines: collected,
        })
    }

    fn get_backups(&self) -> BackupsResponse {
        let dir = home_dir().join("backups");
        let mut entries = Vec::new();
        if let Ok(rd) = fs::read_dir(&dir) {
            for item in rd.flatten() {
                let fname = item.file_name().to_string_lossy().to_string();
                if fname.starts_with("poco-homeserver-") && fname.ends_with(".tar.gz") {
                    if let Ok(meta) = item.metadata() {
                        let modified_iso = meta
                            .modified()
                            .ok()
                            .map(|t| {
                                let dt: DateTime<Utc> = t.into();
                                dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()
                            })
                            .unwrap_or_else(now_iso);
                        entries.push(BackupEntry {
                            filename: fname,
                            size_bytes: meta.len(),
                            modified_iso,
                        });
                    }
                }
            }
        }
        entries.sort_by(|a, b| b.modified_iso.cmp(&a.modified_iso));

        let rclone_remote = std::env::var("RCLONE_REMOTE")
            .unwrap_or_else(|_| "gdrive:poco-f4-backups".to_string());
        let remote_name = rclone_remote.split(':').next().unwrap_or("gdrive");
        let rclone_configured = Self::run_cmd("rclone", &["listremotes"], 4)
            .map(|(code, out, _)| {
                code == 0
                    && out
                        .lines()
                        .any(|l| l.trim() == format!("{remote_name}:"))
            })
            .unwrap_or(false);

        BackupsResponse {
            backups: entries,
            rclone_configured,
            rclone_remote,
        }
    }

    fn run_action(&self, action: &str) -> Result<ActionResponse, DriverError> {
        if !is_allowed_action(action) {
            return Err(DriverError::Validation(format!(
                "Aksi '{action}' tidak dikenal."
            )));
        }
        let ts = now_iso();
        let (ok, output) = match action {
            "backup-now" => {
                let script = home_dir().join("scripts/backup-homeserver.sh");
                let script_str = script.to_string_lossy().to_string();
                match Self::run_cmd("bash", &[&script_str], 120) {
                    Ok((code, out, err)) => (code == 0, format!("{out}{err}").trim().to_string()),
                    Err(e) => (false, e.to_string()),
                }
            }
            "docker-prune" => {
                let script = home_dir().join("scripts/docker-maintenance.sh");
                if script.is_file() {
                    let s = script.to_string_lossy().to_string();
                    match Self::run_cmd("bash", &[&s], 90) {
                        Ok((code, out, err)) => {
                            (code == 0, format!("{out}{err}").trim().to_string())
                        }
                        Err(e) => (false, e.to_string()),
                    }
                } else {
                    match Self::run_cmd("docker", &["image", "prune", "-f"], 60) {
                        Ok((code, out, err)) => {
                            (code == 0, format!("{out}{err}").trim().to_string())
                        }
                        Err(e) => (false, e.to_string()),
                    }
                }
            }
            "update-stack" => {
                let compose_dir = Self::find_compose_dir();
                let compose_file = compose_dir.join("docker-compose.yml");
                let cf = compose_file.to_string_lossy().to_string();
                let pull = Self::run_cmd("docker", &["compose", "-f", &cf, "pull"], 180);
                match pull {
                    Ok((0, out1, err1)) => {
                        match Self::run_cmd("docker", &["compose", "-f", &cf, "up", "-d"], 90) {
                            Ok((code, out2, err2)) => (
                                code == 0,
                                format!("{out1}{err1}\n{out2}{err2}").trim().to_string(),
                            ),
                            Err(e) => (false, e.to_string()),
                        }
                    }
                    Ok((_, out1, err1)) => (false, format!("{out1}{err1}").trim().to_string()),
                    Err(e) => (false, e.to_string()),
                }
            }
            "hermes-doctor" => {
                let bin = home_dir().join(".local/bin/hermes");
                let prog = if bin.is_file() {
                    bin.to_string_lossy().to_string()
                } else {
                    "hermes".to_string()
                };
                match Self::run_cmd(&prog, &["doctor"], 45) {
                    Ok((code, out, err)) => (code == 0, format!("{out}{err}").trim().to_string()),
                    Err(e) => (false, e.to_string()),
                }
            }
            "hermes-update" => {
                let bin = home_dir().join(".local/bin/hermes");
                let prog = if bin.is_file() {
                    bin.to_string_lossy().to_string()
                } else {
                    "hermes".to_string()
                };
                match Self::run_cmd(&prog, &["update"], 180) {
                    Ok((code, out, err)) => (code == 0, format!("{out}{err}").trim().to_string()),
                    Err(e) => (false, e.to_string()),
                }
            }
            "reboot" => match Self::run_cmd("sudo", &["-n", "systemctl", "reboot"], 10) {
                Ok((code, out, err)) => (
                    code == 0,
                    if code == 0 {
                        "Perintah reboot dikirim ke sistem.".to_string()
                    } else {
                        format!("{out}{err}").trim().to_string()
                    },
                ),
                Err(e) => (false, e.to_string()),
            },
            _ => unreachable!(),
        };

        Ok(ActionResponse {
            ok,
            action: action.to_string(),
            output,
            timestamp: ts,
        })
    }

    fn get_hosting_status(&self) -> HostingStatusResponse {
        let compose_dir = Self::find_compose_dir();
        let caddyfile_path = compose_dir.join("caddy").join("Caddyfile");
        let caddyfile = fs::read_to_string(&caddyfile_path).unwrap_or_default();

        let containers = Self::read_docker_containers();
        let container_status = |name: &str| -> HostingContainerStatus {
            if let Some(c) = containers.iter().find(|c| c.name == name) {
                HostingContainerStatus {
                    running: c.state == "running",
                    status: c.status.clone(),
                }
            } else {
                HostingContainerStatus {
                    running: false,
                    status: "Not created".to_string(),
                }
            }
        };

        let env_map = parse_env_file(&compose_dir.join(".env"));
        let env_token = env_map
            .get("CLOUDFLARE_TUNNEL_TOKEN")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var("CLOUDFLARE_TUNNEL_TOKEN")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });
        let tunnel_configured = env_token
            .as_deref()
            .is_some_and(|t| !t.is_empty() && !t.starts_with("ISI_"));

        let sites_dir = compose_dir.join("sites");
        let mut sites = Vec::new();
        if let Ok(rd) = fs::read_dir(&sites_dir) {
            for entry in rd.flatten() {
                if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let files_count = count_files_recursive(&entry.path(), 0);
                    sites.push(HostingSiteInfo { name, files_count });
                }
            }
        }
        sites.sort_by(|a, b| a.name.cmp(&b.name));

        HostingStatusResponse {
            mode: "live".to_string(),
            caddy: container_status("caddy"),
            cloudflared: container_status("cloudflared"),
            tunnel_configured,
            caddyfile,
            caddyfile_path: caddyfile_path.to_string_lossy().to_string(),
            sites,
        }
    }

    fn save_caddyfile(&self, content: &str) -> Result<HostingActionResponse, DriverError> {
        validate_caddyfile_content(content).map_err(DriverError::Validation)?;

        let compose_dir = Self::find_compose_dir();
        let caddy_dir = compose_dir.join("caddy");
        fs::create_dir_all(&caddy_dir)
            .map_err(|e| DriverError::Execution(format!("Gagal membuat direktori caddy: {e}")))?;

        let caddyfile_path = caddy_dir.join("Caddyfile");
        let backup_path = caddy_dir.join("Caddyfile.bak");
        let had_existing = caddyfile_path.is_file();
        if had_existing {
            fs::copy(&caddyfile_path, &backup_path).map_err(|e| {
                DriverError::Execution(format!("Gagal membuat backup Caddyfile.bak: {e}"))
            })?;
        }

        fs::write(&caddyfile_path, content)
            .map_err(|e| DriverError::Execution(format!("Gagal menulis Caddyfile: {e}")))?;

        let containers = Self::read_docker_containers();
        let caddy_running = containers
            .iter()
            .any(|c| c.name == "caddy" && c.state == "running");

        if !caddy_running {
            return Ok(HostingActionResponse {
                ok: true,
                output: "Caddyfile berhasil disimpan (backup Caddyfile.bak dibuat). Container caddy sedang tidak aktif; konfigurasi akan diterapkan saat Hosting diaktifkan.".to_string(),
            });
        }

        match Self::run_cmd(
            "docker",
            &[
                "exec",
                "caddy",
                "caddy",
                "validate",
                "--config",
                "/etc/caddy/Caddyfile",
                "--adapter",
                "caddyfile",
            ],
            15,
        ) {
            Ok((0, _, _)) => {}
            Ok((_, out, err)) => {
                if had_existing {
                    let _ = fs::copy(&backup_path, &caddyfile_path);
                }
                let detail = format!("{out}{err}").trim().to_string();
                return Err(DriverError::Validation(format!(
                    "Validasi Caddyfile gagal (dikembalikan ke Caddyfile.bak): {detail}"
                )));
            }
            Err(e) => {
                if had_existing {
                    let _ = fs::copy(&backup_path, &caddyfile_path);
                }
                return Err(DriverError::Execution(format!(
                    "Gagal memvalidasi Caddyfile (dikembalikan ke Caddyfile.bak): {e}"
                )));
            }
        }

        match Self::run_cmd(
            "docker",
            &[
                "exec",
                "caddy",
                "caddy",
                "reload",
                "--config",
                "/etc/caddy/Caddyfile",
                "--adapter",
                "caddyfile",
            ],
            15,
        ) {
            Ok((0, out, err)) => {
                let msg = format!("{out}{err}").trim().to_string();
                Ok(HostingActionResponse {
                    ok: true,
                    output: if msg.is_empty() {
                        "Caddyfile berhasil disimpan, divalidasi, dan Caddy di-reload.".to_string()
                    } else {
                        msg
                    },
                })
            }
            Ok((_, out, err)) => Ok(HostingActionResponse {
                ok: false,
                output: format!(
                    "Caddyfile tersimpan tetapi reload Caddy gagal: {}",
                    format!("{out}{err}").trim()
                ),
            }),
            Err(e) => Ok(HostingActionResponse {
                ok: false,
                output: format!("Caddyfile tersimpan tetapi reload Caddy gagal: {e}"),
            }),
        }
    }

    fn reload_caddy(&self) -> Result<HostingActionResponse, DriverError> {
        match Self::run_cmd(
            "docker",
            &[
                "exec",
                "caddy",
                "caddy",
                "reload",
                "--config",
                "/etc/caddy/Caddyfile",
                "--adapter",
                "caddyfile",
            ],
            15,
        ) {
            Ok((0, out, err)) => {
                let msg = format!("{out}{err}").trim().to_string();
                Ok(HostingActionResponse {
                    ok: true,
                    output: if msg.is_empty() {
                        "Caddy berhasil di-reload.".to_string()
                    } else {
                        msg
                    },
                })
            }
            Ok((_, out, err)) => Ok(HostingActionResponse {
                ok: false,
                output: format!("{out}{err}").trim().to_string(),
            }),
            Err(e) => Ok(HostingActionResponse {
                ok: false,
                output: e.to_string(),
            }),
        }
    }

    fn toggle_hosting(&self, enabled: bool) -> Result<HostingToggleResponse, DriverError> {
        let compose_dir = Self::find_compose_dir();
        let compose_file = compose_dir.join("docker-compose.yml");
        let cf = compose_file.to_string_lossy().to_string();

        let args: Vec<&str> = if enabled {
            vec![
                "compose",
                "-f",
                &cf,
                "--profile",
                "hosting",
                "up",
                "-d",
                "caddy",
                "cloudflared",
            ]
        } else {
            vec![
                "compose",
                "-f",
                &cf,
                "--profile",
                "hosting",
                "stop",
                "caddy",
                "cloudflared",
            ]
        };

        let (ok, output) = match Self::run_cmd("docker", &args, 60) {
            Ok((code, out, err)) => {
                let combined = format!("{out}{err}").trim().to_string();
                let msg = if combined.is_empty() {
                    if enabled {
                        "Stack Hosting berhasil diaktifkan.".to_string()
                    } else {
                        "Stack Hosting berhasil dihentikan.".to_string()
                    }
                } else {
                    combined
                };
                (code == 0, msg)
            }
            Err(e) => (false, e.to_string()),
        };

        Ok(HostingToggleResponse {
            ok,
            output,
            status: self.get_hosting_status(),
        })
    }

    fn check_update(&self) -> UpdateCheckResponse {
        let repo = configured_panel_repo();
        let arch = std::env::consts::ARCH.to_string();
        let fallback_url = format!("https://github.com/{repo}/releases");

        let Some(release) = Self::fetch_latest_github_release(&repo) else {
            return UpdateCheckResponse {
                current_version: APP_VERSION.to_string(),
                latest_version: APP_VERSION.to_string(),
                update_available: false,
                repo,
                arch,
                release_url: fallback_url,
                notes: "Belum ada rilis GitHub yang tersedia atau server sedang offline."
                    .to_string(),
            };
        };

        let tag_raw = release
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or(APP_VERSION);
        let latest_version = tag_raw.trim().trim_start_matches('v').to_string();
        let release_url = release
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or(&fallback_url)
            .to_string();
        let notes_raw = release
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let notes: String = notes_raw.chars().take(2000).collect();

        let update_available = is_newer_version(APP_VERSION, &latest_version);

        UpdateCheckResponse {
            current_version: APP_VERSION.to_string(),
            latest_version,
            update_available,
            repo,
            arch,
            release_url,
            notes,
        }
    }

    fn apply_update(&self) -> Result<UpdateApplyResponse, DriverError> {
        let repo = configured_panel_repo();
        let arch = std::env::consts::ARCH;

        let Some(release) = Self::fetch_latest_github_release(&repo) else {
            return Ok(UpdateApplyResponse {
                ok: false,
                output: format!(
                    "Tidak dapat mengambil informasi rilis terbaru dari GitHub ({repo}). Pastikan koneksi internet aktif dan rilis sudah dipublikasikan."
                ),
                restarting: false,
            });
        };

        let tag = release
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("latest")
            .to_string();

        let assets = release
            .get("assets")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let expected_exact = format!("poco-panel-linux-{arch}");
        let selected_asset = assets
            .iter()
            .find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n == expected_exact)
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    a.get("name").and_then(|n| n.as_str()).is_some_and(|n| {
                        let lower = n.to_ascii_lowercase();
                        lower.contains("poco-panel")
                            && lower.contains(arch)
                            && !lower.ends_with(".sha256")
                            && !lower.ends_with(".sig")
                            && !lower.ends_with(".txt")
                    })
                })
            });

        let Some(asset) = selected_asset else {
            return Ok(UpdateApplyResponse {
                ok: false,
                output: format!(
                    "Asset binary untuk arsitektur '{arch}' tidak ditemukan pada rilis {tag}."
                ),
                restarting: false,
            });
        };

        let asset_name = asset
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("poco-panel");
        let Some(download_url) = asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
        else {
            return Ok(UpdateApplyResponse {
                ok: false,
                output: "URL unduhan asset tidak ditemukan pada metadata rilis.".to_string(),
                restarting: false,
            });
        };

        let raw_exe = match std::env::var("POCO_PANEL_BIN") {
            Ok(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
            _ => std::env::current_exe().map_err(|e| {
                DriverError::Execution(format!("Gagal menentukan lokasi binary saat ini: {e}"))
            })?,
        };
        let raw_exe_str = raw_exe.to_string_lossy();
        let current_exe = if let Some(cleaned) = raw_exe_str.strip_suffix(" (deleted)") {
            PathBuf::from(cleaned)
        } else {
            raw_exe
        };
        let new_path = current_exe.with_extension("new");
        let bak_path = current_exe.with_extension("bak");
        let new_path_str = new_path.to_string_lossy().to_string();

        let mut curl_args: Vec<String> = vec![
            "-fsSL".to_string(),
            "--max-time".to_string(),
            "60".to_string(),
            "-H".to_string(),
            format!("User-Agent: poco-panel/{APP_VERSION}"),
        ];
        if let Ok(tok) = std::env::var("GITHUB_TOKEN") {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                curl_args.push("-H".to_string());
                curl_args.push(format!("Authorization: Bearer {trimmed}"));
            }
        }
        curl_args.push("-o".to_string());
        curl_args.push(new_path_str);
        curl_args.push(download_url.to_string());

        let arg_refs: Vec<&str> = curl_args.iter().map(|s| s.as_str()).collect();
        match Self::run_cmd("curl", &arg_refs, 70) {
            Ok((0, _, _)) => {}
            Ok((_, _, err)) => {
                let _ = fs::remove_file(&new_path);
                return Ok(UpdateApplyResponse {
                    ok: false,
                    output: format!("Gagal mengunduh binary '{asset_name}': {}", err.trim()),
                    restarting: false,
                });
            }
            Err(e) => {
                let _ = fs::remove_file(&new_path);
                return Ok(UpdateApplyResponse {
                    ok: false,
                    output: format!("Gagal menjalankan curl untuk unduhan update: {e}"),
                    restarting: false,
                });
            }
        }

        // Validate ELF magic header & architecture before swapping binary
        let header_bytes = match fs::read(&new_path) {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = fs::remove_file(&new_path);
                return Ok(UpdateApplyResponse {
                    ok: false,
                    output: format!("Gagal membaca binary hasil unduhan: {e}"),
                    restarting: false,
                });
            }
        };
        if header_bytes.len() < 65_536 || &header_bytes[0..4] != b"\x7fELF" {
            let _ = fs::remove_file(&new_path);
            return Ok(UpdateApplyResponse {
                ok: false,
                output: "Verifikasi gagal: file yang diunduh bukan binary ELF Linux yang valid."
                    .to_string(),
                restarting: false,
            });
        }
        if header_bytes.len() >= 20 {
            let e_machine = u16::from_le_bytes([header_bytes[18], header_bytes[19]]);
            let expected_machine = match arch {
                "aarch64" => Some(0x00B7_u16),
                "x86_64" => Some(0x003E_u16),
                _ => None,
            };
            if let Some(exp) = expected_machine {
                if e_machine != exp {
                    let _ = fs::remove_file(&new_path);
                    return Ok(UpdateApplyResponse {
                        ok: false,
                        output: format!(
                            "Verifikasi gagal: arsitektur ELF tidak cocok dengan host ({arch})."
                        ),
                        restarting: false,
                    });
                }
            }
        }

        if let Err(e) = fs::set_permissions(&new_path, fs::Permissions::from_mode(0o755)) {
            let _ = fs::remove_file(&new_path);
            return Ok(UpdateApplyResponse {
                ok: false,
                output: format!("Gagal mengatur izin eksekusi binary baru: {e}"),
                restarting: false,
            });
        }

        if current_exe.exists() {
            if let Err(e) = fs::copy(&current_exe, &bak_path) {
                let _ = fs::remove_file(&new_path);
                return Ok(UpdateApplyResponse {
                    ok: false,
                    output: format!("Gagal membuat backup binary lama (.bak): {e}"),
                    restarting: false,
                });
            }
        }

        if let Err(e) = fs::rename(&new_path, &current_exe) {
            let _ = fs::remove_file(&new_path);
            return Ok(UpdateApplyResponse {
                ok: false,
                output: format!("Gagal mengganti binary secara atomik: {e}"),
                restarting: false,
            });
        }

        // Schedule systemd restart slightly asynchronously so HTTP response completes cleanly.
        // Fall back to clean exit so systemd Restart=always launches the new binary even if
        // sudoers does not include `systemctl restart poco-panel`.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(1200));
            let restarted = Command::new("sudo")
                .args(["-n", "systemctl", "restart", "poco-panel"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !restarted {
                std::process::exit(0);
            }
        });

        Ok(UpdateApplyResponse {
            ok: true,
            output: format!(
                "Update ke {tag} ({asset_name}) berhasil dipasang (backup disimpan di {}). Menjadwalkan restart layanan poco-panel...",
                bak_path.display()
            ),
            restarting: true,
        })
    }
}

impl LiveSystemDriver {
    fn fetch_latest_github_release(repo: &str) -> Option<serde_json::Value> {
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let mut args: Vec<String> = vec![
            "-fsSL".to_string(),
            "--max-time".to_string(),
            "10".to_string(),
            "-H".to_string(),
            "Accept: application/vnd.github+json".to_string(),
            "-H".to_string(),
            format!("User-Agent: poco-panel/{APP_VERSION}"),
        ];
        if let Ok(tok) = std::env::var("GITHUB_TOKEN") {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                args.push("-H".to_string());
                args.push(format!("Authorization: Bearer {trimmed}"));
            }
        }
        args.push(url);
        let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let (code, stdout, _) = Self::run_cmd("curl", &arg_refs, 12).ok()?;
        if code != 0 {
            return None;
        }
        serde_json::from_str::<serde_json::Value>(&stdout).ok()
    }
}

pub fn build_driver() -> Arc<dyn SystemDriver> {
    if detect_mode() == "demo" {
        Arc::new(DemoSystemDriver::new())
    } else {
        Arc::new(LiveSystemDriver::new())
    }
}
