use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Datelike, TimeDelta, Timelike, Utc};
use serde_json::{Map, Value};
use url::Url;

use crate::models::{
    AnalyticsBreakdownStat, AnalyticsCountryStat, AnalyticsPageStat, AnalyticsRecentVisit,
    AnalyticsRefererStat, AnalyticsSeriesPoint, HostingAnalyticsResponse, HostingAnalyticsSummary,
};

/// Maximum total log bytes read across active + rolled access logs (newest bytes first).
const MAX_TOTAL_READ_BYTES: u64 = 32 * 1024 * 1024;
const MAX_RECENT_VISITORS: usize = 50;
const MAX_TOP_PAGES: usize = 10;
const MAX_TOP_COUNTRIES: usize = 10;
const MAX_TOP_REFERERS: usize = 8;

const STATIC_ASSET_EXTENSIONS: &[&str] = &[
    ".css", ".js", ".mjs", ".map", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".ico",
    ".woff", ".woff2", ".ttf", ".otf", ".eot", ".avif",
];

const BOT_PATTERNS: &[&str] = &[
    "bot",
    "crawler",
    "spider",
    "curl/",
    "wget/",
    "python-requests",
    "go-http-client",
    "headless",
    "lighthouse",
    "uptime",
    "slurp",
    "bingpreview",
    "facebookexternalhit",
    "whatsapp",
    "telegrambot",
    "discordbot",
    "applebot",
    "gptbot",
    "claudebot",
    "ahrefs",
    "semrush",
    "yandex",
    "baiduspider",
    "duckduckbot",
    "scan",
    "nikto",
    "sqlmap",
];

#[derive(Debug, Clone)]
struct ParsedVisit {
    ts: DateTime<Utc>,
    ip: String,
    country_code: String,
    country_name: String,
    host: String,
    path: String,
    status: u16,
    size: u64,
    device: &'static str,
    os: &'static str,
    browser: &'static str,
    referer: String,
    is_bot: bool,
    user_agent: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnalyticsRange {
    Hours24,
    Days7,
    Days30,
}

impl AnalyticsRange {
    fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "24h" => Self::Hours24,
            "30d" => Self::Days30,
            _ => Self::Days7,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Hours24 => "24h",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
        }
    }
}

fn id_month_short(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "Mei",
        6 => "Jun",
        7 => "Jul",
        8 => "Agu",
        9 => "Sep",
        10 => "Okt",
        11 => "Nov",
        12 => "Des",
        _ => "???",
    }
}

pub fn normalize_country_code(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_uppercase();
    if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) && trimmed != "XX" {
        trimmed
    } else {
        "--".to_string()
    }
}

pub fn country_name_for_code(code: &str) -> String {
    match code {
        "ID" => "Indonesia".to_string(),
        "SG" => "Singapura".to_string(),
        "MY" => "Malaysia".to_string(),
        "US" => "Amerika Serikat".to_string(),
        "JP" => "Jepang".to_string(),
        "AU" => "Australia".to_string(),
        "GB" => "Inggris".to_string(),
        "DE" => "Jerman".to_string(),
        "NL" => "Belanda".to_string(),
        "KR" => "Korea Selatan".to_string(),
        "FR" => "Prancis".to_string(),
        "IN" => "India".to_string(),
        "CA" => "Kanada".to_string(),
        "--" | "" => "Lokal / Tidak diketahui".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

pub fn is_static_asset(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "/favicon.ico" | "/robots.txt" | "/manifest.json"
    ) {
        return true;
    }
    STATIC_ASSET_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub fn classify_ua(ua: &str) -> (bool, &'static str, &'static str, &'static str) {
    let lower = ua.to_ascii_lowercase();
    if BOT_PATTERNS.iter().any(|pat| lower.contains(pat)) {
        return (true, "Bot", "Bot", "Bot");
    }

    let device = if lower.contains("ipad")
        || lower.contains("tablet")
        || (lower.contains("android") && !lower.contains("mobile"))
        || lower.contains("kindle")
        || lower.contains("silk/")
        || lower.contains("playbook")
    {
        "Tablet"
    } else if lower.contains("mobile")
        || lower.contains("iphone")
        || lower.contains("ipod")
        || lower.contains("android")
        || lower.contains("windows phone")
        || lower.contains("blackberry")
        || lower.contains("opera mini")
        || lower.contains("mobi")
    {
        "Mobile"
    } else {
        "Desktop"
    };

    let os = if lower.contains("android") {
        "Android"
    } else if lower.contains("iphone")
        || lower.contains("ipad")
        || lower.contains("ipod")
        || lower.contains("cpu os")
        || lower.contains("cpu iphone os")
    {
        "iOS"
    } else if lower.contains("windows") {
        "Windows"
    } else if lower.contains("mac os x") || lower.contains("macintosh") {
        "macOS"
    } else if lower.contains("linux")
        || lower.contains("x11")
        || lower.contains("ubuntu")
        || lower.contains("fedora")
        || lower.contains("cros")
    {
        "Linux"
    } else {
        "Lainnya"
    };

    let browser = if lower.contains("edg/")
        || lower.contains("edga/")
        || lower.contains("edgios/")
        || lower.contains("edge/")
    {
        "Edge"
    } else if lower.contains("opr/") || lower.contains("opera") || lower.contains("opt/") {
        "Opera"
    } else if lower.contains("samsungbrowser") {
        "Samsung"
    } else if lower.contains("firefox/") || lower.contains("fxios/") {
        "Firefox"
    } else if lower.contains("chrome/") || lower.contains("crios/") || lower.contains("chromium") {
        "Chrome"
    } else if lower.contains("safari/") {
        "Safari"
    } else {
        "Lainnya"
    };

    (false, device, os, browser)
}

pub fn normalize_referer(raw: &str, request_host: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return "Langsung (Direct)".to_string();
    }
    let parsed_host = Url::parse(trimmed)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .or_else(|| {
            Url::parse(&format!("https://{trimmed}"))
                .ok()
                .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        });
    let Some(host) = parsed_host else {
        return "Langsung (Direct)".to_string();
    };
    let clean_ref = host.strip_prefix("www.").unwrap_or(&host);
    let clean_req_owned = request_host.trim().to_ascii_lowercase();
    let clean_req = clean_req_owned
        .strip_prefix("www.")
        .unwrap_or(&clean_req_owned);

    if clean_ref.is_empty() || (!clean_req.is_empty() && clean_ref == clean_req) {
        "Langsung (Direct)".to_string()
    } else {
        clean_ref.to_string()
    }
}

fn strip_ip_or_host_port(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return rest[..end].to_string();
        }
    }
    // Single colon => host:port or IPv4:port; multiple colons without brackets => bare IPv6.
    if trimmed.matches(':').count() == 1 {
        if let Some((addr, port)) = trimmed.split_once(':') {
            if !addr.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
                return addr.to_string();
            }
        }
    }
    trimmed.to_string()
}

