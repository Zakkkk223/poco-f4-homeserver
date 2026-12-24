use serde::{Deserialize, Serialize};
use url::Url;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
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
    "n8n",
    "adguardhome",
    "vaultwarden",
    "stirling-pdf",
    "backup",
    "docker-maintenance",
    "poco-panel",
];

pub const FORBIDDEN_CADDY_PORTS: &[&str] = &[
    "7777",
    "8787",
    "20128",
    "3001",
    "5678",
    "8222",
    "3000",
];

pub const MAX_CADDYFILE_BYTES: usize = 65_536;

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

fn strip_caddy_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match b {
            b'\\' if in_double => escaped = true,
            b'"' if !in_single => in_double = !in_double,
            b'\'' if !in_double => in_single = !in_single,
            b'#' if !in_single && !in_double => return &line[..i],
            _ => {}
        }
    }
    line
}

pub fn validate_caddyfile_content(content: &str) -> Result<(), String> {
    if content.trim().is_empty() {
        return Err("Isi Caddyfile tidak boleh kosong.".to_string());
    }
    if content.len() > MAX_CADDYFILE_BYTES {
        return Err("Ukuran Caddyfile melebihi batas maksimum 64KB.".to_string());
    }
    if content.contains('\0') {
        return Err("Isi Caddyfile mengandung karakter null tidak valid.".to_string());
    }

    for raw_line in content.lines() {
        let active = strip_caddy_comment(raw_line);
        let active_bytes = active.as_bytes();
        for (idx, &b) in active_bytes.iter().enumerate() {
            if b != b':' {
                continue;
            }
            let after = &active[idx + 1..];
            for &port in FORBIDDEN_CADDY_PORTS {
                if let Some(rest) = after.strip_prefix(port) {
                    let next_is_digit = rest
                        .as_bytes()
                        .first()
                        .is_some_and(|c| c.is_ascii_digit());
                    if !next_is_digit {
                        return Err(format!(
                            "Ditolak demi keamanan: Caddyfile tidak boleh mengarahkan reverse_proxy ke port admin privat (:{port}). Biarkan layanan admin privat (7777, 8787, 20128, 3001, 5678, 8222, 3000) hanya diakses lewat Tailscale."
                        ));
                    }
                }
            }
        }
    }

    Ok(())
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
    #[serde(default)]
    pub n8n: Option<String>,
    #[serde(default)]
    pub adguard: Option<String>,
    #[serde(default)]
    pub vaultwarden: Option<String>,
    #[serde(default)]
    pub stirling_pdf: Option<String>,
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

#[derive(Debug, Deserialize)]
pub struct MetricsQuery {
    #[serde(default)]
    pub range: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CaddyfileRequest {
    pub content: String,
}

fn deserialize_bool_lenient<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct LenientBoolVisitor;

    impl<'de> serde::de::Visitor<'de> for LenientBoolVisitor {
        type Value = bool;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a boolean or string like 'true', 'false', '1', '0'")
        }

        fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
            Ok(v)
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
            Ok(v != 0)
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
            Ok(v != 0)
        }

        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            match v.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => Ok(true),
                "" | "0" | "false" | "no" | "off" => Ok(false),
                _ => Err(E::custom(format!("nilai boolean tidak valid: '{v}'"))),
            }
        }
    }

    deserializer.deserialize_any(LenientBoolVisitor)
}

