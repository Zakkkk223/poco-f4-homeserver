use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::net::UdpSocket;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use sysinfo::{Disks, Networks, ProcessesToUpdate, System};

use crate::archive::{self, ArchiveError, MAX_INSPECT_ENTRIES};
use crate::models::{
    caddyfile_has_analytics, cron_human_label, enable_caddyfile_analytics,
    extract_cron_script_name, is_allowed_action, is_allowed_compose_service,
    is_allowed_log_source, is_allowed_service_action, is_allowed_systemd_unit,
    upsert_caddyfile_site_block, validate_backup_filename, validate_caddyfile_content,
    validate_cron_command, validate_cron_schedule, validate_custom_links, validate_docker_name,
    validate_http_url, validate_site_hostname, validate_site_slug, validate_tailnet_host,
    ActionResponse, ArchiveEntryInfo, BackupEntry, BackupInspectResponse, BackupsResponse,
    BatteryInfo, ContainerStatInfo, CronDeleteResponse, CronJob, CronListResponse,
    CronMutateResponse, CronRunResponse, CustomLink, DiskInfo, DockerContainerInfo,
    DockerPruneResponse, DockerUpdateResponse, HostingActionResponse,
    HostingAnalyticsClearResponse, HostingAnalyticsEnableResponse, HostingAnalyticsResponse,
    HostingContainerStatus, HostingSiteInfo, HostingStatusResponse, HostingToggleResponse,
    LinksConfig, LinksRequest, LogsResponse, NetworkInfo, NetworkPortInfo, NetworkPortsResponse,
    OverviewResponse, PowerConfigRequest, PowerConfigResponse, ProcessInfo, ProcessesResponse,
    RamInfo, ServicesResponse, StaticSiteDeployResponse, SystemdServiceInfo, UpdateApplyResponse,
    UpdateCheckResponse, ZramInfo, APP_VERSION, SYSTEMD_UNITS,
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
            if let Some(s) = v.get("poco_panel").and_then(|x| x.as_str()) {
                if validate_http_url(s, "poco_panel").is_ok() {
                    cfg.poco_panel = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("public_site").and_then(|x| x.as_str()) {
                if validate_http_url(s, "public_site").is_ok() {
                    cfg.public_site = s.trim().to_string();
                }
            }
            if let Some(s) = v.get("orca_server").and_then(|x| x.as_str()) {
                if validate_http_url(s, "orca_server").is_ok() {
                    cfg.orca_server = s.trim().to_string();
                }
            }
            if let Some(arr) = v.get("custom_links").and_then(|x| x.as_array()) {
                let mut valid = Vec::new();
                for item in arr.iter().take(24) {
                    if let Ok(parsed) = serde_json::from_value::<CustomLink>(item.clone()) {
                        if let Ok(mut one) = validate_custom_links(&[parsed]) {
                            if let Some(clean) = one.pop() {
                                valid.push(clean);
                            }
                        }
                    }
                }
                cfg.custom_links = valid;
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
    if let Some(ref u) = req.poco_panel {
        if !u.trim().is_empty() {
            cfg.poco_panel =
                validate_http_url(u, "poco_panel").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.public_site {
        if !u.trim().is_empty() {
            cfg.public_site =
                validate_http_url(u, "public_site").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref u) = req.orca_server {
        if !u.trim().is_empty() {
            cfg.orca_server =
                validate_http_url(u, "orca_server").map_err(DriverError::Validation)?;
        }
    }
    if let Some(ref custom) = req.custom_links {
        cfg.custom_links =
            validate_custom_links(custom).map_err(DriverError::Validation)?;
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
// v3.1.0 Helpers: Log Streaming, Redaction, Crontab, Docker Stats, Active Ports
// ---------------------------------------------------------------------------

pub fn log_file_path_for_source(source: &str) -> Option<PathBuf> {
    let filename = match source {
        "backup" => "backup.log",
        "watchdog" => "watchdog.log",
        "docker-maintenance" => "docker-maintenance.log",
        "obsidian" | "obsidian-sync" => "obsidian-sync.log",
        _ => return None,
    };
    Some(home_dir().join("logs").join(filename))
}

/// Returns `(program, args)` for live SSE log streaming (`tokio::process::Command`).
pub fn build_live_log_stream_command(source: &str, lines: usize) -> Option<(String, Vec<String>)> {
    let n = lines.clamp(1, 200).to_string();
    match source {
        "hermes-webui" | "hermes-gateway" | "poco-panel" => Some((
            "journalctl".to_string(),
            vec![
                "-u".to_string(),
                source.to_string(),
                "-n".to_string(),
                n,
                "-f".to_string(),
                "--no-pager".to_string(),
            ],
        )),
        "9router" | "uptime-kuma" | "caddy" | "cloudflared" | "n8n" | "adguardhome"
        | "vaultwarden" | "stirling-pdf" => Some((
            "docker".to_string(),
            vec![
                "logs".to_string(),
                "--tail".to_string(),
                n,
                "-f".to_string(),
                source.to_string(),
            ],
        )),
        _ => log_file_path_for_source(source).map(|p| {
            (
                "tail".to_string(),
                vec![
                    "-n".to_string(),
                    n,
                    "-F".to_string(),
                    p.to_string_lossy().to_string(),
                ],
            )
        }),
    }
}

pub fn demo_stream_line(source: &str, tick: u64) -> String {
    let ts = now_iso();
    match source {
        "9router" => match tick % 3 {
            0 => format!("{ts} [INFO] POST /v1/chat/completions combo=hermes-auto 200 OK (latency={}ms)", 240 + (tick % 9) * 18),
            1 => format!("{ts} [INFO] Token optimizer active (RTK compression saved 29% tokens)"),
            _ => format!("{ts} [INFO] Health probe /v1/models 200 OK (SQLite WAL healthy)"),
        },
        "hermes-webui" => format!("{ts} [INFO] WebSocket heartbeat OK (active sessions={}, mem=312MB)", 1 + (tick % 3)),
        "hermes-gateway" => format!("{ts} [INFO] Gateway tick #{} completed cleanly (0 pending tasks)", tick + 1),
        "uptime-kuma" => format!("{ts} [INFO] Monitor check [9Router, Hermes, Vaultwarden] ALL UP (avg {}ms)", 8 + (tick % 6)),
        "caddy" => format!("{ts} [INFO] GET https://site.example.com/ 200 OK (zstd, 1.4ms)"),
        "cloudflared" => format!("{ts} [INFO] Tunnel keepalive ACK connIndex={} location=sin01", tick % 4),
        "n8n" => format!("{ts} [INFO] Workflow scheduler poll OK (next run in 14m)"),
        "adguardhome" => format!("{ts} [INFO] DNS query ads.tracker.invalid -> BLOCKED (0.8ms)"),
        "vaultwarden" => format!("{ts} [INFO] GET /alive 200 OK (SQLite WAL checkpoint clean)"),
        "stirling-pdf" => format!("{ts} [INFO] JVM heap usage 142MB / 384MB (idle)"),
        "backup" => format!("[{ts}] Backup health check OK — rclone remote reachable"),
        "watchdog" => format!("[{ts}] Battery 52%, temp 32.4C, bypass=1 (healthy)"),
        "docker-maintenance" => format!("[{ts}] Storage usage 12.5% — no dangling images detected"),
        "obsidian" | "obsidian-sync" => {
            format!("[{ts}] Git pull/push Obsidian vault: already up to date")
        }
        _ => format!("{ts} [INFO] POCO Panel telemetry tick #{} OK (mode=demo)", tick + 1),
    }
}

/// Redacts sensitive CLI flags (`--token`, `--password`, `PASSWORD=`, `API_KEY=`, `Bearer`, etc.)
/// before returning process command lines in `/api/processes`.
pub fn redact_sensitive_cmd(cmd: &str) -> String {
    let mut out = Vec::new();
    let mut redact_next = false;

    for token in cmd.split_whitespace() {
        if redact_next {
            out.push("[REDACTED]".to_string());
            redact_next = false;
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "--token"
                | "-t"
                | "--password"
                | "--pass"
                | "--api-key"
                | "--apikey"
                | "--secret"
                | "bearer"
        ) {
            out.push(token.to_string());
            redact_next = true;
            continue;
        }
        if let Some((k, _v)) = token.split_once('=') {
            let k_upper = k.to_ascii_uppercase();
            if k_upper.contains("PASSWORD")
                || k_upper.contains("PASSWD")
                || k_upper.contains("TOKEN")
                || k_upper.contains("API_KEY")
                || k_upper.contains("APIKEY")
                || k_upper.contains("SECRET")
                || k_upper == "--TOKEN"
                || k_upper == "--PASSWORD"
                || k_upper == "--API-KEY"
            {
                out.push(format!("{k}=[REDACTED]"));
                continue;
            }
        }
        out.push(token.to_string());
    }

    let joined = out.join(" ");
    if joined.chars().count() > 180 {
        let truncated: String = joined.chars().take(177).collect();
        format!("{truncated}...")
    } else {
        joined
    }
}

pub fn parse_docker_mem_mb(raw_usage: &str) -> f64 {
    let used_part = raw_usage.split('/').next().unwrap_or("").trim();
    let mut num_end = 0;
    for (i, ch) in used_part.char_indices() {
        if ch.is_ascii_digit() || ch == '.' {
            num_end = i + ch.len_utf8();
        } else {
            break;
        }
    }
    let val: f64 = used_part[..num_end].parse().unwrap_or(0.0);
    let unit = used_part[num_end..].trim().to_ascii_lowercase();
    let mb = match unit.as_str() {
        "gib" => val * 1024.0,
        "gb" => val * 1000.0,
        "mib" | "mb" => val,
        "kib" => val / 1024.0,
        "kb" => val / 1000.0,
        "b" => val / (1024.0 * 1024.0),
        _ => val,
    };
    (mb * 10.0).round() / 10.0
}

pub fn parse_docker_reclaimed(output: &str) -> String {
    let mut parts = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Total reclaimed space:") {
            let val = rest.trim();
            if !val.is_empty() {
                parts.push(val.to_string());
            }
        } else if let Some(rest) = trimmed.strip_prefix("Total:") {
            let val = rest.trim();
            if !val.is_empty() {
                parts.push(val.to_string());
            }
        }
    }
    if parts.is_empty() {
        "0B".to_string()
    } else if parts.len() == 1 {
        parts[0].clone()
    } else {
        // Prefer non-zero value or join distinct values
        let nonzero: Vec<String> = parts
            .iter()
            .filter(|s| s.as_str() != "0B")
            .cloned()
            .collect();
        if nonzero.is_empty() {
            "0B".to_string()
        } else {
            nonzero.join(" + ")
        }
    }
}

pub fn map_known_port(port: u16) -> &'static str {
    match port {
        53 => "AdGuard Home DNS",
        22 | 2222 => "OpenSSH Server",
        1455 => "9Router OAuth Callback",
        3000 => "AdGuard Home Setup",
        3001 => "Uptime Kuma",
        3080 => "AdGuard Home Web",
        5678 => "n8n Automation",
        6768 => "Orca Remote Server",
        7777 => "POCO Panel",
        8080 => "Caddy HTTP",
        8082 => "Stirling PDF",
        8222 => "Vaultwarden",
        8787 => "Hermes WebUI",
        20128 => "9Router AI Gateway",
        _ => "",
    }
}

pub fn classify_port_exposure(address: &str) -> &'static str {
    let clean = address
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split('%')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    if clean == "127.0.0.1"
        || clean == "::1"
        || clean == "localhost"
        || clean.starts_with("127.")
    {
        return "local";
    }
    if clean == "0.0.0.0" || clean == "*" || clean == "::" || clean.is_empty() {
        return "public";
    }
    // Check RFC1918 LAN & Tailscale CGNAT (100.64.0.0/10)
    if let Ok(ip) = clean.parse::<std::net::Ipv4Addr>() {
        let [a, b, _, _] = ip.octets();
        if a == 10
            || (a == 192 && b == 168)
            || (a == 172 && (16..=31).contains(&b))
            || (a == 100 && (64..=127).contains(&b))
        {
            return "lan";
        }
        if a == 127 {
            return "local";
        }
    }
    if clean.starts_with("fe80:") || clean.starts_with("fd") || clean.starts_with("fc") {
        return "lan";
    }
    "public"
}

fn split_ss_addr_port(local_col: &str) -> Option<(String, u16)> {
    let idx = local_col.rfind(':')?;
    let raw_addr = &local_col[..idx];
    let port: u16 = local_col[idx + 1..].parse().ok()?;
    let addr = raw_addr
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split('%')
        .next()
        .unwrap_or(raw_addr)
        .to_string();
    let normalized_addr = if addr == "*" {
        "0.0.0.0".to_string()
    } else {
        addr
    };
    Some((normalized_addr, port))
}

fn extract_ss_process(rest: &str) -> String {
    if let Some(pos) = rest.find("users:((\"") {
        let after = &rest[pos + 9..];
        if let Some(end) = after.find('"') {
            return after[..end].to_string();
        }
    }
    String::new()
}

pub fn parse_ss_output(raw: &str) -> Vec<NetworkPortInfo> {
    let mut seen: HashSet<(String, String, u16)> = HashSet::new();
    let mut ports = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Netid") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        let proto = cols[0].to_ascii_lowercase();
        if !(proto.starts_with("tcp") || proto.starts_with("udp")) {
            continue;
        }
        let state = cols[1];
        if proto.starts_with("tcp") && state != "LISTEN" {
            continue;
        }
        let local_col = cols[4];
        let Some((address, port)) = split_ss_addr_port(local_col) else {
            continue;
        };
        let norm_proto = if proto.starts_with("udp") {
            "udp".to_string()
        } else {
            "tcp".to_string()
        };
        let key = (norm_proto.clone(), address.clone(), port);
        if !seen.insert(key) {
            continue;
        }
        let process = if cols.len() >= 7 {
            extract_ss_process(&cols[6..].join(" "))
        } else {
            String::new()
        };
        let exposure = classify_port_exposure(&address).to_string();
        let known_service = map_known_port(port).to_string();

        ports.push(NetworkPortInfo {
            proto: norm_proto,
            address,
            port,
            process,
            known_service,
            exposure,
        });
    }

    ports.sort_by(|a, b| {
        a.port
            .cmp(&b.port)
            .then_with(|| a.proto.cmp(&b.proto))
            .then_with(|| a.address.cmp(&b.address))
    });
    ports
}

pub fn crontab_job_id(schedule: &str, command: &str, occurrence: usize) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for b in format!("{schedule}\0{command}\0{occurrence}").as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("c_{hash:08x}")
}

const CRON_DISABLED_PREFIX: &str = "# [DISABLED] ";

#[derive(Debug, Clone)]
enum CrontabEntryLine {
    Raw(String),
    Job {
        id: String,
        schedule: String,
        command: String,
        enabled: bool,
    },
}

#[derive(Debug, Clone)]
struct CrontabDoc {
    lines: Vec<CrontabEntryLine>,
}

impl CrontabDoc {
    fn parse(raw: &str) -> Self {
        let mut lines = Vec::new();
        let mut seen_counts: HashMap<(String, String), usize> = HashMap::new();

        for raw_line in raw.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                lines.push(CrontabEntryLine::Raw(raw_line.to_string()));
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix(CRON_DISABLED_PREFIX) {
                if let Some((sched, cmd)) = split_cron_line(rest) {
                    let occ = seen_counts
                        .entry((sched.clone(), cmd.clone()))
                        .and_modify(|c| *c += 1)
                        .or_insert(0);
                    let id = crontab_job_id(&sched, &cmd, *occ);
                    lines.push(CrontabEntryLine::Job {
                        id,
                        schedule: sched,
                        command: cmd,
                        enabled: false,
                    });
                    continue;
                }
            }
            if trimmed.starts_with('#') || trimmed.starts_with('@') {
                lines.push(CrontabEntryLine::Raw(raw_line.to_string()));
                continue;
            }
            // Env var lines like PATH=/usr/bin:...
            if let Some((k, _)) = trimmed.split_once('=') {
                if !k.contains(char::is_whitespace)
                    && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    lines.push(CrontabEntryLine::Raw(raw_line.to_string()));
                    continue;
                }
            }
            if let Some((sched, cmd)) = split_cron_line(trimmed) {
                let occ = seen_counts
                    .entry((sched.clone(), cmd.clone()))
                    .and_modify(|c| *c += 1)
                    .or_insert(0);
                let id = crontab_job_id(&sched, &cmd, *occ);
                lines.push(CrontabEntryLine::Job {
                    id,
                    schedule: sched,
                    command: cmd,
                    enabled: true,
                });
            } else {
                lines.push(CrontabEntryLine::Raw(raw_line.to_string()));
            }
        }

        Self { lines }
    }

    fn to_crontab_string(&self) -> String {
        let mut out = String::new();
        for entry in &self.lines {
            match entry {
                CrontabEntryLine::Raw(s) => {
                    out.push_str(s);
                    out.push('\n');
                }
                CrontabEntryLine::Job {
                    schedule,
                    command,
                    enabled,
                    ..
                } => {
                    if *enabled {
                        out.push_str(&format!("{schedule} {command}\n"));
                    } else {
                        out.push_str(&format!("{CRON_DISABLED_PREFIX}{schedule} {command}\n"));
                    }
                }
            }
        }
        out
    }

    fn jobs(&self) -> Vec<CronJob> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                CrontabEntryLine::Job {
                    id,
                    schedule,
                    command,
                    enabled,
                } => Some(build_cron_job(id.clone(), schedule.clone(), command.clone(), *enabled)),
                CrontabEntryLine::Raw(_) => None,
            })
            .collect()
    }

    fn recalculate_ids(&mut self) {
        let mut seen_counts: HashMap<(String, String), usize> = HashMap::new();
        for entry in &mut self.lines {
            if let CrontabEntryLine::Job {
                id,
                schedule,
                command,
                ..
            } = entry
            {
                let occ = seen_counts
                    .entry((schedule.clone(), command.clone()))
                    .and_modify(|c| *c += 1)
                    .or_insert(0);
                *id = crontab_job_id(schedule, command, *occ);
            }
        }
    }
}