fn normalize_host(raw: &str) -> String {
    strip_ip_or_host_port(raw).to_ascii_lowercase()
}

fn normalize_path(raw: &str) -> String {
    let stripped = raw.split(['?', '#']).next().unwrap_or("").trim();
    if stripped.is_empty() {
        "/".to_string()
    } else {
        stripped.to_string()
    }
}

fn sanitize_ua(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect::<String>()
        .trim()
        .to_string()
}

fn get_header_ci<'a>(headers: Option<&'a Map<String, Value>>, target: &str) -> Option<&'a str> {
    let map = headers?;
    for (k, v) in map {
        if k.eq_ignore_ascii_case(target) {
            if let Some(arr) = v.as_array() {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        let t = s.trim();
                        if !t.is_empty() {
                            return Some(t);
                        }
                    }
                }
            } else if let Some(s) = v.as_str() {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t);
                }
            }
        }
    }
    None
}

fn parse_caddy_ts(val: &Value) -> Option<DateTime<Utc>> {
    if let Some(f) = val.as_f64() {
        if !f.is_finite() || f < 0.0 {
            return None;
        }
        let secs = f.trunc() as i64;
        let nanos = (f.fract() * 1_000_000_000.0).round() as u32;
        let (secs, nanos) = if nanos >= 1_000_000_000 {
            (secs.saturating_add(1), 0)
        } else {
            (secs, nanos)
        };
        return DateTime::<Utc>::from_timestamp(secs, nanos);
    }
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Some(dt.with_timezone(&Utc));
        }
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y/%m/%d %H:%M:%S") {
            return Some(naive.and_utc());
        }
    }
    None
}

fn parse_caddy_line(line: &str) -> Option<ParsedVisit> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let req = val.get("request")?.as_object()?;
    let ts = parse_caddy_ts(val.get("ts")?)?;

    let headers = req.get("headers").and_then(|h| h.as_object());

    let ip_raw = get_header_ci(headers, "cf-connecting-ip")
        .or_else(|| {
            get_header_ci(headers, "x-forwarded-for")
                .and_then(|xff| xff.split(',').next())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            req.get("remote_ip")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            req.get("client_ip")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            req.get("remote_addr")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("-");
    let ip_clean = strip_ip_or_host_port(ip_raw);
    let ip = if ip_clean.is_empty() {
        "-".to_string()
    } else {
        ip_clean
    };

    let country_code = get_header_ci(headers, "cf-ipcountry")
        .map(normalize_country_code)
        .unwrap_or_else(|| "--".to_string());
    let country_name = country_name_for_code(&country_code);

    let host = req
        .get("host")
        .and_then(|v| v.as_str())
        .map(normalize_host)
        .unwrap_or_default();

    let path = req
        .get("uri")
        .and_then(|v| v.as_str())
        .map(normalize_path)
        .unwrap_or_else(|| "/".to_string());

    let status = val
        .get("status")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .min(u16::MAX as u64) as u16;
    let size = val.get("size").and_then(|v| v.as_u64()).unwrap_or(0);

    let user_agent = get_header_ci(headers, "user-agent")
        .map(sanitize_ua)
        .unwrap_or_default();
    let (is_bot, device, os, browser) = classify_ua(&user_agent);

    let referer = get_header_ci(headers, "referer")
        .map(|r| normalize_referer(r, &host))
        .unwrap_or_else(|| "Langsung (Direct)".to_string());

    Some(ParsedVisit {
        ts,
        ip,
        country_code,
        country_name,
        host,
        path,
        status,
        size,
        device,
        os,
        browser,
        referer,
        is_bot,
        user_agent,
    })
}

/// Collects the primary Caddy access log file plus rolled sibling files (e.g. `access-*.log`),
/// ordered newest-first with `primary_log` prioritized at index 0.
pub fn collect_caddy_log_paths(primary_log: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if primary_log.is_file() {
        paths.push(primary_log.to_path_buf());
    }

    let Some(parent) = primary_log.parent() else {
        return paths;
    };
    let stem = primary_log
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("access");
    let ext = primary_log
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("log");
    let prefix = format!("{stem}-");
    let suffix = format!(".{ext}");

    let Ok(rd) = fs::read_dir(parent) else {
        return paths;
    };

    let mut rolled: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path == primary_log || !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(&prefix) && name.ends_with(&suffix) {
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            rolled.push((mtime, path));
        }
    }
    rolled.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, p) in rolled {
        paths.push(p);
    }
    paths
}

struct SeriesBucketAcc {
    ts: String,
    label: String,
    views: u64,
    unique_ips: HashSet<String>,
    bots: u64,
}