#[derive(Debug, Deserialize, Default)]
pub struct FilesListQuery {
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct FilesUploadQuery {
    #[serde(default)]
    pub path: String,
    #[serde(default, deserialize_with = "deserialize_bool_lenient")]
    pub overwrite: bool,
}

#[derive(Debug, Deserialize)]
pub struct FilesDownloadQuery {
    pub path: String,
    #[serde(default, deserialize_with = "deserialize_bool_lenient")]
    pub inline: bool,
}

#[derive(Debug, Deserialize)]
pub struct FilesPathQuery {
    pub path: String,
}

#[derive(Debug, Deserialize)]
pub struct FileContentSaveRequest {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct FileMkdirRequest {
    #[serde(default)]
    pub path: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct FileRenameRequest {
    pub path: String,
    #[serde(default)]
    pub new_name: Option<String>,
    #[serde(default)]
    pub dest_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FileDeleteRequest {
    pub paths: Vec<String>,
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

fn default_n8n_url() -> String {
    "https://poco-server.tailnet.ts.net:5443".to_string()
}

fn default_adguard_url() -> String {
    "https://poco-server.tailnet.ts.net:3443".to_string()
}

fn default_vaultwarden_url() -> String {
    "https://poco-server.tailnet.ts.net:8243".to_string()
}

fn default_stirling_pdf_url() -> String {
    "https://poco-server.tailnet.ts.net:8043".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinksConfig {
    pub tailnet_host: String,
    pub hermes_webui: String,
    pub nine_router: String,
    pub uptime_kuma: String,
    #[serde(default = "default_n8n_url")]
    pub n8n: String,
    #[serde(default = "default_adguard_url")]
    pub adguard: String,
    #[serde(default = "default_vaultwarden_url")]
    pub vaultwarden: String,
    #[serde(default = "default_stirling_pdf_url")]
    pub stirling_pdf: String,
}

impl Default for LinksConfig {
    fn default() -> Self {
        Self {
            tailnet_host: "poco-server.tailnet.ts.net".to_string(),
            hermes_webui: "https://poco-server.tailnet.ts.net".to_string(),
            nine_router: "https://poco-server.tailnet.ts.net:8443".to_string(),
            uptime_kuma: "https://poco-server.tailnet.ts.net:9443".to_string(),
            n8n: default_n8n_url(),
            adguard: default_adguard_url(),
            vaultwarden: default_vaultwarden_url(),
            stirling_pdf: default_stirling_pdf_url(),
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
    pub n8n: String,
    pub adguard: String,
    pub vaultwarden: String,
    pub stirling_pdf: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricPoint {
    pub ts: String,
    pub cpu_percent: f64,
    pub ram_percent: f64,
    pub temp_c: f64,
    pub battery_pct: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsHistoryResponse {
    pub range: String,
    pub points: Vec<MetricPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingContainerStatus {
    pub running: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingSiteInfo {
    pub name: String,
    pub files_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingStatusResponse {
    pub mode: String,
    pub caddy: HostingContainerStatus,
    pub cloudflared: HostingContainerStatus,
    pub tunnel_configured: bool,
    pub caddyfile: String,
    pub caddyfile_path: String,
    pub sites: Vec<HostingSiteInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingActionResponse {
    pub ok: bool,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingToggleResponse {
    pub ok: bool,
    pub output: String,
    pub status: HostingStatusResponse,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResponse {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub repo: String,
    pub arch: String,
    pub release_url: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateApplyResponse {
    pub ok: bool,
    pub output: String,
    pub restarting: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileBreadcrumb {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified: String,
    pub extension: String,
    pub is_text: bool,
    pub is_image: bool,
    pub permissions: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilesListResponse {
    pub root_label: String,
    pub path: String,
    pub parent: Option<String>,
    pub breadcrumbs: Vec<FileBreadcrumb>,
    pub total_dirs: usize,
    pub total_files: usize,
    pub total_size_bytes: u64,
    pub max_upload_mb: u64,
    pub entries: Vec<FileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadedFileInfo {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilesUploadResponse {
    pub ok: bool,
    pub uploaded: Vec<UploadedFileInfo>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileContentResponse {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub content: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileContentSaveResponse {
    pub ok: bool,
    pub path: String,
    pub size_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileOpResponse {
    pub ok: bool,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilesDeleteResponse {
    pub ok: bool,
    pub deleted: usize,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_caddyfile_rejects_private_admin_ports() {
        for bad in [
            ":80 {\n  reverse_proxy 127.0.0.1:7777\n}",
            ":80 {\n  reverse_proxy host.docker.internal:8787\n}",
            ":80 {\n  reverse_proxy http://9router:20128\n}",
            ":80 {\n  reverse_proxy 127.0.0.1:3001/status\n}",
            ":80 {\n  reverse_proxy n8n:5678\n}",
            ":80 {\n  reverse_proxy vaultwarden:8222\n}",
            ":80 {\n  reverse_proxy adguardhome:3000\n}",
            ":80 {\n  reverse_proxy {\n    to [::1]:7777\n  }\n}",
            ":80 {\n  reverse_proxy \"127.0.0.1:8787\"\n}",
            "",
            "   \n\t  ",
        ] {
            assert!(
                validate_caddyfile_content(bad).is_err(),
                "expected rejection for: {bad}"
            );
        }
        let oversized = "a".repeat(MAX_CADDYFILE_BYTES + 1);
        assert!(validate_caddyfile_content(&oversized).is_err());
    }

    #[test]
    fn test_caddyfile_allows_safe_configs_and_comments() {
        let valid = concat!(
            "# JANGAN proxy :7777, :8787, :20128, :3001, :5678, :8222, :3000\n",
            ":80 {\n",
            "  encode zstd gzip\n",
            "  root * /srv/sites/default\n",
            "  file_server\n",
            "}\n",
            "http://app.example.com {\n",
            "  reverse_proxy host.docker.internal:4000\n",
            "}\n",
            "http://alt.example.com {\n",
            "  reverse_proxy 127.0.0.1:30001\n",
            "}\n",
        );
        assert!(validate_caddyfile_content(valid).is_ok());
    }

    #[test]
    fn test_log_sources_allowlist_has_new_services() {
        for expected in ["n8n", "adguardhome", "vaultwarden", "stirling-pdf", "caddy", "cloudflared"] {
            assert!(is_allowed_log_source(expected));
        }
        assert!(!is_allowed_log_source("unknown-service"));
    }
}