fn split_cron_line(line: &str) -> Option<(String, String)> {
    let mut fields = Vec::with_capacity(5);
    let mut rest = line.trim();
    for _ in 0..5 {
        let idx = rest.find(char::is_whitespace)?;
        fields.push(&rest[..idx]);
        rest = rest[idx..].trim_start();
    }
    let sched_raw = fields.join(" ");
    let sched = validate_cron_schedule(&sched_raw).ok()?;
    let cmd = validate_cron_command(rest).ok()?;
    Some((sched, cmd))
}

fn build_cron_job(id: String, schedule: String, command: String, enabled: bool) -> CronJob {
    let human_label = cron_human_label(&schedule);
    let script_name = extract_cron_script_name(&command);
    CronJob {
        id,
        schedule,
        human_label,
        command,
        enabled,
        script_name,
    }
}

fn map_archive_err(err: ArchiveError) -> DriverError {
    match err {
        ArchiveError::BadRequest(m) => DriverError::Validation(m),
        ArchiveError::Forbidden(m) => DriverError::Forbidden(m),
        ArchiveError::LimitExceeded(m) => DriverError::Validation(m),
        ArchiveError::Internal(m) => DriverError::Execution(m),
    }
}

pub enum BackupDownload {
    File {
        file: fs::File,
        size_bytes: u64,
        content_type: &'static str,
        filename: String,
    },
    Bytes {
        data: Vec<u8>,
        content_type: &'static str,
        filename: String,
    },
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
    fn download_backup(&self, filename: &str) -> Result<BackupDownload, DriverError>;
    fn inspect_backup(&self, filename: &str) -> Result<BackupInspectResponse, DriverError>;
    fn run_action(&self, action: &str) -> Result<ActionResponse, DriverError>;
    fn get_hosting_status(&self) -> HostingStatusResponse;
    fn save_caddyfile(&self, content: &str) -> Result<HostingActionResponse, DriverError>;
    fn reload_caddy(&self) -> Result<HostingActionResponse, DriverError>;
    fn toggle_hosting(&self, enabled: bool) -> Result<HostingToggleResponse, DriverError>;
    fn deploy_static_site(
        &self,
        name: &str,
        hostname: &str,
        spa: bool,
        upload_filename: &str,
        file_bytes: &[u8],
    ) -> Result<StaticSiteDeployResponse, DriverError>;
    fn get_hosting_analytics(
        &self,
        range: &str,
        host: &str,
        include_bots: bool,
    ) -> HostingAnalyticsResponse;
    fn enable_hosting_analytics(&self) -> Result<HostingAnalyticsEnableResponse, DriverError>;
    fn clear_hosting_analytics(&self) -> Result<HostingAnalyticsClearResponse, DriverError>;
    fn check_update(&self) -> UpdateCheckResponse;
    fn apply_update(&self) -> Result<UpdateApplyResponse, DriverError>;
    fn get_processes(&self, sort: &str) -> ProcessesResponse;
    fn list_cron(&self) -> Result<CronListResponse, DriverError>;
    fn add_cron(
        &self,
        schedule: &str,
        command: &str,
        enabled: bool,
    ) -> Result<CronMutateResponse, DriverError>;
    fn update_cron(
        &self,
        id: &str,
        schedule: &str,
        command: &str,
        enabled: bool,
    ) -> Result<CronMutateResponse, DriverError>;
    fn toggle_cron(&self, id: &str) -> Result<CronMutateResponse, DriverError>;
    fn delete_cron(&self, id: &str) -> Result<CronDeleteResponse, DriverError>;
    fn run_cron(&self, id: &str) -> Result<CronRunResponse, DriverError>;
    fn update_docker_service(&self, name: &str) -> Result<DockerUpdateResponse, DriverError>;
    fn prune_docker(&self) -> Result<DockerPruneResponse, DriverError>;
    fn get_network_ports(&self) -> NetworkPortsResponse;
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
    cron_jobs: Vec<CronJob>,
    analytics_logging_enabled: bool,
    analytics_cleared: bool,
}