struct AnalyticsAggregator {
    range: AnalyticsRange,
    selected_host: String,
    include_bots: bool,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    bucket_secs: i64,
    observed_hosts: BTreeSet<String>,
    summary: HostingAnalyticsSummary,
    unique_ips: HashSet<String>,
    buckets: Vec<SeriesBucketAcc>,
    pages: HashMap<(String, String), (u64, HashSet<String>)>,
    countries: HashMap<String, (String, u64, HashSet<String>)>,
    devices: HashMap<&'static str, u64>,
    browsers: HashMap<&'static str, u64>,
    referers: HashMap<String, u64>,
    recent: Vec<(DateTime<Utc>, AnalyticsRecentVisit)>,
}

impl AnalyticsAggregator {
    fn new(range: AnalyticsRange, host_filter: &str, include_bots: bool, now: DateTime<Utc>) -> Self {
        let host_clean = host_filter.trim().to_ascii_lowercase();
        let selected_host = if host_clean.is_empty() || host_clean == "all" {
            "all".to_string()
        } else {
            host_clean
        };

        let (window_start, window_end, bucket_secs, buckets) = match range {
            AnalyticsRange::Hours24 => {
                let end_hour = now
                    .with_minute(0)
                    .and_then(|t| t.with_second(0))
                    .and_then(|t| t.with_nanosecond(0))
                    .unwrap_or(now);
                let start = end_hour - TimeDelta::hours(23);
                let end = end_hour + TimeDelta::hours(1);
                let mut vec = Vec::with_capacity(24);
                for i in 0..24 {
                    let bts = start + TimeDelta::hours(i);
                    vec.push(SeriesBucketAcc {
                        ts: bts.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                        label: format!("{:02}:00", bts.hour()),
                        views: 0,
                        unique_ips: HashSet::new(),
                        bots: 0,
                    });
                }
                (start, end, 3600i64, vec)
            }
            AnalyticsRange::Days7 => {
                let today_start = now
                    .with_hour(0)
                    .and_then(|t| t.with_minute(0))
                    .and_then(|t| t.with_second(0))
                    .and_then(|t| t.with_nanosecond(0))
                    .unwrap_or(now);
                let start = today_start - TimeDelta::days(6);
                let end = today_start + TimeDelta::days(1);
                let mut vec = Vec::with_capacity(7);
                for i in 0..7 {
                    let bts = start + TimeDelta::days(i);
                    vec.push(SeriesBucketAcc {
                        ts: bts.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                        label: format!("{:02} {}", bts.day(), id_month_short(bts.month())),
                        views: 0,
                        unique_ips: HashSet::new(),
                        bots: 0,
                    });
                }
                (start, end, 86_400i64, vec)
            }
            AnalyticsRange::Days30 => {
                let today_start = now
                    .with_hour(0)
                    .and_then(|t| t.with_minute(0))
                    .and_then(|t| t.with_second(0))
                    .and_then(|t| t.with_nanosecond(0))
                    .unwrap_or(now);
                let start = today_start - TimeDelta::days(29);
                let end = today_start + TimeDelta::days(1);
                let mut vec = Vec::with_capacity(30);
                for i in 0..30 {
                    let bts = start + TimeDelta::days(i);
                    vec.push(SeriesBucketAcc {
                        ts: bts.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                        label: format!("{:02} {}", bts.day(), id_month_short(bts.month())),
                        views: 0,
                        unique_ips: HashSet::new(),
                        bots: 0,
                    });
                }
                (start, end, 86_400i64, vec)
            }
        };

        Self {
            range,
            selected_host,
            include_bots,
            window_start,
            window_end,
            bucket_secs,
            observed_hosts: BTreeSet::new(),
            summary: HostingAnalyticsSummary::default(),
            unique_ips: HashSet::new(),
            buckets,
            pages: HashMap::new(),
            countries: HashMap::new(),
            devices: HashMap::new(),
            browsers: HashMap::new(),
            referers: HashMap::new(),
            recent: Vec::new(),
        }
    }

    fn ingest(&mut self, visit: ParsedVisit) {
        if !visit.host.is_empty() {
            self.observed_hosts.insert(visit.host.clone());
        }

        if visit.ts < self.window_start || visit.ts >= self.window_end {
            return;
        }

        if self.selected_host != "all" && visit.host != self.selected_host {
            return;
        }

        self.summary.total_requests = self.summary.total_requests.saturating_add(1);
        self.summary.bandwidth_bytes = self.summary.bandwidth_bytes.saturating_add(visit.size);
        if visit.status >= 400 {
            self.summary.error_4xx_5xx = self.summary.error_4xx_5xx.saturating_add(1);
        }

        if is_static_asset(&visit.path) {
            return;
        }

        let offset_secs = (visit.ts - self.window_start).num_seconds();
        let bucket_idx = (offset_secs / self.bucket_secs) as usize;
        if bucket_idx >= self.buckets.len() {
            return;
        }

        if visit.is_bot {
            self.summary.bot_views = self.summary.bot_views.saturating_add(1);
            self.buckets[bucket_idx].bots = self.buckets[bucket_idx].bots.saturating_add(1);
            if !self.include_bots {
                return;
            }
        }

        self.summary.page_views = self.summary.page_views.saturating_add(1);
        self.unique_ips.insert(visit.ip.clone());

        let bucket = &mut self.buckets[bucket_idx];
        bucket.views = bucket.views.saturating_add(1);
        bucket.unique_ips.insert(visit.ip.clone());

        let page_entry = self
            .pages
            .entry((visit.host.clone(), visit.path.clone()))
            .or_insert_with(|| (0, HashSet::new()));
        page_entry.0 = page_entry.0.saturating_add(1);
        page_entry.1.insert(visit.ip.clone());

        let country_entry = self
            .countries
            .entry(visit.country_code.clone())
            .or_insert_with(|| (visit.country_name.clone(), 0, HashSet::new()));
        country_entry.1 = country_entry.1.saturating_add(1);
        country_entry.2.insert(visit.ip.clone());

        *self.devices.entry(visit.device).or_insert(0) += 1;
        *self.browsers.entry(visit.browser).or_insert(0) += 1;
        *self.referers.entry(visit.referer.clone()).or_insert(0) += 1;

        self.recent.push((
            visit.ts,
            AnalyticsRecentVisit {
                ts: visit.ts.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                ip: visit.ip,
                country_code: visit.country_code,
                country_name: visit.country_name,
                host: visit.host,
                path: visit.path,
                status: visit.status,
                device: visit.device.to_string(),
                os: visit.os.to_string(),
                browser: visit.browser.to_string(),
                referer: visit.referer,
                is_bot: visit.is_bot,
                user_agent: visit.user_agent,
            },
        ));

        if self.recent.len() >= 256 {
            self.recent.sort_by(|a, b| b.0.cmp(&a.0));
            self.recent.truncate(MAX_RECENT_VISITORS);
        }
    }

