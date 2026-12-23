use serde::{Deserialize, Serialize};
use url::Url;

pub const APP_VERSION: &str = "1.0.0";
pub const AUTH_COOKIE_NAME: &str = "poco_panel_token";

pub struct SystemdUnitMeta {
    pub name: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub const SYSTEMD_UNITS: &[SystemdUnitMeta] = &[
    SystemdUnitMeta {
        name: "hermes-webui",
        label: "Hermes WebUI",
        description: "Web Workspace & antarmuka chat Hermes Agent",
    },
    SystemdUnitMeta {
        name: "hermes-gateway",
        label: "Hermes Gateway",
        description: "Daemon gateway & orkestrasi Hermes Agent",
    },
    SystemdUnitMeta {
        name: "docker",
        label: "Docker Engine",
        description: "Runtime container untuk 9Router, Uptime Kuma & hosting",
    },
    SystemdUnitMeta {
        name: "tailscaled",
        label: "Tailscale VPN",
        description: "Mesh VPN Tailnet & HTTPS Reverse Proxy",
    },
    SystemdUnitMeta {
        name: "ssh",
        label: "OpenSSH Server",
        description: "Akses terminal remote SSH",
    },
    SystemdUnitMeta {
        name: "cron",
        label: "Cron Scheduler",
        description: "Penjadwal watchdog baterai, backup & maintenance",
    },
];

pub const ALLOWED_LOG_SOURCES: &[&str] = &[
    "hermes-webui",
    "hermes-gateway",
    "9router",
    "uptime-kuma",
    "caddy",
    "cloudflared",
    "backup",
    "docker-maintenance",
    "poco-panel",
];

pub const ALLOWED_ACTIONS: &[&str] = &[
    "backup-now",
    "docker-prune",
    "update-stack",
    "hermes-doctor",
    "hermes-update",
    "reboot",
];

pub const ALLOWED_SERVICE_ACTIONS: &[&str] = &["start", "stop", "restart"];

pub fn is_allowed_systemd_unit(name: &str) -> bool {
    SYSTEMD_UNITS.iter().any(|u| u.name == name)
}

pub fn is_allowed_service_action(action: &str) -> bool {
    ALLOWED_SERVICE_ACTIONS.contains(&action)
}

pub fn is_allowed_log_source(source: &str) -> bool {
    ALLOWED_LOG_SOURCES.contains(&source)
}

pub fn is_allowed_action(action: &str) -> bool {
    ALLOWED_ACTIONS.contains(&action)
}

pub fn validate_docker_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 128 || name.starts_with('-') {
        return Err(format!("Nama container Docker tidak valid: '{name}'"));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    {
        return Err(format!("Nama container Docker tidak valid: '{name}'"));
    }
    Ok(())
}

pub fn validate_http_url(raw: &str, field_name: &str) -> Result<String, String> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return Err(format!("{field_name} tidak boleh kosong."));
    }
    if cleaned.chars().any(|c| c.is_whitespace() || (c as u32) < 32) {
        return Err(format!("{field_name} mengandung karakter tidak valid."));
    }
    let parsed = Url::parse(cleaned).map_err(|_| {
        format!("{field_name} harus menggunakan URL http:// atau https:// yang valid.")
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(format!(
            "{field_name} harus menggunakan URL http:// atau https:// yang valid."
        ));
    }
    Ok(cleaned.to_string())
}

pub fn validate_tailnet_host(raw: &str) -> Result<String, String> {
    let cleaned = raw.trim();
    if cleaned.is_empty() || cleaned.len() > 258 {
        return Err("tailnet_host tidak boleh kosong.".to_string());
    }
    let (host, port) = match cleaned.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (cleaned, None),
    };
    if host.is_empty()
        || !host.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        || !host.chars().last().is_some_and(|c| c.is_ascii_alphanumeric())
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(
            "tailnet_host harus berupa hostname valid tanpa protokol (contoh: poco-server.tailnet.ts.net)."
                .to_string(),
        );
    }
    if let Some(p) = port {
        if p.is_empty() || p.len() > 5 || !p.chars().all(|c| c.is_ascii_digit()) {
            return Err("Port pada tailnet_host tidak valid.".to_string());
        }
    }
    Ok(cleaned.to_string())
}