pub struct DemoSystemDriver {
    state: Mutex<DemoState>,
    demo_sites_dir: Option<tempfile::TempDir>,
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
            "watchdog".to_string(),
            vec![
                "[2026-12-23 11:40:00] Battery 52%, temp 32.4C, status=Not charging, bypass=1 (OK)"
                    .to_string(),
                "[2026-12-23 11:50:00] Battery 52%, temp 32.6C, status=Not charging, bypass=1 (OK)"
                    .to_string(),
            ],
        );
        let obsidian_lines = vec![
            "[2026-12-23 11:45:01] Menjalankan sinkronisasi dua arah vault ~/second-brain..."
                .to_string(),
            "[2026-12-23 11:45:02] Already up to date (0 konflik).".to_string(),
        ];
        logs.insert("obsidian".to_string(), obsidian_lines.clone());
        logs.insert("obsidian-sync".to_string(), obsidian_lines);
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
            "(poco_analytics) {\n",
            "\tlog {\n",
            "\t\toutput file /data/access.log {\n",
            "\t\t\troll_size 10mb\n",
            "\t\t\troll_keep 5\n",
            "\t\t\troll_keep_for 720h\n",
            "\t\t}\n",
            "\t\tformat json\n",
            "\t}\n",
            "}\n",
            "\n",
            ":80 {\n",
            "\timport poco_analytics\n",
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

        let demo_cron_raw = concat!(
            "0 3 * * * /home/server/scripts/backup-homeserver.sh >> /home/server/logs/backup.log 2>&1\n",
            "*/10 * * * * /home/server/scripts/battery-watchdog.sh\n",
            "*/15 * * * * /home/server/scripts/obsidian-sync.sh >> /home/server/logs/obsidian-sync.log 2>&1\n",
            "0 4 * * 0 /home/server/scripts/docker-maintenance.sh >> /home/server/logs/docker-maintenance.log 2>&1\n",
        );
        let cron_jobs = CrontabDoc::parse(demo_cron_raw).jobs();
        let demo_sites_dir = tempfile::Builder::new()
            .prefix("poco-panel-demo-sites-")
            .tempdir()
            .ok();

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
                cron_jobs,
                analytics_logging_enabled: true,
                analytics_cleared: false,
            }),
            demo_sites_dir,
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
        st.analytics_logging_enabled = caddyfile_has_analytics(content);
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

    fn download_backup(&self, filename: &str) -> Result<BackupDownload, DriverError> {
        let valid_name = validate_backup_filename(filename).map_err(DriverError::Validation)?;
        let exists = {
            let st = self.state.lock().unwrap();
            st.backups.iter().any(|b| b.filename == valid_name)
        };
        if !exists {
            return Err(DriverError::NotFound(format!(
                "Arsip backup '{valid_name}' tidak ditemukan."
            )));
        }
        let data = archive::build_demo_backup_tar_gz(&valid_name).map_err(map_archive_err)?;
        let content_type = if valid_name.to_ascii_lowercase().ends_with(".zip") {
            "application/zip"
        } else {
            "application/gzip"
        };
        Ok(BackupDownload::Bytes {
            data,
            content_type,
            filename: valid_name,
        })
    }

    fn inspect_backup(&self, filename: &str) -> Result<BackupInspectResponse, DriverError> {
        let valid_name = validate_backup_filename(filename).map_err(DriverError::Validation)?;
        let entry = {
            let st = self.state.lock().unwrap();
            st.backups.iter().find(|b| b.filename == valid_name).cloned()
        };
        let Some(backup) = entry else {
            return Err(DriverError::NotFound(format!(
                "Arsip backup '{valid_name}' tidak ditemukan."
            )));
        };

        let entries = vec![
            ArchiveEntryInfo {
                path: "9router/".to_string(),
                size_bytes: 0,
                is_dir: true,
            },
            ArchiveEntryInfo {
                path: "9router/db.sqlite".to_string(),
                size_bytes: 4_812_800,
                is_dir: false,
            },
            ArchiveEntryInfo {
                path: "vaultwarden/".to_string(),
                size_bytes: 0,
                is_dir: true,
            },
            ArchiveEntryInfo {
                path: "vaultwarden/db.sqlite3".to_string(),
                size_bytes: 2_621_440,
                is_dir: false,
            },
            ArchiveEntryInfo {
                path: "n8n/".to_string(),
                size_bytes: 0,
                is_dir: true,
            },
            ArchiveEntryInfo {
                path: "n8n/database.sqlite".to_string(),
                size_bytes: 6_291_456,
                is_dir: false,
            },
            ArchiveEntryInfo {
                path: "adguard/".to_string(),
                size_bytes: 0,
                is_dir: true,
            },
            ArchiveEntryInfo {
                path: "adguard/AdGuardHome.yaml".to_string(),
                size_bytes: 18_432,
                is_dir: false,
            },
            ArchiveEntryInfo {
                path: ".hermes/".to_string(),
                size_bytes: 0,
                is_dir: true,
            },
            ArchiveEntryInfo {
                path: ".hermes/config.yaml".to_string(),
                size_bytes: 4_210,
                is_dir: false,
            },
        ];

        Ok(BackupInspectResponse {
            filename: backup.filename,
            size_bytes: backup.size_bytes,
            total_entries: entries.len(),
            truncated: false,
            entries,
        })
    }

    fn deploy_static_site(
        &self,
        name: &str,
        hostname: &str,
        spa: bool,
        upload_filename: &str,
        file_bytes: &[u8],
    ) -> Result<StaticSiteDeployResponse, DriverError> {
        let slug = validate_site_slug(name).map_err(DriverError::Validation)?;
        let clean_host = validate_site_hostname(hostname).map_err(DriverError::Validation)?;
        let lower_up = upload_filename.trim().to_ascii_lowercase();
        let is_zip = lower_up.ends_with(".zip");
        let is_html = lower_up.ends_with(".html") || lower_up.ends_with(".htm");
        if !is_zip && !is_html {
            return Err(DriverError::Validation(
                "Berkas unggahan situs harus berupa arsip .zip atau berkas .html.".to_string(),
            ));
        }
        if file_bytes.is_empty() {
            return Err(DriverError::Validation(
                "Berkas unggahan situs tidak boleh kosong.".to_string(),
            ));
        }

        let base_sites_dir = self
            .demo_sites_dir
            .as_ref()
            .map(|d| d.path().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("poco-panel-demo-sites"));
        fs::create_dir_all(&base_sites_dir)
            .map_err(|e| DriverError::Execution(format!("Gagal menyiapkan folder sites demo: {e}")))?;

        let staging = tempfile::Builder::new()
            .prefix(&format!(".staging-{slug}-"))
            .tempdir_in(&base_sites_dir)
            .map_err(|e| DriverError::Execution(format!("Gagal membuat folder staging: {e}")))?;

        let extracted_files = if is_zip {
            archive::extract_zip_bytes(file_bytes, staging.path(), true)
                .map_err(map_archive_err)?
                .extracted_files
        } else {
            fs::write(staging.path().join("index.html"), file_bytes)
                .map_err(|e| DriverError::Execution(format!("Gagal menyimpan index.html: {e}")))?;
            1
        };

        let target_dir = base_sites_dir.join(&slug);
        if target_dir.exists() {
            let _ = fs::remove_dir_all(&target_dir);
        }
        let staged_path = staging.keep();
        if let Err(e) = fs::rename(&staged_path, &target_dir) {
            let _ = fs::remove_dir_all(&staged_path);
            return Err(DriverError::Execution(format!(
                "Gagal memindahkan hasil deploy situs: {e}"
            )));
        }

        let mut st = self.state.lock().unwrap();
        let mut caddy_reloaded = false;
        if !clean_host.is_empty() {
            let updated_cf = upsert_caddyfile_site_block(&st.caddyfile, &clean_host, &slug, spa);
            validate_caddyfile_content(&updated_cf).map_err(DriverError::Validation)?;
            st.caddyfile = updated_cf;
            caddy_reloaded = st.caddy_running;
            st.logs.entry("caddy".to_string()).or_default().push(format!(
                "{} [INFO] Static site '{slug}' ({clean_host}, spa={spa}) di-deploy & Caddy di-reload (mode demo)",
                now_iso()
            ));
        }

        if let Some(existing) = st.sites.iter_mut().find(|s| s.name == slug) {
            existing.files_count = extracted_files;
        } else {
            st.sites.push(HostingSiteInfo {
                name: slug.clone(),
                files_count: extracted_files,
            });
            st.sites.sort_by(|a, b| a.name.cmp(&b.name));
        }

        let cloudflare_hint = if clean_host.is_empty() {
            format!(
                "Situs tersimpan di /srv/sites/{slug}. Tambahkan domain di Caddyfile dan arahkan Cloudflare Tunnel ke http://caddy:80."
            )
        } else {
            format!(
                "Tambahkan Public Hostname '{clean_host}' -> Service 'http://caddy:80' di Cloudflare Zero Trust Tunnel."
            )
        };

        Ok(StaticSiteDeployResponse {
            ok: true,
            site_name: slug.clone(),
            hostname: clean_host.clone(),
            spa,
            extracted_files,
            caddy_reloaded,
            cloudflare_hint,
            message: if clean_host.is_empty() {
                format!("[DEMO] Situs '{slug}' berhasil di-deploy ({extracted_files} berkas).")
            } else {
                format!(
                    "[DEMO] Situs '{slug}' ({clean_host}) berhasil di-deploy ({extracted_files} berkas) dan Caddyfile diperbarui."
                )
            },
        })
    }

    fn get_hosting_analytics(
        &self,
        range: &str,
        host: &str,
        include_bots: bool,
    ) -> HostingAnalyticsResponse {
        let (logging_enabled, cleared) = {
            let st = self.state.lock().unwrap();
            (st.analytics_logging_enabled, st.analytics_cleared)
        };
        if cleared {
            crate::analytics::empty_analytics(
                range,
                host,
                include_bots,
                logging_enabled,
                true,
                "/home/server/stacks/homeserver/caddy/data/access.log".to_string(),
            )
        } else {
            crate::analytics::build_demo_analytics(range, host, include_bots, logging_enabled)
        }
    }

    fn enable_hosting_analytics(&self) -> Result<HostingAnalyticsEnableResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        let updated = enable_caddyfile_analytics(&st.caddyfile);
        validate_caddyfile_content(&updated).map_err(DriverError::Validation)?;
        st.caddyfile = updated;
        st.analytics_logging_enabled = true;
        st.logs.entry("caddy".to_string()).or_default().push(format!(
            "{} [INFO] Snippet (poco_analytics) diaktifkan di Caddyfile & Caddy di-reload (mode demo)",
            now_iso()
        ));
        Ok(HostingAnalyticsEnableResponse {
            ok: true,
            output: "[DEMO] Snippet (poco_analytics) berhasil ditambahkan ke Caddyfile, divalidasi, dan Caddy di-reload.".to_string(),
            logging_enabled: true,
        })
    }

    fn clear_hosting_analytics(&self) -> Result<HostingAnalyticsClearResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        st.analytics_cleared = true;
        st.logs.entry("caddy".to_string()).or_default().push(format!(
            "{} [INFO] Log statistik pengunjung (/data/access.log) dikosongkan (mode demo)",
            now_iso()
        ));
        Ok(HostingAnalyticsClearResponse {
            ok: true,
            message: "[DEMO] Log statistik pengunjung berhasil dikosongkan.".to_string(),
        })
    }

    fn get_processes(&self, sort: &str) -> ProcessesResponse {
        let sort_key = if sort.eq_ignore_ascii_case("mem") {
            "mem"
        } else {
            "cpu"
        };

        let mut processes = vec![
            ProcessInfo {
                pid: 1420,
                name: "hermes-webui".to_string(),
                cpu_percent: 3.4,
                mem_mb: 312.4,
                mem_percent: 4.1,
                status: "Run".to_string(),
                cmd: "python3 -m hermes_webui --host 127.0.0.1 --port 8787".to_string(),
            },
            ProcessInfo {
                pid: 2104,
                name: "java".to_string(),
                cpu_percent: 1.8,
                mem_mb: 284.6,
                mem_percent: 3.7,
                status: "Sleep".to_string(),
                cmd: "java -Xmx384m -jar /app/Stirling-PDF.jar".to_string(),
            },
            ProcessInfo {
                pid: 1982,
                name: "node".to_string(),
                cpu_percent: 2.6,
                mem_mb: 248.2,
                mem_percent: 3.2,
                status: "Run".to_string(),
                cmd: "node --max-old-space-size=512 /usr/local/bin/n8n start".to_string(),
            },
            ProcessInfo {
                pid: 1650,
                name: "node".to_string(),
                cpu_percent: 2.1,
                mem_mb: 164.8,
                mem_percent: 2.1,
                status: "Sleep".to_string(),
                cmd: "node /app/server.js --port 20128".to_string(),
            },
            ProcessInfo {
                pid: 1511,
                name: "hermes-gateway".to_string(),
                cpu_percent: 1.1,
                mem_mb: 148.2,
                mem_percent: 1.9,
                status: "Sleep".to_string(),
                cmd: "python3 -m hermes_gateway --daemon".to_string(),
            },
            ProcessInfo {
                pid: 1120,
                name: "dockerd".to_string(),
                cpu_percent: 0.9,
                mem_mb: 96.5,
                mem_percent: 1.3,
                status: "Sleep".to_string(),
                cmd: "/usr/bin/dockerd -H fd:// --containerd=/run/containerd/containerd.sock"
                    .to_string(),
            },
            ProcessInfo {
                pid: 2215,
                name: "AdGuardHome".to_string(),
                cpu_percent: 0.8,
                mem_mb: 68.4,
                mem_percent: 0.9,
                status: "Sleep".to_string(),
                cmd: "/opt/adguardhome/AdGuardHome --no-check-update -c /opt/adguardhome/conf/AdGuardHome.yaml".to_string(),
            },
            ProcessInfo {
                pid: 2308,
                name: "vaultwarden".to_string(),
                cpu_percent: 0.4,
                mem_mb: 52.1,
                mem_percent: 0.7,
                status: "Sleep".to_string(),
                cmd: "/vaultwarden".to_string(),
            },
            ProcessInfo {
                pid: 1840,
                name: "caddy".to_string(),
                cpu_percent: 0.5,
                mem_mb: 44.3,
                mem_percent: 0.6,
                status: "Sleep".to_string(),
                cmd: "caddy run --config /etc/caddy/Caddyfile --adapter caddyfile".to_string(),
            },
            ProcessInfo {
                pid: 980,
                name: "poco-panel".to_string(),
                cpu_percent: 0.3,
                mem_mb: 18.2,
                mem_percent: 0.2,
                status: "Sleep".to_string(),
                cmd: "/usr/local/bin/poco-panel".to_string(),
            },
        ];

        if sort_key == "mem" {
            processes.sort_by(|a, b| {
                b.mem_mb
                    .total_cmp(&a.mem_mb)
                    .then_with(|| b.cpu_percent.total_cmp(&a.cpu_percent))
            });
        } else {
            processes.sort_by(|a, b| {
                b.cpu_percent
                    .total_cmp(&a.cpu_percent)
                    .then_with(|| b.mem_mb.total_cmp(&a.mem_mb))
            });
        }

        let mut containers = vec![
            ContainerStatInfo {
                name: "9router".to_string(),
                cpu_percent: 2.1,
                mem_mb: 164.8,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "48.2MB / 19.4MB".to_string(),
                pids: 16,
            },
            ContainerStatInfo {
                name: "uptime-kuma".to_string(),
                cpu_percent: 0.7,
                mem_mb: 98.4,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "14.1MB / 6.3MB".to_string(),
                pids: 14,
            },
            ContainerStatInfo {
                name: "caddy".to_string(),
                cpu_percent: 0.5,
                mem_mb: 44.3,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "126MB / 84.2MB".to_string(),
                pids: 11,
            },
            ContainerStatInfo {
                name: "cloudflared".to_string(),
                cpu_percent: 0.6,
                mem_mb: 38.6,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "132MB / 91.5MB".to_string(),
                pids: 12,
            },
            ContainerStatInfo {
                name: "n8n".to_string(),
                cpu_percent: 2.6,
                mem_mb: 248.2,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "22.5MB / 11.8MB".to_string(),
                pids: 24,
            },
            ContainerStatInfo {
                name: "adguardhome".to_string(),
                cpu_percent: 0.8,
                mem_mb: 68.4,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "64.8MB / 58.1MB".to_string(),
                pids: 19,
            },
            ContainerStatInfo {
                name: "vaultwarden".to_string(),
                cpu_percent: 0.4,
                mem_mb: 52.1,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "5.2MB / 4.9MB".to_string(),
                pids: 13,
            },
            ContainerStatInfo {
                name: "stirling-pdf".to_string(),
                cpu_percent: 1.8,
                mem_mb: 284.6,
                mem_limit_bytes: 0,
                cgroup_mem_safe: true,
                net_io: "18.9MB / 15.2MB".to_string(),
                pids: 32,
            },
        ];

        if sort_key == "mem" {
            containers.sort_by(|a, b| b.mem_mb.total_cmp(&a.mem_mb));
        } else {
            containers.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
        }

        ProcessesResponse {
            timestamp: now_iso(),
            sort: sort_key.to_string(),
            processes,
            containers,
        }
    }

    fn list_cron(&self) -> Result<CronListResponse, DriverError> {
        let st = self.state.lock().unwrap();
        Ok(CronListResponse {
            jobs: st.cron_jobs.clone(),
        })
    }

    fn add_cron(
        &self,
        schedule: &str,
        command: &str,
        enabled: bool,
    ) -> Result<CronMutateResponse, DriverError> {
        let sched = validate_cron_schedule(schedule).map_err(DriverError::Validation)?;
        let cmd = validate_cron_command(command).map_err(DriverError::Validation)?;
        let mut st = self.state.lock().unwrap();
        let occ = st
            .cron_jobs
            .iter()
            .filter(|j| j.schedule == sched && j.command == cmd)
            .count();
        let id = crontab_job_id(&sched, &cmd, occ);
        let job = build_cron_job(id, sched, cmd, enabled);
        st.cron_jobs.push(job.clone());
        Ok(CronMutateResponse {
            ok: true,
            job,
            message: "[DEMO] Jadwal cron baru berhasil ditambahkan.".to_string(),
        })
    }

    fn update_cron(
        &self,
        id: &str,
        schedule: &str,
        command: &str,
        enabled: bool,
    ) -> Result<CronMutateResponse, DriverError> {
        let sched = validate_cron_schedule(schedule).map_err(DriverError::Validation)?;
        let cmd = validate_cron_command(command).map_err(DriverError::Validation)?;
        let mut st = self.state.lock().unwrap();
        let Some(pos) = st.cron_jobs.iter().position(|j| j.id == id) else {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        };
        let occ = st
            .cron_jobs
            .iter()
            .enumerate()
            .filter(|(i, j)| *i != pos && j.schedule == sched && j.command == cmd)
            .count();
        let new_id = crontab_job_id(&sched, &cmd, occ);
        let job = build_cron_job(new_id, sched, cmd, enabled);
        st.cron_jobs[pos] = job.clone();
        Ok(CronMutateResponse {
            ok: true,
            job,
            message: "[DEMO] Jadwal cron berhasil diperbarui.".to_string(),
        })
    }

    fn toggle_cron(&self, id: &str) -> Result<CronMutateResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        let Some(job) = st.cron_jobs.iter_mut().find(|j| j.id == id) else {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        };
        job.enabled = !job.enabled;
        let updated = job.clone();
        let status_lbl = if updated.enabled {
            "diaktifkan"
        } else {
            "dinonaktifkan"
        };
        Ok(CronMutateResponse {
            ok: true,
            job: updated,
            message: format!("[DEMO] Jadwal cron berhasil {status_lbl}."),
        })
    }

    fn delete_cron(&self, id: &str) -> Result<CronDeleteResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        let Some(pos) = st.cron_jobs.iter().position(|j| j.id == id) else {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        };
        st.cron_jobs.remove(pos);
        Ok(CronDeleteResponse {
            ok: true,
            message: format!("[DEMO] Jadwal cron '{id}' berhasil dihapus."),
        })
    }

    fn run_cron(&self, id: &str) -> Result<CronRunResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        let Some(job) = st.cron_jobs.iter().find(|j| j.id == id).cloned() else {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        };
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] Menjalankan cron '{}' ({}) secara manual (mode demo)",
            now_iso(),
            job.id,
            job.script_name
        ));
        Ok(CronRunResponse {
            ok: true,
            exit_code: 0,
            output: format!(
                "[DEMO] Menjalankan '{}'...\nPerintah: {}\nStatus: Selesai sukses (exit 0).",
                job.script_name, job.command
            ),
        })
    }

    fn update_docker_service(&self, name: &str) -> Result<DockerUpdateResponse, DriverError> {
        if !is_allowed_compose_service(name) {
            return Err(DriverError::Validation(format!(
                "Layanan Docker '{name}' tidak termasuk dalam daftar compose allowlist."
            )));
        }
        let mut st = self.state.lock().unwrap();
        if let Some(c) = st.docker_state.iter_mut().find(|c| c.name == name) {
            c.state = "running".to_string();
            c.status = "Up 1 second (updated)".to_string();
        }
        st.logs.entry("poco-panel".to_string()).or_default().push(format!(
            "{} [INFO] docker compose pull && up -d '{name}' selesai (mode demo, tanpa memory cgroup limit)",
            now_iso()
        ));
        Ok(DockerUpdateResponse {
            ok: true,
            name: name.to_string(),
            output: format!(
                "[DEMO] Pulling {name} ...\n[+] Pulling 1/1 {name} Pulled\n[+] Running 1/1 Container {name} Started (Kernel 4.19 memcg-safe: unlimited)."
            ),
        })
    }

    fn prune_docker(&self) -> Result<DockerPruneResponse, DriverError> {
        let mut st = self.state.lock().unwrap();
        st.logs.entry("docker-maintenance".to_string()).or_default().push(format!(
            "[{}] docker image prune -f && docker builder prune -f --keep-storage=500MB -> reclaimed 248.6MB (mode demo)",
            now_iso()
        ));
        Ok(DockerPruneResponse {
            ok: true,
            reclaimed: "248.6MB".to_string(),
            output: "[DEMO] docker image prune -f & docker builder prune -f --keep-storage=500MB selesai.\nTotal reclaimed space: 248.6MB".to_string(),
        })
    }

    fn get_network_ports(&self) -> NetworkPortsResponse {
        let raw = vec![
            ("tcp", "0.0.0.0", 53, "AdGuardHome"),
            ("udp", "0.0.0.0", 53, "AdGuardHome"),
            ("tcp", "100.88.42.14", 2222, "sshd"),
            ("tcp", "127.0.0.1", 3000, "AdGuardHome"),
            ("tcp", "127.0.0.1", 3001, "node"),
            ("tcp", "127.0.0.1", 3080, "AdGuardHome"),
            ("tcp", "127.0.0.1", 5678, "node"),
            ("tcp", "127.0.0.1", 7777, "poco-panel"),
            ("tcp", "127.0.0.1", 8080, "caddy"),
            ("tcp", "127.0.0.1", 8082, "java"),
            ("tcp", "127.0.0.1", 8222, "vaultwarden"),
            ("tcp", "127.0.0.1", 8787, "python3"),
            ("tcp", "127.0.0.1", 20128, "node"),
        ];

        let mut ports: Vec<NetworkPortInfo> = raw
            .into_iter()
            .map(|(proto, addr, port, proc_name)| NetworkPortInfo {
                proto: proto.to_string(),
                address: addr.to_string(),
                port,
                process: proc_name.to_string(),
                known_service: map_known_port(port).to_string(),
                exposure: classify_port_exposure(addr).to_string(),
            })
            .collect();
        ports.sort_by(|a, b| a.port.cmp(&b.port).then_with(|| a.proto.cmp(&b.proto)));

        NetworkPortsResponse {
            timestamp: now_iso(),
            ports,
        }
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

    fn parse_docker_mounts(raw: &str) -> HashMap<String, PathBuf> {
        let mut map = HashMap::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((dest, src)) = trimmed.split_once('=') {
                let d = dest.trim();
                let s = src.trim();
                if !d.is_empty() && !s.is_empty() {
                    map.insert(d.to_string(), PathBuf::from(s));
                }
            }
        }
        map
    }

    fn inspect_caddy_mounts() -> HashMap<String, PathBuf> {
        let fmt = "{{range .Mounts}}{{.Destination}}={{.Source}}\n{{end}}";
        let Ok((0, out, _)) = Self::run_cmd("docker", &["inspect", "--format", fmt, "caddy"], 4)
        else {
            return HashMap::new();
        };
        Self::parse_docker_mounts(&out)
    }

    fn hosting_dir_from_mounts(mounts: &HashMap<String, PathBuf>) -> Option<PathBuf> {
        if let Some(caddyfile_src) = mounts.get("/etc/caddy/Caddyfile") {
            if let Some(hosting_dir) = caddyfile_src.parent().and_then(|p| p.parent()) {
                if hosting_dir.components().count() > 1 {
                    return Some(hosting_dir.to_path_buf());
                }
            }
        }
        if let Some(sites_src) = mounts.get("/srv/sites") {
            if let Some(hosting_dir) = sites_src.parent() {
                if hosting_dir.components().count() > 1 {
                    return Some(hosting_dir.to_path_buf());
                }
            }
        }
        None
    }

    fn caddy_data_dir_from_mounts(mounts: &HashMap<String, PathBuf>) -> Option<PathBuf> {
        mounts
            .get("/data")
            .filter(|p| !p.as_os_str().is_empty())
            .cloned()
    }

    pub fn find_hosting_dir() -> PathBuf {
        let mounts = Self::inspect_caddy_mounts();
        Self::hosting_dir_from_mounts(&mounts).unwrap_or_else(Self::find_compose_dir)
    }

    pub fn find_caddy_data_dir() -> PathBuf {
        let mounts = Self::inspect_caddy_mounts();
        if let Some(data_dir) = Self::caddy_data_dir_from_mounts(&mounts) {
            return data_dir;
        }
        let hosting_dir =
            Self::hosting_dir_from_mounts(&mounts).unwrap_or_else(Self::find_compose_dir);
        hosting_dir.join("caddy").join("data")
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
            _ => {
                if let Some(log_path) = log_file_path_for_source(source) {
                    match fs::read_to_string(&log_path) {
                        Ok(raw) => {
                            let all: Vec<String> = raw.lines().map(|l| l.to_string()).collect();
                            let start = all.len().saturating_sub(lines);
                            all[start..].to_vec()
                        }
                        Err(_) => {
                            vec![format!("File log belum tersedia: {}", log_path.display())]
                        }
                    }
                } else {
                    Vec::new()
                }
            }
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
        let hosting_dir = Self::find_hosting_dir();
        let caddyfile_path = hosting_dir.join("caddy").join("Caddyfile");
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

        let env_map = parse_env_file(&hosting_dir.join(".env"));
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

        let sites_dir = hosting_dir.join("sites");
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

        let hosting_dir = Self::find_hosting_dir();
        let caddy_dir = hosting_dir.join("caddy");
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
        let hosting_dir = Self::find_hosting_dir();
        let compose_dir = if hosting_dir.join("docker-compose.yml").is_file() {
            hosting_dir
        } else {
            Self::find_compose_dir()
        };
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

    fn download_backup(&self, filename: &str) -> Result<BackupDownload, DriverError> {
        let (valid_name, canon_path) = Self::resolve_live_backup_path(filename)?;
        let meta = fs::metadata(&canon_path)
            .map_err(|e| DriverError::Execution(format!("Gagal membaca metadata backup: {e}")))?;
        let file = fs::File::open(&canon_path)
            .map_err(|e| DriverError::Execution(format!("Gagal membuka arsip backup: {e}")))?;
        let content_type = if valid_name.to_ascii_lowercase().ends_with(".zip") {
            "application/zip"
        } else {
            "application/gzip"
        };
        Ok(BackupDownload::File {
            file,
            size_bytes: meta.len(),
            content_type,
            filename: valid_name,
        })
    }

    fn inspect_backup(&self, filename: &str) -> Result<BackupInspectResponse, DriverError> {
        let (valid_name, canon_path) = Self::resolve_live_backup_path(filename)?;
        let summary =
            archive::inspect_archive_file(&canon_path, MAX_INSPECT_ENTRIES).map_err(map_archive_err)?;
        Ok(BackupInspectResponse {
            filename: valid_name,
            size_bytes: summary.size_bytes,
            total_entries: summary.total_entries,
            truncated: summary.truncated,
            entries: summary.entries,
        })
    }

    fn deploy_static_site(
        &self,
        name: &str,
        hostname: &str,
        spa: bool,
        upload_filename: &str,
        file_bytes: &[u8],
    ) -> Result<StaticSiteDeployResponse, DriverError> {
        let slug = validate_site_slug(name).map_err(DriverError::Validation)?;
        let clean_host = validate_site_hostname(hostname).map_err(DriverError::Validation)?;
        let lower_up = upload_filename.trim().to_ascii_lowercase();
        let is_zip = lower_up.ends_with(".zip");
        let is_html = lower_up.ends_with(".html") || lower_up.ends_with(".htm");
        if !is_zip && !is_html {
            return Err(DriverError::Validation(
                "Berkas unggahan situs harus berupa arsip .zip atau berkas .html.".to_string(),
            ));
        }
        if file_bytes.is_empty() {
            return Err(DriverError::Validation(
                "Berkas unggahan situs tidak boleh kosong.".to_string(),
            ));
        }

        let hosting_dir = Self::find_hosting_dir();
        let sites_dir = hosting_dir.join("sites");
        fs::create_dir_all(&sites_dir)
            .map_err(|e| DriverError::Execution(format!("Gagal membuat folder sites: {e}")))?;
        let canonical_sites = fs::canonicalize(&sites_dir)
            .map_err(|e| DriverError::Execution(format!("Gagal memverifikasi folder sites: {e}")))?;

        let staging = tempfile::Builder::new()
            .prefix(&format!(".staging-{slug}-"))
            .tempdir_in(&canonical_sites)
            .map_err(|e| DriverError::Execution(format!("Gagal membuat folder staging: {e}")))?;

        let extracted_files = if is_zip {
            archive::extract_zip_bytes(file_bytes, staging.path(), true)
                .map_err(map_archive_err)?
                .extracted_files
        } else {
            fs::write(staging.path().join("index.html"), file_bytes)
                .map_err(|e| DriverError::Execution(format!("Gagal menyimpan index.html: {e}")))?;
            1
        };

        let target_dir = canonical_sites.join(&slug);
        if target_dir.exists() {
            fs::remove_dir_all(&target_dir).map_err(|e| {
                DriverError::Execution(format!("Gagal mengganti direktori situs lama: {e}"))
            })?;
        }
        let staged_path = staging.keep();
        if let Err(e) = fs::rename(&staged_path, &target_dir) {
            let _ = fs::remove_dir_all(&staged_path);
            return Err(DriverError::Execution(format!(
                "Gagal memindahkan direktori situs baru: {e}"
            )));
        }

        let mut caddy_reloaded = false;
        if !clean_host.is_empty() {
            let caddyfile_path = hosting_dir.join("caddy").join("Caddyfile");
            let existing = fs::read_to_string(&caddyfile_path).unwrap_or_default();
            let updated_cf = upsert_caddyfile_site_block(&existing, &clean_host, &slug, spa);
            validate_caddyfile_content(&updated_cf).map_err(DriverError::Validation)?;
            let save_res = self.save_caddyfile(&updated_cf)?;
            caddy_reloaded = save_res.ok;
        }

        let cloudflare_hint = if clean_host.is_empty() {
            format!(
                "Situs tersimpan di /srv/sites/{slug}. Tambahkan domain di Caddyfile dan arahkan Cloudflare Tunnel ke http://caddy:80."
            )
        } else {
            format!(
                "Tambahkan Public Hostname '{clean_host}' -> Service 'http://caddy:80' di Cloudflare Zero Trust Tunnel."
            )
        };

        Ok(StaticSiteDeployResponse {
            ok: true,
            site_name: slug.clone(),
            hostname: clean_host.clone(),
            spa,
            extracted_files,
            caddy_reloaded,
            cloudflare_hint,
            message: if clean_host.is_empty() {
                format!("Situs '{slug}' berhasil di-deploy ({extracted_files} berkas).")
            } else {
                format!(
                    "Situs '{slug}' ({clean_host}) berhasil di-deploy ({extracted_files} berkas) dan Caddyfile diperbarui."
                )
            },
        })
    }

    fn get_hosting_analytics(
        &self,
        range: &str,
        host: &str,
        include_bots: bool,
    ) -> HostingAnalyticsResponse {
        let env_log = std::env::var("POCO_PANEL_CADDY_LOG")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        let mounts = Self::inspect_caddy_mounts();
        let hosting_dir =
            Self::hosting_dir_from_mounts(&mounts).unwrap_or_else(Self::find_compose_dir);
        let caddyfile_path = hosting_dir.join("caddy").join("Caddyfile");
        let caddyfile = fs::read_to_string(&caddyfile_path).unwrap_or_default();
        let logging_enabled = caddyfile_has_analytics(&caddyfile);

        let primary_log = env_log.unwrap_or_else(|| {
            Self::caddy_data_dir_from_mounts(&mounts)
                .unwrap_or_else(|| hosting_dir.join("caddy").join("data"))
                .join("access.log")
        });

        let log_paths = crate::analytics::collect_caddy_log_paths(&primary_log);
        crate::analytics::analyze_caddy_logs(
            &log_paths,
            range,
            host,
            include_bots,
            logging_enabled,
            primary_log.to_string_lossy().to_string(),
        )
    }

    fn enable_hosting_analytics(&self) -> Result<HostingAnalyticsEnableResponse, DriverError> {
        let hosting_dir = Self::find_hosting_dir();
        let caddyfile_path = hosting_dir.join("caddy").join("Caddyfile");
        let existing = fs::read_to_string(&caddyfile_path).map_err(|_| {
            DriverError::Validation(format!(
                "Caddyfile belum ditemukan di {}.",
                caddyfile_path.display()
            ))
        })?;
        if existing.trim().is_empty() {
            return Err(DriverError::Validation(
                "Caddyfile kosong. Simpan konfigurasi dasar terlebih dahulu.".to_string(),
            ));
        }

        let updated = enable_caddyfile_analytics(&existing);
        validate_caddyfile_content(&updated).map_err(DriverError::Validation)?;
        let save_res = self.save_caddyfile(&updated)?;
        let logging_enabled = caddyfile_has_analytics(&updated);

        Ok(HostingAnalyticsEnableResponse {
            ok: save_res.ok,
            output: save_res.output,
            logging_enabled,
        })
    }

    fn clear_hosting_analytics(&self) -> Result<HostingAnalyticsClearResponse, DriverError> {
        let env_log = std::env::var("POCO_PANEL_CADDY_LOG")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let is_env_override = env_log.is_some();

        let primary_log = env_log.unwrap_or_else(|| Self::find_caddy_data_dir().join("access.log"));
        let log_paths = crate::analytics::collect_caddy_log_paths(&primary_log);

        let mut host_err: Option<String> = None;
        for path in &log_paths {
            if *path == primary_log {
                if let Err(e) = fs::write(path, b"") {
                    host_err = Some(format!("Gagal mengosongkan {}: {e}", path.display()));
                }
            } else if let Err(e) = fs::remove_file(path) {
                host_err = Some(format!("Gagal menghapus {}: {e}", path.display()));
            }
        }

        if let Some(err_msg) = host_err {
            if is_env_override {
                return Err(DriverError::Execution(err_msg));
            }
            // Fallback for root-owned /data/access.log created by caddy:2-alpine container
            match Self::run_cmd(
                "docker",
                &[
                    "exec",
                    "caddy",
                    "sh",
                    "-c",
                    "rm -f /data/access-*.log && (: > /data/access.log)",
                ],
                10,
            ) {
                Ok((0, _, _)) => {}
                Ok((_, out, err)) => {
                    return Err(DriverError::Execution(format!(
                        "{err_msg} (fallback docker exec gagal: {})",
                        format!("{out}{err}").trim()
                    )));
                }
                Err(e) => {
                    return Err(DriverError::Execution(format!("{err_msg} ({e})")));
                }
            }
        }

        if !is_env_override {
            let containers = Self::read_docker_containers();
            let caddy_running = containers
                .iter()
                .any(|c| c.name == "caddy" && c.state == "running");
            if caddy_running {
                let _ = self.reload_caddy();
            }
        }

        Ok(HostingAnalyticsClearResponse {
            ok: true,
            message: "Log statistik pengunjung berhasil dikosongkan.".to_string(),
        })
    }

    fn get_processes(&self, sort: &str) -> ProcessesResponse {
        let sort_key = if sort.eq_ignore_ascii_case("mem") {
            "mem"
        } else {
            "cpu"
        };

        let mut processes: Vec<ProcessInfo> = {
            let mut sys = self.sys.lock().unwrap();
            sys.refresh_memory();
            sys.refresh_processes(ProcessesToUpdate::All, true);
            let total_mem = sys.total_memory().max(1) as f64;

            sys.processes()
                .iter()
                .map(|(pid, proc_)| {
                    let name = proc_.name().to_string_lossy().to_string();
                    let mem_bytes = proc_.memory() as f64;
                    let mem_mb = ((mem_bytes / (1024.0 * 1024.0)) * 10.0).round() / 10.0;
                    let mem_percent = ((mem_bytes / total_mem) * 1000.0).round() / 10.0;
                    let cpu_percent = (proc_.cpu_usage() as f64 * 10.0).round() / 10.0;
                    let raw_cmd = if proc_.cmd().is_empty() {
                        name.clone()
                    } else {
                        proc_
                            .cmd()
                            .iter()
                            .map(|s| s.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    let cmd = redact_sensitive_cmd(&raw_cmd);

                    ProcessInfo {
                        pid: pid.as_u32(),
                        name,
                        cpu_percent,
                        mem_mb,
                        mem_percent,
                        status: format!("{:?}", proc_.status()),
                        cmd,
                    }
                })
                .collect()
        };

        if sort_key == "mem" {
            processes.sort_by(|a, b| {
                b.mem_mb
                    .total_cmp(&a.mem_mb)
                    .then_with(|| b.cpu_percent.total_cmp(&a.cpu_percent))
                    .then_with(|| a.pid.cmp(&b.pid))
            });
        } else {
            processes.sort_by(|a, b| {
                b.cpu_percent
                    .total_cmp(&a.cpu_percent)
                    .then_with(|| b.mem_mb.total_cmp(&a.mem_mb))
                    .then_with(|| a.pid.cmp(&b.pid))
            });
        }
        processes.truncate(12);

        let mut containers = Self::read_docker_container_stats();
        if sort_key == "mem" {
            containers.sort_by(|a, b| b.mem_mb.total_cmp(&a.mem_mb));
        } else {
            containers.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
        }

        ProcessesResponse {
            timestamp: now_iso(),
            sort: sort_key.to_string(),
            processes,
            containers,
        }
    }

    fn list_cron(&self) -> Result<CronListResponse, DriverError> {
        let doc = Self::read_crontab_doc()?;
        Ok(CronListResponse { jobs: doc.jobs() })
    }

    fn add_cron(
        &self,
        schedule: &str,
        command: &str,
        enabled: bool,
    ) -> Result<CronMutateResponse, DriverError> {
        let sched = validate_cron_schedule(schedule).map_err(DriverError::Validation)?;
        let cmd = validate_cron_command(command).map_err(DriverError::Validation)?;
        let mut doc = Self::read_crontab_doc()?;
        doc.lines.push(CrontabEntryLine::Job {
            id: String::new(),
            schedule: sched,
            command: cmd,
            enabled,
        });
        doc.recalculate_ids();
        Self::write_crontab_doc(&doc)?;
        let job = doc.jobs().pop().ok_or_else(|| {
            DriverError::Execution("Gagal membaca jadwal cron yang baru ditambahkan.".to_string())
        })?;
        Ok(CronMutateResponse {
            ok: true,
            job,
            message: "Jadwal cron baru berhasil ditambahkan.".to_string(),
        })
    }

    fn update_cron(
        &self,
        id: &str,
        schedule: &str,
        command: &str,
        enabled: bool,
    ) -> Result<CronMutateResponse, DriverError> {
        let sched = validate_cron_schedule(schedule).map_err(DriverError::Validation)?;
        let cmd = validate_cron_command(command).map_err(DriverError::Validation)?;
        let mut doc = Self::read_crontab_doc()?;
        let mut target_idx = None;
        for (i, line) in doc.lines.iter_mut().enumerate() {
            if let CrontabEntryLine::Job {
                id: curr_id,
                schedule: curr_sched,
                command: curr_cmd,
                enabled: curr_en,
            } = line
            {
                if curr_id == id {
                    *curr_sched = sched.clone();
                    *curr_cmd = cmd.clone();
                    *curr_en = enabled;
                    target_idx = Some(i);
                    break;
                }
            }
        }
        let Some(idx) = target_idx else {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        };
        doc.recalculate_ids();
        Self::write_crontab_doc(&doc)?;
        let job = match &doc.lines[idx] {
            CrontabEntryLine::Job {
                id,
                schedule,
                command,
                enabled,
            } => build_cron_job(id.clone(), schedule.clone(), command.clone(), *enabled),
            _ => unreachable!(),
        };
        Ok(CronMutateResponse {
            ok: true,
            job,
            message: "Jadwal cron berhasil diperbarui.".to_string(),
        })
    }

    fn toggle_cron(&self, id: &str) -> Result<CronMutateResponse, DriverError> {
        let mut doc = Self::read_crontab_doc()?;
        let mut updated: Option<CronJob> = None;
        for line in &mut doc.lines {
            if let CrontabEntryLine::Job {
                id: curr_id,
                schedule,
                command,
                enabled,
            } = line
            {
                if curr_id == id {
                    *enabled = !*enabled;
                    updated = Some(build_cron_job(
                        curr_id.clone(),
                        schedule.clone(),
                        command.clone(),
                        *enabled,
                    ));
                    break;
                }
            }
        }
        let Some(job) = updated else {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        };
        Self::write_crontab_doc(&doc)?;
        let lbl = if job.enabled {
            "diaktifkan"
        } else {
            "dinonaktifkan"
        };
        Ok(CronMutateResponse {
            ok: true,
            job,
            message: format!("Jadwal cron berhasil {lbl}."),
        })
    }

    fn delete_cron(&self, id: &str) -> Result<CronDeleteResponse, DriverError> {
        let mut doc = Self::read_crontab_doc()?;
        let before = doc.lines.len();
        doc.lines.retain(|l| match l {
            CrontabEntryLine::Job { id: curr_id, .. } => curr_id != id,
            CrontabEntryLine::Raw(_) => true,
        });
        if doc.lines.len() == before {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        }
        Self::write_crontab_doc(&doc)?;
        Ok(CronDeleteResponse {
            ok: true,
            message: format!("Jadwal cron '{id}' berhasil dihapus."),
        })
    }

    fn run_cron(&self, id: &str) -> Result<CronRunResponse, DriverError> {
        let doc = Self::read_crontab_doc()?;
        let Some(job) = doc.jobs().into_iter().find(|j| j.id == id) else {
            return Err(DriverError::NotFound(format!(
                "Jadwal cron '{id}' tidak ditemukan."
            )));
        };
        // Security: execute ONLY the command already registered in crontab (never from request body)
        match Self::run_cmd("bash", &["-c", &job.command], 30) {
            Ok((code, out, err)) => {
                let combined = format!("{out}{err}").trim().to_string();
                Ok(CronRunResponse {
                    ok: code == 0,
                    exit_code: code,
                    output: if combined.is_empty() {
                        format!("Perintah selesai dengan exit code {code}.")
                    } else {
                        combined
                    },
                })
            }
            Err(e) => Ok(CronRunResponse {
                ok: false,
                exit_code: -1,
                output: e.to_string(),
            }),
        }
    }

    fn update_docker_service(&self, name: &str) -> Result<DockerUpdateResponse, DriverError> {
        if !is_allowed_compose_service(name) {
            return Err(DriverError::Validation(format!(
                "Layanan Docker '{name}' tidak termasuk dalam daftar compose allowlist."
            )));
        }
        let compose_dir = Self::find_compose_dir_for_service(name);
        let compose_file = compose_dir.join("docker-compose.yml");
        let cf = compose_file.to_string_lossy().to_string();

        // Kernel 4.19 safety rule: NEVER pass --memory or cgroup memory limits when recreating containers!
        let pull_args = [
            "compose",
            "-f",
            &cf,
            "--profile",
            "hosting",
            "--profile",
            "automation",
            "--profile",
            "homelab",
            "pull",
            name,
        ];
        let (pull_code, pull_out, pull_err) = Self::run_cmd("docker", &pull_args, 300)?;
        let pull_combined = format!("{pull_out}{pull_err}").trim().to_string();
        if pull_code != 0 {
            return Ok(DockerUpdateResponse {
                ok: false,
                name: name.to_string(),
                output: pull_combined,
            });
        }

        let up_args = [
            "compose",
            "-f",
            &cf,
            "--profile",
            "hosting",
            "--profile",
            "automation",
            "--profile",
            "homelab",
            "up",
            "-d",
            name,
        ];
        let (up_code, up_out, up_err) = Self::run_cmd("docker", &up_args, 300)?;
        let up_combined = format!("{up_out}{up_err}").trim().to_string();
        let output = if pull_combined.is_empty() {
            up_combined
        } else if up_combined.is_empty() {
            pull_combined
        } else {
            format!("{pull_combined}\n{up_combined}")
        };

        Ok(DockerUpdateResponse {
            ok: up_code == 0,
            name: name.to_string(),
            output,
        })
    }

    fn prune_docker(&self) -> Result<DockerPruneResponse, DriverError> {
        let (c1, o1, e1) = Self::run_cmd("docker", &["image", "prune", "-f"], 90)?;
        let (c2, o2, e2) = Self::run_cmd(
            "docker",
            &["builder", "prune", "-f", "--keep-storage=500MB"],
            90,
        )?;
        let combined = format!("{o1}{e1}\n{o2}{e2}").trim().to_string();
        let reclaimed = parse_docker_reclaimed(&combined);
        Ok(DockerPruneResponse {
            ok: c1 == 0 && c2 == 0,
            reclaimed,
            output: combined,
        })
    }

    fn get_network_ports(&self) -> NetworkPortsResponse {
        let output = match Self::run_cmd("ss", &["-tulnp"], 5) {
            Ok((0, out, _)) if !out.trim().is_empty() => out,
            _ => Self::run_cmd("ss", &["-tuln"], 5)
                .map(|(_, out, _)| out)
                .unwrap_or_default(),
        };
        NetworkPortsResponse {
            timestamp: now_iso(),
            ports: parse_ss_output(&output),
        }
    }
}

impl LiveSystemDriver {
    fn resolve_live_backup_path(filename: &str) -> Result<(String, PathBuf), DriverError> {
        let valid_name = validate_backup_filename(filename).map_err(DriverError::Validation)?;
        let backups_dir = home_dir().join("backups");
        let canonical_dir = fs::canonicalize(&backups_dir).map_err(|_| {
            DriverError::NotFound(format!("Arsip backup '{valid_name}' tidak ditemukan."))
        })?;
        let candidate = canonical_dir.join(&valid_name);
        let sym_meta = fs::symlink_metadata(&candidate).map_err(|_| {
            DriverError::NotFound(format!("Arsip backup '{valid_name}' tidak ditemukan."))
        })?;
        if sym_meta.file_type().is_symlink() {
            return Err(DriverError::Forbidden(
                "Symlink di dalam direktori backup ditolak demi keamanan.".to_string(),
            ));
        }
        let canon = fs::canonicalize(&candidate).map_err(|_| {
            DriverError::NotFound(format!("Arsip backup '{valid_name}' tidak ditemukan."))
        })?;
        if !canon.starts_with(&canonical_dir) || !canon.is_file() {
            return Err(DriverError::Forbidden(
                "Akses arsip backup di luar direktori backup ditolak.".to_string(),
            ));
        }
        Ok((valid_name, canon))
    }

    fn find_compose_dir_for_service(service_name: &str) -> PathBuf {
        let candidates = [
            home_dir().join("stacks/homeserver"),
            home_dir().join("poco-f4-homeserver/ubuntu"),
        ];
        let needle = format!("{service_name}:");
        for c in &candidates {
            let cf = c.join("docker-compose.yml");
            if let Ok(raw) = fs::read_to_string(&cf) {
                if raw.lines().any(|l| l.trim() == needle) {
                    return c.clone();
                }
            }
        }
        Self::find_compose_dir()
    }

    fn read_docker_container_stats() -> Vec<ContainerStatInfo> {
        let fmt = "{{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}\t{{.NetIO}}\t{{.PIDs}}";
        let Ok((0, out, _)) = Self::run_cmd("docker", &["stats", "--no-stream", "--format", fmt], 8)
        else {
            return Vec::new();
        };

        let mut rows: Vec<(String, f64, f64, String, u32)> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 5 {
                continue;
            }
            let name = parts[0].trim().trim_start_matches('/').to_string();
            if name.is_empty() {
                continue;
            }
            let cpu_percent = parts[1]
                .trim()
                .trim_end_matches('%')
                .parse::<f64>()
                .unwrap_or(0.0);
            let mem_mb = parse_docker_mem_mb(parts[2]);
            let net_io = parts[3].trim().to_string();
            let pids = parts[4].trim().parse::<u32>().unwrap_or(0);
            names.push(name.clone());
            rows.push((
                name,
                (cpu_percent * 10.0).round() / 10.0,
                mem_mb,
                net_io,
                pids,
            ));
        }

        // Fetch exact HostConfig.Memory via `docker inspect` to verify Kernel 4.19 memcg safety
        let mut mem_limits: HashMap<String, u64> = HashMap::new();
        if !names.is_empty() {
            let mut inspect_args: Vec<&str> =
                vec!["inspect", "--format", "{{.Name}}\t{{.HostConfig.Memory}}"];
            for n in &names {
                inspect_args.push(n.as_str());
            }
            if let Ok((0, inspect_out, _)) = Self::run_cmd("docker", &inspect_args, 6) {
                for line in inspect_out.lines() {
                    if let Some((raw_n, raw_m)) = line.split_once('\t') {
                        let clean_name = raw_n.trim().trim_start_matches('/').to_string();
                        if let Ok(limit) = raw_m.trim().parse::<u64>() {
                            mem_limits.insert(clean_name, limit);
                        }
                    }
                }
            }
        }

        rows.into_iter()
            .map(|(name, cpu_percent, mem_mb, net_io, pids)| {
                let mem_limit_bytes = mem_limits.get(&name).copied().unwrap_or(0);
                ContainerStatInfo {
                    name,
                    cpu_percent,
                    mem_mb,
                    mem_limit_bytes,
                    cgroup_mem_safe: mem_limit_bytes == 0,
                    net_io,
                    pids,
                }
            })
            .collect()
    }

    fn read_crontab_doc() -> Result<CrontabDoc, DriverError> {
        let (code, out, err) = Self::run_cmd("crontab", &["-l"], 5)?;
        if code != 0 {
            let lower = err.to_ascii_lowercase();
            if lower.contains("no crontab for") {
                return Ok(CrontabDoc { lines: Vec::new() });
            }
            return Err(DriverError::Execution(format!(
                "Gagal membaca crontab: {}",
                err.trim()
            )));
        }
        Ok(CrontabDoc::parse(&out))
    }

    fn write_crontab_doc(doc: &CrontabDoc) -> Result<(), DriverError> {
        let body = doc.to_crontab_string();
        let mut child = Command::new("crontab")
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| DriverError::Execution(format!("Gagal menjalankan crontab: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(body.as_bytes()).map_err(|e| {
                DriverError::Execution(format!("Gagal menulis crontab ke stdin: {e}"))
            })?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| DriverError::Execution(format!("Gagal menyimpan crontab: {e}")))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(DriverError::Execution(format!(
                "crontab menolak perubahan: {err}"
            )));
        }
        Ok(())
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redact_sensitive_cmd_flags() {
        let raw = "cloudflared tunnel run --token eySecret123 PASSWORD=hunter2 MY_API_KEY=sk-999 -H Bearer jwtTokenXYZ --password=abc";
        let clean = redact_sensitive_cmd(raw);
        assert!(!clean.contains("eySecret123"), "token leaked: {clean}");
        assert!(!clean.contains("hunter2"), "password leaked: {clean}");
        assert!(!clean.contains("sk-999"), "api key leaked: {clean}");
        assert!(!clean.contains("jwtTokenXYZ"), "bearer leaked: {clean}");
        assert!(!clean.contains("=abc"), "--password= leaked: {clean}");
        assert!(clean.contains("--token [REDACTED]"));
        assert!(clean.contains("PASSWORD=[REDACTED]"));
        assert!(clean.contains("MY_API_KEY=[REDACTED]"));
        assert!(clean.contains("Bearer [REDACTED]"));
    }

    #[test]
    fn test_parse_ss_output_and_port_exposure() {
        let sample = concat!(
            "Netid State  Recv-Q Send-Q Local Address:Port Peer Address:Port Process\n",
            "udp   UNCONN 0      0      0.0.0.0:53         0.0.0.0:*         users:((\"AdGuardHome\",pid=420,fd=12))\n",
            "tcp   LISTEN 0      128    127.0.0.1:7777     0.0.0.0:*         users:((\"poco-panel\",pid=101,fd=7))\n",
            "tcp   LISTEN 0      128    100.88.42.14:2222  0.0.0.0:*         users:((\"sshd\",pid=55,fd=3))\n",
            "tcp   LISTEN 0      128    [::1]:20128        [::]:*            users:((\"node\",pid=88,fd=9))\n",
        );
        let parsed = parse_ss_output(sample);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].port, 53);
        assert_eq!(parsed[0].known_service, "AdGuard Home DNS");
        assert_eq!(parsed[0].exposure, "public");
        assert_eq!(parsed[0].process, "AdGuardHome");

        assert_eq!(parsed[1].port, 2222);
        assert_eq!(parsed[1].exposure, "lan");
        assert_eq!(parsed[1].known_service, "OpenSSH Server");

        assert_eq!(parsed[2].port, 7777);
        assert_eq!(parsed[2].exposure, "local");
        assert_eq!(parsed[2].known_service, "POCO Panel");

        assert_eq!(parsed[3].port, 20128);
        assert_eq!(parsed[3].exposure, "local");
        assert_eq!(parsed[3].known_service, "9Router AI Gateway");
    }

    #[test]
    fn test_crontab_doc_preserves_comments_env_and_disabled_jobs() {
        let raw = concat!(
            "# Header comment\n",
            "PATH=/usr/local/bin:/usr/bin:/bin\n",
            "0 3 * * * /home/server/scripts/backup-homeserver.sh >> /home/server/logs/backup.log 2>&1\n",
            "# [DISABLED] */10 * * * * /home/server/scripts/battery-watchdog.sh\n",
        );
        let doc = CrontabDoc::parse(raw);
        let jobs = doc.jobs();
        assert_eq!(jobs.len(), 2);
        assert!(jobs[0].enabled);
        assert_eq!(jobs[0].script_name, "backup-homeserver.sh");
        assert!(!jobs[1].enabled);
        assert_eq!(jobs[1].script_name, "battery-watchdog.sh");

        let rendered = doc.to_crontab_string();
        assert!(rendered.contains("# Header comment\n"));
        assert!(rendered.contains("PATH=/usr/local/bin:/usr/bin:/bin\n"));
        assert!(rendered.contains("# [DISABLED] */10 * * * * /home/server/scripts/battery-watchdog.sh\n"));
    }

    #[test]
    fn test_docker_mem_and_reclaimed_parsers() {
        assert_eq!(parse_docker_mem_mb("145.6MiB / 7.5GiB"), 145.6);
        assert_eq!(parse_docker_mem_mb("1.5GiB / 7.5GiB"), 1536.0);
        assert_eq!(parse_docker_mem_mb("512KiB / 7.5GiB"), 0.5);

        let prune_out = "Deleted Images:\nTotal reclaimed space: 184.2MB\nTotal: 64.4MB\n";
        assert_eq!(parse_docker_reclaimed(prune_out), "184.2MB + 64.4MB");
    }

    #[test]
    fn test_parse_caddy_docker_mounts_derives_hosting_and_data_dirs() {
        let sample = concat!(
            "/etc/caddy/Caddyfile=/home/server/poco-f4-homeserver/ubuntu/caddy/Caddyfile\n",
            "/data=/home/server/poco-f4-homeserver/ubuntu/caddy/data\n",
            "/config=/home/server/poco-f4-homeserver/ubuntu/caddy/config\n",
            "/srv/sites=/home/server/poco-f4-homeserver/ubuntu/sites\n",
        );
        let mounts = LiveSystemDriver::parse_docker_mounts(sample);
        assert_eq!(
            LiveSystemDriver::hosting_dir_from_mounts(&mounts),
            Some(PathBuf::from("/home/server/poco-f4-homeserver/ubuntu"))
        );
        assert_eq!(
            LiveSystemDriver::caddy_data_dir_from_mounts(&mounts),
            Some(PathBuf::from(
                "/home/server/poco-f4-homeserver/ubuntu/caddy/data"
            ))
        );
    }
}