    fn finish(
        mut self,
        logging_enabled: bool,
        log_file_exists: bool,
        primary_log_path: String,
    ) -> HostingAnalyticsResponse {
        self.summary.unique_visitors = self.unique_ips.len() as u64;
        let total_views = self.summary.page_views;

        let series: Vec<AnalyticsSeriesPoint> = self
            .buckets
            .into_iter()
            .map(|b| AnalyticsSeriesPoint {
                ts: b.ts,
                label: b.label,
                views: b.views,
                unique_visitors: b.unique_ips.len() as u64,
                bots: b.bots,
            })
            .collect();

        let mut top_pages: Vec<AnalyticsPageStat> = self
            .pages
            .into_iter()
            .map(|((host, path), (views, ips))| AnalyticsPageStat {
                host,
                path,
                views,
                unique_visitors: ips.len() as u64,
            })
            .collect();
        top_pages.sort_by(|a, b| {
            b.views
                .cmp(&a.views)
                .then_with(|| b.unique_visitors.cmp(&a.unique_visitors))
                .then_with(|| a.host.cmp(&b.host))
                .then_with(|| a.path.cmp(&b.path))
        });
        top_pages.truncate(MAX_TOP_PAGES);

        let mut top_countries: Vec<AnalyticsCountryStat> = self
            .countries
            .into_iter()
            .map(|(code, (name, views, ips))| AnalyticsCountryStat {
                code,
                name,
                views,
                unique_visitors: ips.len() as u64,
            })
            .collect();
        top_countries.sort_by(|a, b| {
            b.views
                .cmp(&a.views)
                .then_with(|| b.unique_visitors.cmp(&a.unique_visitors))
                .then_with(|| a.code.cmp(&b.code))
        });
        top_countries.truncate(MAX_TOP_COUNTRIES);

        let calc_pct = |views: u64| -> f64 {
            if total_views == 0 {
                0.0
            } else {
                ((views as f64 / total_views as f64) * 1000.0).round() / 10.0
            }
        };

        let mut top_devices: Vec<AnalyticsBreakdownStat> = self
            .devices
            .into_iter()
            .map(|(label, views)| AnalyticsBreakdownStat {
                label: label.to_string(),
                views,
                percent: calc_pct(views),
            })
            .collect();
        top_devices.sort_by(|a, b| b.views.cmp(&a.views).then_with(|| a.label.cmp(&b.label)));

        let mut top_browsers: Vec<AnalyticsBreakdownStat> = self
            .browsers
            .into_iter()
            .map(|(label, views)| AnalyticsBreakdownStat {
                label: label.to_string(),
                views,
                percent: calc_pct(views),
            })
            .collect();
        top_browsers.sort_by(|a, b| b.views.cmp(&a.views).then_with(|| a.label.cmp(&b.label)));

        let mut top_referers: Vec<AnalyticsRefererStat> = self
            .referers
            .into_iter()
            .map(|(source, views)| AnalyticsRefererStat { source, views })
            .collect();
        top_referers.sort_by(|a, b| b.views.cmp(&a.views).then_with(|| a.source.cmp(&b.source)));
        top_referers.truncate(MAX_TOP_REFERERS);

        self.recent.sort_by(|a, b| b.0.cmp(&a.0));
        self.recent.truncate(MAX_RECENT_VISITORS);
        let recent_visitors = self.recent.into_iter().map(|(_, v)| v).collect();

        HostingAnalyticsResponse {
            logging_enabled,
            log_file_exists,
            log_path: primary_log_path,
            range: self.range.as_str().to_string(),
            selected_host: self.selected_host,
            include_bots: self.include_bots,
            hosts: self.observed_hosts.into_iter().collect(),
            summary: self.summary,
            series,
            top_pages,
            top_countries,
            top_devices,
            top_browsers,
            top_referers,
            recent_visitors,
        }
    }
}

pub fn empty_analytics(
    range: &str,
    host_filter: &str,
    include_bots: bool,
    logging_enabled: bool,
    log_file_exists: bool,
    primary_log_path: String,
) -> HostingAnalyticsResponse {
    let agg = AnalyticsAggregator::new(
        AnalyticsRange::parse(range),
        host_filter,
        include_bots,
        Utc::now(),
    );
    agg.finish(logging_enabled, log_file_exists, primary_log_path)
}

pub fn analyze_caddy_logs(
    log_paths: &[PathBuf],
    range: &str,
    host_filter: &str,
    include_bots: bool,
    logging_enabled: bool,
    primary_log_path: String,
) -> HostingAnalyticsResponse {
    analyze_caddy_logs_at(
        log_paths,
        range,
        host_filter,
        include_bots,
        logging_enabled,
        primary_log_path,
        Utc::now(),
    )
}