// ---------------------------------------------------------------------------
// Request Payloads
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct ToggleRequest {
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct ProfileRequest {
    pub profile: i32,
}

#[derive(Debug, Deserialize)]
pub struct PowerConfigRequest {
    pub resume_pct: i32,
    pub pause_pct: i32,
    pub max_temp_c: i32,
    #[serde(default)]
    pub telegram_bot_token: Option<String>,
    #[serde(default)]
    pub telegram_chat_id: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct ActionRequest {
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize)]
pub struct LinksRequest {
    #[serde(default)]
    pub tailnet_host: Option<String>,
    #[serde(default)]
    pub hermes_webui: Option<String>,
    #[serde(default)]
    pub nine_router: Option<String>,
    #[serde(default)]
    pub uptime_kuma: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LogsQuery {
    pub source: String,
    #[serde(default = "default_log_lines")]
    pub lines: i32,
}

fn default_log_lines() -> i32 {
    100
}

// ---------------------------------------------------------------------------
// Response Payloads
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub mode: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatusResponse {
    pub auth_required: bool,
    pub authenticated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthActionResponse {
    pub ok: bool,
    pub authenticated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RamInfo {
    pub used_mb: u64,
    pub total_mb: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZramInfo {
    pub used_mb: u64,
    pub total_mb: u64,
    pub percent: f64,
    pub algo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub used_gb: f64,
    pub total_gb: f64,
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkInfo {
    pub rx_mb: f64,
    pub tx_mb: f64,
    pub tailscale_ip: String,
    pub wifi_ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub capacity: i32,
    pub status: String,
    pub temp_c: f64,
    pub voltage_mv: i32,
    pub current_ma: i32,
    pub bypass_charging: bool,
    pub fast_charge: bool,
    pub ki_profile: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinksConfig {
    pub tailnet_host: String,
    pub hermes_webui: String,
    pub nine_router: String,
    pub uptime_kuma: String,
}

impl Default for LinksConfig {
    fn default() -> Self {
        Self {
            tailnet_host: "poco-server.tailnet.ts.net".to_string(),
            hermes_webui: "https://poco-server.tailnet.ts.net".to_string(),
            nine_router: "https://poco-server.tailnet.ts.net:8443".to_string(),
            uptime_kuma: "https://poco-server.tailnet.ts.net:9443".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverviewResponse {
    pub mode: String,
    pub hostname: String,
    pub uptime_seconds: u64,
    pub kernel: String,
    pub cpu_percent: f64,
    pub load_avg: [f64; 3],
    pub ram: RamInfo,
    pub zram: ZramInfo,
    pub disk: DiskInfo,
    pub network: NetworkInfo,
    pub battery: BatteryInfo,
    pub links: LinksConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerUpdateResponse {
    pub ok: bool,
    pub battery: BatteryInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerConfigResponse {
    pub resume_pct: i32,
    pub pause_pct: i32,
    pub max_temp_c: i32,
    pub telegram_configured: bool,
    pub telegram_chat_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerConfigSaveResponse {
    pub ok: bool,
    pub resume_pct: i32,
    pub pause_pct: i32,
    pub max_temp_c: i32,
    pub telegram_configured: bool,
    pub telegram_chat_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemdServiceInfo {
    pub name: String,
    pub label: String,
    pub active: bool,
    pub status: String,
    pub memory_mb: f64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerContainerInfo {
    pub name: String,
    pub image: String,
    pub status: String,
    pub state: String,
    pub ports: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServicesResponse {
    pub mode: String,
    pub systemd: Vec<SystemdServiceInfo>,
    pub docker: Vec<DockerContainerInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemdControlResponse {
    pub ok: bool,
    pub name: String,
    pub action: String,
    pub service: SystemdServiceInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerControlResponse {
    pub ok: bool,
    pub name: String,
    pub action: String,
    pub container: DockerContainerInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogsResponse {
    pub source: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub modified_iso: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupsResponse {
    pub backups: Vec<BackupEntry>,
    pub rclone_configured: bool,
    pub rclone_remote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResponse {
    pub ok: bool,
    pub action: String,
    pub output: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinksSaveResponse {
    pub ok: bool,
    pub tailnet_host: String,
    pub hermes_webui: String,
    pub nine_router: String,
    pub uptime_kuma: String,
}