pub fn analyze_caddy_logs_at(
    log_paths: &[PathBuf],
    range: &str,
    host_filter: &str,
    include_bots: bool,
    logging_enabled: bool,
    primary_log_path: String,
    now: DateTime<Utc>,
) -> HostingAnalyticsResponse {
    let parsed_range = AnalyticsRange::parse(range);
    let mut agg = AnalyticsAggregator::new(parsed_range, host_filter, include_bots, now);

    let primary_path_ref = Path::new(&primary_log_path);
    let log_file_exists = primary_path_ref.is_file() || log_paths.iter().any(|p| p.is_file());

    // Order files newest-first (primary file first, then rolled files by mtime descending)
    let mut ordered: Vec<(bool, SystemTime, usize, &PathBuf)> = log_paths
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_file())
        .map(|(idx, p)| {
            let is_primary = p.as_path() == primary_path_ref;
            let mtime = fs::metadata(p)
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (is_primary, mtime, idx, p)
        })
        .collect();
    ordered.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let mut remaining_budget = MAX_TOTAL_READ_BYTES;
    let mut line_buf: Vec<u8> = Vec::with_capacity(2048);

    for (_, _, _, path) in ordered {
        if remaining_budget == 0 {
            break;
        }
        let Ok(mut file) = File::open(path) else {
            continue;
        };
        let Ok(meta) = file.metadata() else {
            continue;
        };
        let file_len = meta.len();
        if file_len == 0 {
            continue;
        }

        let truncated_start = if file_len > remaining_budget {
            let offset = file_len - remaining_budget;
            remaining_budget = 0;
            file.seek(SeekFrom::Start(offset)).is_ok()
        } else {
            remaining_budget -= file_len;
            false
        };

        let mut reader = BufReader::with_capacity(64 * 1024, file);
        if truncated_start {
            line_buf.clear();
            let _ = reader.read_until(b'\n', &mut line_buf);
        }

        loop {
            line_buf.clear();
            match reader.read_until(b'\n', &mut line_buf) {
                Ok(0) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&line_buf);
                    if let Some(visit) = parse_caddy_line(&line) {
                        agg.ingest(visit);
                    }
                }
                Err(_) => break,
            }
        }
    }

    agg.finish(logging_enabled, log_file_exists, primary_log_path)
}

// ---------------------------------------------------------------------------
// Deterministic Rich Multi-Site Demo Data Generator
// ---------------------------------------------------------------------------

struct DemoRng(u64);

impl DemoRng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            ((self.next_u64() >> 16) as usize) % bound
        }
    }
}

pub fn build_demo_analytics(
    range: &str,
    host_filter: &str,
    include_bots: bool,
    logging_enabled: bool,
) -> HostingAnalyticsResponse {
    build_demo_analytics_at(range, host_filter, include_bots, logging_enabled, Utc::now())
}

pub fn build_demo_analytics_at(
    range: &str,
    host_filter: &str,
    include_bots: bool,
    logging_enabled: bool,
    now: DateTime<Utc>,
) -> HostingAnalyticsResponse {
    const DEMO_LOG_PATH: &str = "/home/server/stacks/homeserver/caddy/data/access.log";

    const HUMAN_PROFILES: &[(&str, &str, &str)] = &[
        (
            "114.124.210.",
            "ID",
            "Mozilla/5.0 (Linux; Android 14; POCO F4) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
        ),
        (
            "182.253.163.",
            "ID",
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.6 Mobile/15E148 Safari/604.1",
        ),
        (
            "36.72.214.",
            "ID",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        ),
        (
            "103.147.9.",
            "ID",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
        ),
        (
            "180.244.132.",
            "ID",
            "Mozilla/5.0 (iPad; CPU OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1",
        ),
        (
            "125.164.18.",
            "ID",
            "Mozilla/5.0 (Linux; Android 13; SM-S918B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/25.0 Chrome/121.0.0.0 Mobile Safari/537.36",
        ),
        (
            "118.200.84.",
            "SG",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.6 Safari/605.1.15",
        ),
        (
            "175.140.42.",
            "MY",
            "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36",
        ),
        (
            "23.105.78.",
            "US",
            "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0",
        ),
        (
            "126.158.91.",
            "JP",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        ),
    ];

    const BOT_PROFILES: &[(&str, &str, &str)] = &[
        (
            "66.249.66.",
            "US",
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
        ),
        ("149.154.161.", "SG", "TelegramBot (like TwitterBot)"),
    ];

    const REFERERS: &[&str] = &[
        "",
        "",
        "",
        "https://www.instagram.com/",
        "https://www.instagram.com/reel/poco",
        "https://www.google.com/search?q=tagihyuk",
        "https://wa.me/",
        "https://github.com/Zakkkk223/poco-f4-homeserver",
    ];

    const TAGIHYUK_PAGES: &[&str] = &[
        "/",
        "/",
        "/",
        "/dashboard",
        "/tagihan",
        "/riwayat",
        "/panduan",
        "/tentang",
    ];

    const PORTO_PAGES: &[&str] = &[
        "/",
        "/",
        "/projects",
        "/projects/poco-homeserver",
        "/about",
        "/contact",
        "/blog/arm64-rust",
    ];

    const ASSETS: &[(&str, u64)] = &[
        ("/assets/styles.css", 18_420),
        ("/assets/app.js", 64_180),
        ("/images/hero.webp", 92_400),
    ];

    let parsed_range = AnalyticsRange::parse(range);
    let mut agg = AnalyticsAggregator::new(parsed_range, host_filter, include_bots, now);
    let mut rng = DemoRng::new(0x504F_434F_2033_3230);

    // Anchor deterministic demo timestamps relative to the current minute so repeated calls are smooth
    let anchor = now
        .with_second(0)
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(now);

    let mut emit_visit = |ts: DateTime<Utc>,
                          host: &str,
                          path: &str,
                          status: u16,
                          size: u64,
                          ip_prefix: &str,
                          ip_last: usize,
                          country: &str,
                          ua: &str,
                          raw_ref: &str| {
        let (is_bot, device, os, browser) = classify_ua(ua);
        let country_code = normalize_country_code(country);
        let country_name = country_name_for_code(&country_code);
        let referer = normalize_referer(raw_ref, host);
        agg.ingest(ParsedVisit {
            ts,
            ip: format!("{ip_prefix}{}", 10 + (ip_last % 220)),
            country_code,
            country_name,
            host: host.to_string(),
            path: path.to_string(),
            status,
            size,
            device,
            os,
            browser,
            referer,
            is_bot,
            user_agent: ua.to_string(),
        });
    };

    // 1. Dense hourly traffic across the past 24 hours (guarantees lively 24h view for both hosts)
    for hour_ago in 0..24i64 {
        let base_hour = anchor - TimeDelta::hours(hour_ago);
        let wave = match hour_ago % 6 {
            0 | 1 => 5,
            2 | 3 => 4,
            _ => 3,
        };
        for j in 0..wave {
            let minute_offset = (rng.next_usize(54) + 1) as i64;
            let ts = (base_hour - TimeDelta::minutes(minute_offset)).min(now - TimeDelta::seconds(5));
            let is_porto = (j + hour_ago as usize) % 3 == 0;
            let host = if is_porto {
                "porto.tagihyuk.my.id"
            } else {
                "tagihyuk.my.id"
            };
            let pages = if is_porto { PORTO_PAGES } else { TAGIHYUK_PAGES };
            let path = pages[rng.next_usize(pages.len())];
            let (ip_pref, country, ua) = HUMAN_PROFILES[rng.next_usize(HUMAN_PROFILES.len())];
            let ip_octet = rng.next_usize(42);
            let raw_ref = REFERERS[rng.next_usize(REFERERS.len())];
            let status = if rng.next_usize(40) == 0 { 404 } else { 200 };
            let page_size = 14_200 + (rng.next_usize(24_000) as u64);

            emit_visit(
                ts, host, path, status, page_size, ip_pref, ip_octet, country, ua, raw_ref,
            );

            // Simulate static assets loaded alongside the page
            let (asset_path, asset_size) = ASSETS[rng.next_usize(ASSETS.len())];
            emit_visit(
                ts, host, asset_path, 200, asset_size, ip_pref, ip_octet, country, ua, "",
            );
        }

        // Occasional bot crawl in the last 24h
        if hour_ago % 3 == 0 {
            let ts = (base_hour - TimeDelta::minutes(12)).min(now - TimeDelta::seconds(10));
            let host = if hour_ago % 2 == 0 {
                "tagihyuk.my.id"
            } else {
                "porto.tagihyuk.my.id"
            };
            let (ip_pref, country, ua) = BOT_PROFILES[(hour_ago as usize / 3) % BOT_PROFILES.len()];
            emit_visit(
                ts,
                host,
                "/",
                200,
                16_400,
                ip_pref,
                (hour_ago as usize) % 12,
                country,
                ua,
                "",
            );
        }
    }

    // 2. Daily traffic for days 1..30 ago (rich 7d and 30d curves)
    for day_ago in 1..30i64 {
        let day_anchor = anchor - TimeDelta::days(day_ago);
        let visits_for_day = 28 + (rng.next_usize(24));
        for v_idx in 0..visits_for_day {
            let mins = rng.next_usize(22 * 60) as i64;
            let ts = day_anchor - TimeDelta::minutes(mins);
            if ts > anchor - TimeDelta::hours(24) {
                continue;
            }
            let is_porto = v_idx % 3 == 0;
            let host = if is_porto {
                "porto.tagihyuk.my.id"
            } else {
                "tagihyuk.my.id"
            };
            let pages = if is_porto { PORTO_PAGES } else { TAGIHYUK_PAGES };
            let path = pages[rng.next_usize(pages.len())];
            let (ip_pref, country, ua) = HUMAN_PROFILES[rng.next_usize(HUMAN_PROFILES.len())];
            let ip_octet = rng.next_usize(120);
            let raw_ref = REFERERS[rng.next_usize(REFERERS.len())];
            let status = if rng.next_usize(55) == 0 { 404 } else { 200 };
            let page_size = 15_000 + (rng.next_usize(26_000) as u64);

            emit_visit(
                ts, host, path, status, page_size, ip_pref, ip_octet, country, ua, raw_ref,
            );

            // 2 static assets per visit for realistic request & bandwidth totals
            for a_i in 0..2 {
                let (asset_path, asset_size) = ASSETS[(v_idx + a_i) % ASSETS.len()];
                emit_visit(
                    ts, host, asset_path, 200, asset_size, ip_pref, ip_octet, country, ua, "",
                );
            }
        }

        // Daily bots
        for b_idx in 0..5 {
            let ts = day_anchor - TimeDelta::hours((b_idx * 4 + 2) as i64);
            if ts > anchor - TimeDelta::hours(24) {
                continue;
            }
            let host = if b_idx % 2 == 0 {
                "tagihyuk.my.id"
            } else {
                "porto.tagihyuk.my.id"
            };
            let (ip_pref, country, ua) = BOT_PROFILES[b_idx % BOT_PROFILES.len()];
            let path = if b_idx % 3 == 0 { "/projects" } else { "/" };
            emit_visit(
                ts,
                host,
                path,
                200,
                16_800,
                ip_pref,
                b_idx + (day_ago as usize),
                country,
                ua,
                "",
            );
        }
    }

    agg.finish(logging_enabled, true, DEMO_LOG_PATH.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn test_classify_ua_bots_devices_os_and_browsers() {
        assert_eq!(
            classify_ua("Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)"),
            (true, "Bot", "Bot", "Bot")
        );
        assert_eq!(
            classify_ua("TelegramBot (like TwitterBot)"),
            (true, "Bot", "Bot", "Bot")
        );
        assert_eq!(classify_ua("curl/8.5.0"), (true, "Bot", "Bot", "Bot"));
        assert_eq!(
            classify_ua("python-requests/2.31.0"),
            (true, "Bot", "Bot", "Bot")
        );
        assert_eq!(
            classify_ua("Mozilla/5.0 (Linux; Android 14; POCO F4) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"),
            (false, "Mobile", "Android", "Chrome")
        );
        assert_eq!(
            classify_ua("Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1"),
            (false, "Mobile", "iOS", "Safari")
        );
        assert_eq!(
            classify_ua("Mozilla/5.0 (iPad; CPU OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1"),
            (false, "Tablet", "iOS", "Safari")
        );
        assert_eq!(
            classify_ua("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0"),
            (false, "Desktop", "Windows", "Edge")
        );
        assert_eq!(
            classify_ua("Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0"),
            (false, "Desktop", "Linux", "Firefox")
        );
        assert_eq!(
            classify_ua("Mozilla/5.0 (Linux; Android 13; SM-S918B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/25.0 Chrome/121.0.0.0 Mobile Safari/537.36"),
            (false, "Mobile", "Android", "Samsung")
        );
        assert_eq!(
            classify_ua("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36 OPR/114.0.0.0"),
            (false, "Desktop", "macOS", "Opera")
        );
    }

    #[test]
    fn test_normalize_referer_and_static_asset_filter() {
        assert_eq!(
            normalize_referer("https://www.instagram.com/p/abc", "tagihyuk.my.id"),
            "instagram.com"
        );
        assert_eq!(
            normalize_referer("https://www.google.com/search?q=poco", "tagihyuk.my.id"),
            "google.com"
        );
        assert_eq!(
            normalize_referer("https://tagihyuk.my.id/dashboard", "tagihyuk.my.id"),
            "Langsung (Direct)"
        );
        assert_eq!(
            normalize_referer("https://www.tagihyuk.my.id/", "tagihyuk.my.id"),
            "Langsung (Direct)"
        );
        assert_eq!(normalize_referer("", "tagihyuk.my.id"), "Langsung (Direct)");

        for asset in [
            "/styles.css",
            "/assets/app.js",
            "/bundle.mjs",
            "/app.js.map",
            "/img/hero.webp",
            "/logo.png",
            "/photo.jpeg",
            "/icon.svg",
            "/font.woff2",
            "/favicon.ico",
            "/robots.txt",
            "/manifest.json",
        ] {
            assert!(is_static_asset(asset), "should treat as static asset: {asset}");
        }
        for page in ["/", "/dashboard", "/blog/rust-caddy", "/api/ping", "/index.html"] {
            assert!(!is_static_asset(page), "should treat as page: {page}");
        }
    }

    #[test]
    fn test_parse_real_caddy_v2_json_logs_headers_filters_ranges_and_malformed() {
        let dir = TempDir::new().unwrap();
        let primary = dir.path().join("access.log");
        let rolled = dir.path().join("access-2026-12-20.log");

        // Fixed reference time: 2026-12-27T14:30:00Z
        let now = DateTime::parse_from_rfc3339("2026-12-27T14:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let ts_recent_f = (now - TimeDelta::minutes(15)).timestamp() as f64 + 0.456;
        let ts_3days_iso = (now - TimeDelta::days(3)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let ts_15days_f = (now - TimeDelta::days(15)).timestamp() as f64;

        let mut f = File::create(&primary).unwrap();
        // 1. Human mobile visitor via Cloudflare (float ts, Cf-Connecting-Ip, Cf-Ipcountry lowercase)
        writeln!(
            f,
            r#"{{"level":"info","ts":{ts_recent_f},"msg":"handled request","request":{{"remote_ip":"172.18.0.2:51234","host":"TagihYuk.my.id:80","uri":"/?utm_source=ig","headers":{{"cf-connecting-ip":["114.124.210.42"],"cf-ipcountry":["id"],"User-Agent":["Mozilla/5.0 (Linux; Android 14; POCO F4) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"],"Referer":["https://www.instagram.com/p/123"]}}}},"status":200,"size":12000}}"#
        )
        .unwrap();
        // 2. Static asset request from same visit (counted in total_requests + bandwidth, excluded from page_views)
        writeln!(
            f,
            r#"{{"level":"info","ts":{ts_recent_f},"msg":"handled request","request":{{"remote_ip":"172.18.0.2","host":"tagihyuk.my.id","uri":"/assets/app.js?v=3","headers":{{"Cf-Connecting-Ip":["114.124.210.42"],"Cf-Ipcountry":["ID"]}}}},"status":200,"size":50000}}"#
        )
        .unwrap();
        // 3. Bot request (Googlebot) with 404
        writeln!(
            f,
            r#"{{"level":"info","ts":{ts_recent_f},"msg":"handled request","request":{{"remote_ip":"172.18.0.2","host":"tagihyuk.my.id","uri":"/missing","headers":{{"Cf-Connecting-Ip":["66.249.66.1"],"Cf-Ipcountry":["US"],"User-Agent":["Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)"]}}}},"status":404,"size":512}}"#
        )
        .unwrap();
        // 4. Second host with ISO8601 timestamp + X-Forwarded-For fallback + missing country
        writeln!(
            f,
            r#"{{"level":"info","ts":"{ts_3days_iso}","msg":"handled request","request":{{"remote_ip":"172.18.0.2","host":"porto.tagihyuk.my.id","uri":"/projects","headers":{{"X-Forwarded-For":["203.0.113.5, 172.18.0.1"],"User-Agent":["Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.6 Safari/605.1.15"]}}}},"status":200,"size":8000}}"#
        )
        .unwrap();
        // 5. Malformed lines & non-HTTP Caddy startup line (must be tolerated safely)
        writeln!(f, "NOT VALID JSON {{{{").unwrap();
        writeln!(f, r#"{{"level":"info","ts":{ts_recent_f},"msg":"serving initial configuration"}}"#).unwrap();
        drop(f);

        // 6. Rolled file with an entry 15 days ago (only visible in 30d)
        let mut rf = File::create(&rolled).unwrap();
        writeln!(
            rf,
            r#"{{"level":"info","ts":{ts_15days_f},"msg":"handled request","request":{{"remote_ip":"198.51.100.9:4321","host":"tagihyuk.my.id","uri":"/about","headers":{{"Cf-Ipcountry":["SG"],"User-Agent":["Mozilla/5.0 (Windows NT 10.0; Win64; x64) Firefox/132.0"]}}}},"status":200,"size":4000}}"#
        )
        .unwrap();
        drop(rf);

        let paths = collect_caddy_log_paths(&primary);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], primary);

        // Range 24h, all hosts, bots excluded
        let r24 = analyze_caddy_logs_at(
            &paths,
            "24h",
            "all",
            false,
            true,
            primary.to_string_lossy().to_string(),
            now,
        );
        assert!(r24.logging_enabled);
        assert!(r24.log_file_exists);
        assert_eq!(r24.range, "24h");
        assert_eq!(r24.series.len(), 24);
        assert_eq!(r24.hosts, vec!["porto.tagihyuk.my.id", "tagihyuk.my.id"]);
        assert_eq!(r24.summary.page_views, 1);
        assert_eq!(r24.summary.unique_visitors, 1);
        assert_eq!(r24.summary.bot_views, 1);
        assert_eq!(r24.summary.total_requests, 3);
        assert_eq!(r24.summary.bandwidth_bytes, 62_512);
        assert_eq!(r24.summary.error_4xx_5xx, 1);
        assert_eq!(r24.recent_visitors.len(), 1);
        assert_eq!(r24.recent_visitors[0].ip, "114.124.210.42");
        assert_eq!(r24.recent_visitors[0].country_code, "ID");
        assert_eq!(r24.recent_visitors[0].country_name, "Indonesia");
        assert_eq!(r24.recent_visitors[0].path, "/");
        assert_eq!(r24.recent_visitors[0].referer, "instagram.com");
        assert_eq!(r24.recent_visitors[0].device, "Mobile");
        assert_eq!(r24.recent_visitors[0].os, "Android");
        assert_eq!(r24.recent_visitors[0].browser, "Chrome");

        // Range 24h with include_bots = true includes Googlebot in page_views & recent_visitors
        let r24_bots = analyze_caddy_logs_at(
            &paths,
            "24h",
            "all",
            true,
            true,
            primary.to_string_lossy().to_string(),
            now,
        );
        assert_eq!(r24_bots.summary.page_views, 2);
        assert_eq!(r24_bots.summary.unique_visitors, 2);
        assert_eq!(r24_bots.summary.bot_views, 1);
        assert_eq!(r24_bots.recent_visitors.len(), 2);
        assert!(r24_bots.recent_visitors.iter().any(|v| v.is_bot && v.ip == "66.249.66.1"));

        // Range 7d includes 3-days-ago porto.tagihyuk.my.id visit (and Indonesian date labels)
        let r7 = analyze_caddy_logs_at(
            &paths,
            "7d",
            "all",
            false,
            true,
            primary.to_string_lossy().to_string(),
            now,
        );
        assert_eq!(r7.series.len(), 7);
        assert_eq!(r7.series[0].label, "21 Des");
        assert_eq!(r7.series[6].label, "27 Des");
        assert_eq!(r7.summary.page_views, 2);
        assert_eq!(r7.summary.unique_visitors, 2);

        // Host filter isolates porto.tagihyuk.my.id while keeping full `hosts` list
        let r7_porto = analyze_caddy_logs_at(
            &paths,
            "7d",
            "porto.tagihyuk.my.id",
            false,
            true,
            primary.to_string_lossy().to_string(),
            now,
        );
        assert_eq!(r7_porto.selected_host, "porto.tagihyuk.my.id");
        assert_eq!(r7_porto.hosts, vec!["porto.tagihyuk.my.id", "tagihyuk.my.id"]);
        assert_eq!(r7_porto.summary.page_views, 1);
        assert_eq!(r7_porto.recent_visitors[0].ip, "203.0.113.5");
        assert_eq!(r7_porto.recent_visitors[0].country_code, "--");
        assert_eq!(r7_porto.recent_visitors[0].country_name, "Lokal / Tidak diketahui");

        // Range 30d picks up the 15-days-ago visit from the rolled log file
        let r30 = analyze_caddy_logs_at(
            &paths,
            "30d",
            "all",
            false,
            true,
            primary.to_string_lossy().to_string(),
            now,
        );
        assert_eq!(r30.series.len(), 30);
        assert_eq!(r30.summary.page_views, 3);
        assert_eq!(r30.summary.unique_visitors, 3);
        assert!(r30.top_countries.iter().any(|c| c.code == "SG" && c.name == "Singapura"));
        assert!(r30.recent_visitors.iter().any(|v| v.ip == "198.51.100.9"));
    }

    #[test]
    fn test_demo_analytics_ranges_hosts_and_bots() {
        let d24 = build_demo_analytics("24h", "all", false, true);
        let d7 = build_demo_analytics("7d", "all", false, true);
        let d30 = build_demo_analytics("30d", "all", false, true);
        let d7_bots = build_demo_analytics("7d", "all", true, true);
        let d7_porto = build_demo_analytics("7d", "porto.tagihyuk.my.id", false, true);

        assert_eq!(d24.series.len(), 24);
        assert_eq!(d7.series.len(), 7);
        assert_eq!(d30.series.len(), 30);
        assert_eq!(d7.hosts, vec!["porto.tagihyuk.my.id", "tagihyuk.my.id"]);
        assert!(d24.summary.page_views > 0);
        assert!(d7.summary.page_views > d24.summary.page_views);
        assert!(d30.summary.page_views > d7.summary.page_views);
        assert!(d7.summary.bot_views > 0);
        assert_eq!(d7_bots.summary.page_views, d7.summary.page_views + d7.summary.bot_views);
        assert!(d7.recent_visitors.iter().all(|v| !v.is_bot));
        assert!(d7_bots.recent_visitors.iter().any(|v| v.is_bot));
        assert!(d7_porto.summary.page_views > 0);
        assert!(d7_porto.summary.page_views < d7.summary.page_views);
        assert!(d7_porto.recent_visitors.iter().all(|v| v.host == "porto.tagihyuk.my.id"));
    }
}
