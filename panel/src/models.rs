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
    "watchdog",
    "docker-maintenance",
    "obsidian",
    "obsidian-sync",
    "poco-panel",
];

pub const ALLOWED_COMPOSE_SERVICES: &[&str] = &[
    "9router",
    "uptime-kuma",
    "caddy",
    "cloudflared",
    "n8n",
    "adguardhome",
    "vaultwarden",
    "stirling-pdf",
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

pub fn is_allowed_compose_service(name: &str) -> bool {
    ALLOWED_COMPOSE_SERVICES.contains(&name)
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

pub fn validate_custom_links(raw: &[CustomLink]) -> Result<Vec<CustomLink>, String> {
    if raw.len() > 24 {
        return Err("Maksimal 24 subdomain/tautan tambahan diperbolehkan.".to_string());
    }
    let mut cleaned = Vec::with_capacity(raw.len());
    for (idx, item) in raw.iter().enumerate() {
        let name = item.name.trim();
        if name.is_empty() || name.len() > 64 || name.chars().any(|c| (c as u32) < 32) {
            return Err(format!(
                "Nama tautan tambahan #{} tidak valid (1-64 karakter).",
                idx + 1
            ));
        }
        let url = validate_http_url(&item.url, &format!("custom_links[{}].url", idx + 1))?;
        let port = item.port.trim();
        if port.len() > 16 || port.chars().any(|c| c.is_whitespace() || (c as u32) < 32) {
            return Err(format!(
                "Label port pada tautan tambahan #{} tidak valid (maks 16 karakter tanpa spasi).",
                idx + 1
            ));
        }
        cleaned.push(CustomLink {
            name: name.to_string(),
            url,
            port: port.to_string(),
        });
    }
    Ok(cleaned)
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

pub fn validate_backup_filename(filename: &str) -> Result<String, String> {
    let trimmed = filename.trim();
    if trimmed.is_empty() || trimmed.len() > 255 {
        return Err("Nama berkas backup tidak valid.".to_string());
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
        || trimmed.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f)
    {
        return Err("Nama berkas backup mengandung karakter atau traversal yang tidak diizinkan.".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.ends_with(".tar.gz") || lower.ends_with(".tgz") || lower.ends_with(".zip")) {
        return Err("Berkas backup harus berekstensi .tar.gz, .tgz, atau .zip.".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn validate_cron_schedule(raw: &str) -> Result<String, String> {
    if raw.chars().any(|c| matches!(c, '\n' | '\r' | '\0') || ((c as u32) < 0x20 && c != '\t') || c as u32 == 0x7f) {
        return Err("Jadwal cron mengandung karakter kontrol tidak valid.".to_string());
    }
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() != 5 {
        return Err("Jadwal cron harus terdiri dari tepat 5 kolom (menit jam tanggal bulan hari).".to_string());
    }
    for part in &parts {
        if part.is_empty()
            || part.len() > 64
            || !part
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '*' | ',' | '/' | '-'))
        {
            return Err(format!("Kolom jadwal cron tidak valid: '{part}'"));
        }
    }
    Ok(parts.join(" "))
}

pub fn validate_cron_command(raw: &str) -> Result<String, String> {
    if raw.chars().any(|c| matches!(c, '\n' | '\r' | '\0') || ((c as u32) < 0x20 && c != '\t') || c as u32 == 0x7f) {
        return Err("Perintah cron mengandung karakter tidak valid (newline/null dilarang).".to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 500 {
        return Err("Perintah cron harus berukuran antara 1 hingga 500 karakter.".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn cron_human_label(schedule: &str) -> String {
    let parts: Vec<&str> = schedule.split_whitespace().collect();
    if parts.len() != 5 {
        return "Jadwal kustom".to_string();
    }
    let (min, hour, dom, mon, dow) = (parts[0], parts[1], parts[2], parts[3], parts[4]);

    if min == "*" && hour == "*" && dom == "*" && mon == "*" && dow == "*" {
        return "Tiap menit".to_string();
    }
    if let Some(step) = min.strip_prefix("*/") {
        if hour == "*" && dom == "*" && mon == "*" && dow == "*" && step.parse::<u32>().is_ok() {
            return format!("Tiap {step} menit");
        }
    }
    if min == "0" && hour == "*" && dom == "*" && mon == "*" && dow == "*" {
        return "Tiap jam".to_string();
    }
    if min == "0" && dom == "*" && mon == "*" && dow == "*" {
        if let Some(step) = hour.strip_prefix("*/") {
            if step.parse::<u32>().is_ok() {
                return format!("Tiap {step} jam");
            }
        }
    }
    if let (Ok(m), Ok(h)) = (min.parse::<u32>(), hour.parse::<u32>()) {
        if m <= 59 && h <= 23 && mon == "*" {
            if dom == "*" && dow == "*" {
                return format!("Harian {h:02}:{m:02}");
            }
            if dom == "*" {
                let day_name = match dow {
                    "0" | "7" => Some("Minggu"),
                    "1" => Some("Senin"),
                    "2" => Some("Selasa"),
                    "3" => Some("Rabu"),
                    "4" => Some("Kamis"),
                    "5" => Some("Jumat"),
                    "6" => Some("Sabtu"),
                    _ => None,
                };
                if let Some(day) = day_name {
                    return format!("{day} {h:02}:{m:02}");
                }
            }
            if dow == "*" {
                if let Ok(d) = dom.parse::<u32>() {
                    if (1..=31).contains(&d) {
                        return format!("Tgl {d} {h:02}:{m:02}");
                    }
                }
            }
        }
    }

    "Jadwal kustom".to_string()
}

pub fn extract_cron_script_name(command: &str) -> String {
    let mut skip_next = false;
    for tok in command.split_whitespace() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if tok == ">>" || tok == ">" || tok == "2>&1" || tok == "&&" || tok == ";" || tok == "|" {
            break;
        }
        // Skip inline ENV=value assignments
        if tok.contains('=') && !tok.starts_with('/') && !tok.starts_with('.') {
            continue;
        }
        let clean = tok.trim_matches(|c| c == '"' || c == '\'');
        let base = std::path::Path::new(clean)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(clean);
        if matches!(base, "bash" | "sh" | "env" | "sudo" | "nice" | "ionice" | "timeout") {
            if base == "timeout" {
                skip_next = true;
            }
            continue;
        }
        if clean.starts_with('-') {
            continue;
        }
        if !base.is_empty() {
            return base.to_string();
        }
    }
    command
        .split_whitespace()
        .next()
        .unwrap_or("cron")
        .chars()
        .take(40)
        .collect()
}

pub fn validate_site_slug(raw: &str) -> Result<String, String> {
    let slug = raw.trim();
    if slug.is_empty() || slug.len() > 32 {
        return Err("Nama situs (slug) harus 1-32 karakter huruf kecil, angka, atau tanda hubung.".to_string());
    }
    let bytes = slug.as_bytes();
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return Err("Nama situs (slug) harus diawali huruf kecil atau angka (^[a-z0-9][a-z0-9-]{0,31}$).".to_string());
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    {
        return Err("Nama situs (slug) hanya boleh berisi huruf kecil (a-z), angka (0-9), dan tanda hubung (-).".to_string());
    }
    Ok(slug.to_string())
}

pub fn validate_site_hostname(raw: &str) -> Result<String, String> {
    let host = raw.trim().to_ascii_lowercase();
    if host.is_empty() {
        return Ok(String::new());
    }
    if host.len() > 253
        || !host.contains('.')
        || host.chars().any(|c| {
            c.is_whitespace()
                || (c as u32) < 0x20
                || matches!(c, '{' | '}' | ';' | '/' | '\\' | ':' | '"' | '\'' | '#')
        })
    {
        return Err(
            "Hostname tidak valid. Gunakan domain valid seperti 'blog.domain.com' tanpa protokol atau port."
                .to_string(),
        );
    }
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err("Hostname mengandung label domain tidak valid.".to_string());
        }
        let b = label.as_bytes();
        if !b[0].is_ascii_alphanumeric()
            || !b[b.len() - 1].is_ascii_alphanumeric()
            || !b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
        {
            return Err(
                "Hostname hanya boleh berisi huruf, angka, titik, dan tanda hubung."
                    .to_string(),
            );
        }
    }
    Ok(host)
}

pub const POCO_ANALYTICS_SNIPPET: &str = "(poco_analytics) {\n\tlog {\n\t\toutput file /data/access.log {\n\t\t\troll_size 10mb\n\t\t\troll_keep 5\n\t\t\troll_keep_for 720h\n\t\t}\n\t\tformat json\n\t}\n}";

fn caddy_brace_delta(active: &str) -> i32 {
    let bytes = active.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut delta = 0i32;
    for &b in bytes {
        if escaped {
            escaped = false;
            continue;
        }
        match b {
            b'\\' if in_double => escaped = true,
            b'"' if !in_single => in_double = !in_double,
            b'\'' if !in_double => in_single = !in_single,
            b'{' if !in_single && !in_double => delta += 1,
            b'}' if !in_single && !in_double => delta -= 1,
            _ => {}
        }
    }
    delta
}

fn caddyfile_defines_analytics_snippet(content: &str) -> bool {
    let mut depth = 0i32;
    for line in content.lines() {
        let active = strip_caddy_comment(line).trim();
        if depth == 0
            && active
                .strip_prefix("(poco_analytics)")
                .is_some_and(|rest| rest.trim() == "{")
        {
            return true;
        }
        depth = (depth + caddy_brace_delta(active)).max(0);
    }
    false
}

fn line_has_analytics_or_log(active: &str) -> bool {
    let trimmed = active.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("log{") {
        return true;
    }
    let mut toks = trimmed.split_whitespace();
    if let Some(first) = toks.next() {
        if first == "import" && toks.next() == Some("poco_analytics") {
            return true;
        }
        if first == "log" {
            return true;
        }
    }
    false
}

pub fn caddyfile_has_analytics(content: &str) -> bool {
    content.lines().any(|line| {
        let active = strip_caddy_comment(line);
        active.contains("poco_analytics") || active.contains("/data/access.log")
    })
}

pub fn enable_caddyfile_analytics(existing: &str) -> String {
    let lines: Vec<&str> = existing.lines().collect();
    let has_snippet = caddyfile_defines_analytics_snippet(existing);

    let mut global_block_end: Option<usize> = None;
    let mut inject_after_lines: std::collections::HashSet<usize> = std::collections::HashSet::new();

    let mut i = 0usize;
    while i < lines.len() {
        let active = strip_caddy_comment(lines[i]).trim();
        let delta = caddy_brace_delta(active);

        if active == "{" && delta > 0 {
            let mut depth = delta;
            let mut j = i + 1;
            while j < lines.len() && depth > 0 {
                let a = strip_caddy_comment(lines[j]).trim();
                depth += caddy_brace_delta(a);
                if depth <= 0 {
                    break;
                }
                j += 1;
            }
            let end_idx = j.min(lines.len().saturating_sub(1));
            if global_block_end.is_none() {
                global_block_end = Some(end_idx);
            }
            i = end_idx + 1;
            continue;
        }

        if active.starts_with('(') && active.ends_with('{') && delta > 0 {
            // Skip snippet blocks such as `(poco_analytics) { ... }` or user snippets.
            let mut depth = delta;
            let mut j = i + 1;
            while j < lines.len() && depth > 0 {
                let a = strip_caddy_comment(lines[j]).trim();
                depth += caddy_brace_delta(a);
                if depth <= 0 {
                    break;
                }
                j += 1;
            }
            i = j.min(lines.len().saturating_sub(1)) + 1;
            continue;
        }

        if !active.is_empty() && active.ends_with('{') && delta > 0 {
            // Top-level site block (e.g., `:80 {`, `http://foo.com {`, `foo.com {`).
            let start_idx = i;
            let mut depth = delta;
            let mut j = i + 1;
            let mut already_logged = false;
            while j < lines.len() && depth > 0 {
                let a = strip_caddy_comment(lines[j]).trim();
                let next_depth = depth + caddy_brace_delta(a);
                if next_depth > 0 && line_has_analytics_or_log(a) {
                    already_logged = true;
                }
                depth = next_depth;
                if depth <= 0 {
                    break;
                }
                j += 1;
            }
            if !already_logged {
                inject_after_lines.insert(start_idx);
            }
            i = j.min(lines.len().saturating_sub(1)) + 1;
            continue;
        }

        i += 1;
    }

    let mut out_lines: Vec<String> = Vec::with_capacity(lines.len() + 16);

    if !has_snippet && global_block_end.is_none() {
        for sline in POCO_ANALYTICS_SNIPPET.lines() {
            out_lines.push(sline.to_string());
        }
        if !lines.is_empty() && !lines[0].trim().is_empty() {
            out_lines.push(String::new());
        }
    }

    for (idx, &line) in lines.iter().enumerate() {
        out_lines.push(line.to_string());

        if inject_after_lines.contains(&idx) {
            out_lines.push("\timport poco_analytics".to_string());
        }

        if !has_snippet && global_block_end == Some(idx) {
            out_lines.push(String::new());
            for sline in POCO_ANALYTICS_SNIPPET.lines() {
                out_lines.push(sline.to_string());
            }
            if let Some(next_line) = lines.get(idx + 1) {
                if !next_line.trim().is_empty() {
                    out_lines.push(String::new());
                }
            }
        }
    }

    let mut out = out_lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

pub fn upsert_caddyfile_site_block(
    existing: &str,
    hostname: &str,
    site_name: &str,
    spa: bool,
) -> String {
    let analytics_line = if caddyfile_defines_analytics_snippet(existing) {
        "\timport poco_analytics\n"
    } else {
        ""
    };
    let block = if spa {
        format!(
            "http://{hostname} {{\n{analytics_line}\tencode zstd gzip\n\troot * /srv/sites/{site_name}\n\ttry_files {{path}} /index.html\n\tfile_server\n}}\n"
        )
    } else {
        format!(
            "http://{hostname} {{\n{analytics_line}\tencode zstd gzip\n\troot * /srv/sites/{site_name}\n\tfile_server\n}}\n"
        )
    };

    let target_http = format!("http://{hostname}");
    let lines: Vec<&str> = existing.lines().collect();
    let mut out = String::with_capacity(existing.len() + block.len() + 16);
    let mut replaced = false;
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        let header_before_brace = trimmed.strip_suffix('{').map(str::trim);
        let is_target_block = !replaced
            && header_before_brace.is_some_and(|h| {
                h.eq_ignore_ascii_case(&target_http) || h.eq_ignore_ascii_case(hostname)
            });

        if is_target_block {
            out.push_str(&block);
            replaced = true;
            let mut depth = 0i32;
            for ch in lines[i].chars() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                }
            }
            i += 1;
            while i < lines.len() && depth > 0 {
                for ch in lines[i].chars() {
                    if ch == '{' {
                        depth += 1;
                    } else if ch == '}' {
                        depth -= 1;
                    }
                }
                i += 1;
            }
            continue;
        }

        out.push_str(lines[i]);
        out.push('\n');
        i += 1;
    }

    if !replaced {
        if !out.is_empty() && !out.ends_with("\n\n") {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
        }
        out.push_str(&block);
    }

    out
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomLink {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub port: String,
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
    #[serde(default)]
    pub poco_panel: Option<String>,
    #[serde(default)]
    pub public_site: Option<String>,
    #[serde(default)]
    pub orca_server: Option<String>,
    #[serde(default)]
    pub custom_links: Option<Vec<CustomLink>>,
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

#[derive(Debug, Deserialize, Default)]
pub struct EventReadRequest {
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct ProcessesQuery {
    #[serde(default)]
    pub sort: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FileCompressRequest {
    pub paths: Vec<String>,
    #[serde(default)]
    pub archive_name: Option<String>,
    #[serde(default)]
    pub dest_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FileExtractRequest {
    pub path: String,
    #[serde(default)]
    pub dest_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CronCreateRequest {
    pub schedule: String,
    pub command: String,
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct CronUpdateRequest {
    pub schedule: String,
    pub command: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, Default)]
pub struct RevokeAllSessionsRequest {
    #[serde(default)]
    pub keep_current: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
pub struct HostingAnalyticsQuery {
    #[serde(default)]
    pub range: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default, deserialize_with = "deserialize_bool_lenient")]
    pub include_bots: bool,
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

fn default_poco_panel_url() -> String {
    "https://poco-server.tailnet.ts.net:7443".to_string()
}

fn default_public_site_url() -> String {
    "https://poco-server.tailnet.ts.net:8080".to_string()
}

fn default_orca_server_url() -> String {
    "https://poco-server.tailnet.ts.net:6768".to_string()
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
    #[serde(default = "default_poco_panel_url")]
    pub poco_panel: String,
    #[serde(default = "default_public_site_url")]
    pub public_site: String,
    #[serde(default = "default_orca_server_url")]
    pub orca_server: String,
    #[serde(default)]
    pub custom_links: Vec<CustomLink>,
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
            poco_panel: default_poco_panel_url(),
            public_site: default_public_site_url(),
            orca_server: default_orca_server_url(),
            custom_links: Vec::new(),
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
    pub poco_panel: String,
    pub public_site: String,
    pub orca_server: String,
    pub custom_links: Vec<CustomLink>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelEvent {
    pub id: String,
    pub ts: String,
    pub level: String,
    pub category: String,
    pub title: String,
    pub detail: String,
    pub read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsResponse {
    pub unread_count: usize,
    pub events: Vec<PanelEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventReadResponse {
    pub ok: bool,
    pub unread_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventClearResponse {
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_percent: f64,
    pub mem_mb: f64,
    pub mem_percent: f64,
    pub status: String,
    pub cmd: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerStatInfo {
    pub name: String,
    pub cpu_percent: f64,
    pub mem_mb: f64,
    pub mem_limit_bytes: u64,
    pub cgroup_mem_safe: bool,
    pub net_io: String,
    pub pids: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessesResponse {
    pub timestamp: String,
    pub sort: String,
    pub processes: Vec<ProcessInfo>,
    pub containers: Vec<ContainerStatInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileCompressResponse {
    pub ok: bool,
    pub path: String,
    pub size_bytes: u64,
    pub file_count: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileExtractResponse {
    pub ok: bool,
    pub dest_dir: String,
    pub extracted_files: usize,
    pub total_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveEntryInfo {
    pub path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupInspectResponse {
    pub filename: String,
    pub size_bytes: u64,
    pub total_entries: usize,
    pub truncated: bool,
    pub entries: Vec<ArchiveEntryInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronJob {
    pub id: String,
    pub schedule: String,
    pub human_label: String,
    pub command: String,
    pub enabled: bool,
    pub script_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronListResponse {
    pub jobs: Vec<CronJob>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronMutateResponse {
    pub ok: bool,
    pub job: CronJob,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronDeleteResponse {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronRunResponse {
    pub ok: bool,
    pub exit_code: i32,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerUpdateResponse {
    pub ok: bool,
    pub name: String,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerPruneResponse {
    pub ok: bool,
    pub reclaimed: String,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkPortInfo {
    pub proto: String,
    pub address: String,
    pub port: u16,
    pub process: String,
    pub known_service: String,
    pub exposure: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkPortsResponse {
    pub timestamp: String,
    pub ports: Vec<NetworkPortInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionPublicInfo {
    pub id: String,
    pub current: bool,
    pub created_at: String,
    pub last_seen: String,
    pub ip: String,
    pub user_agent: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginAuditEntry {
    pub ts: String,
    pub ip: String,
    pub user_agent: String,
    pub ok: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSessionsResponse {
    pub auth_required: bool,
    pub current_session_id: String,
    pub sessions: Vec<SessionPublicInfo>,
    pub recent_logins: Vec<LoginAuditEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevokeAllSessionsResponse {
    pub ok: bool,
    pub revoked: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevokeSessionResponse {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticSiteDeployResponse {
    pub ok: bool,
    pub site_name: String,
    pub hostname: String,
    pub spa: bool,
    pub extracted_files: usize,
    pub caddy_reloaded: bool,
    pub cloudflare_hint: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HostingAnalyticsSummary {
    pub page_views: u64,
    pub unique_visitors: u64,
    pub bot_views: u64,
    pub total_requests: u64,
    pub bandwidth_bytes: u64,
    pub error_4xx_5xx: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsSeriesPoint {
    pub ts: String,
    pub label: String,
    pub views: u64,
    pub unique_visitors: u64,
    pub bots: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsPageStat {
    pub host: String,
    pub path: String,
    pub views: u64,
    pub unique_visitors: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsCountryStat {
    pub code: String,
    pub name: String,
    pub views: u64,
    pub unique_visitors: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsBreakdownStat {
    pub label: String,
    pub views: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsRefererStat {
    pub source: String,
    pub views: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsRecentVisit {
    pub ts: String,
    pub ip: String,
    pub country_code: String,
    pub country_name: String,
    pub host: String,
    pub path: String,
    pub status: u16,
    pub device: String,
    pub os: String,
    pub browser: String,
    pub referer: String,
    pub is_bot: bool,
    pub user_agent: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingAnalyticsResponse {
    pub logging_enabled: bool,
    pub log_file_exists: bool,
    pub log_path: String,
    pub range: String,
    pub selected_host: String,
    pub include_bots: bool,
    pub hosts: Vec<String>,
    pub summary: HostingAnalyticsSummary,
    pub series: Vec<AnalyticsSeriesPoint>,
    pub top_pages: Vec<AnalyticsPageStat>,
    pub top_countries: Vec<AnalyticsCountryStat>,
    pub top_devices: Vec<AnalyticsBreakdownStat>,
    pub top_browsers: Vec<AnalyticsBreakdownStat>,
    pub top_referers: Vec<AnalyticsRefererStat>,
    pub recent_visitors: Vec<AnalyticsRecentVisit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingAnalyticsEnableResponse {
    pub ok: bool,
    pub output: String,
    pub logging_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostingAnalyticsClearResponse {
    pub ok: bool,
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
        for expected in [
            "n8n",
            "adguardhome",
            "vaultwarden",
            "stirling-pdf",
            "caddy",
            "cloudflared",
            "watchdog",
            "obsidian-sync",
        ] {
            assert!(is_allowed_log_source(expected));
        }
        assert!(!is_allowed_log_source("unknown-service"));
    }

    #[test]
    fn test_cron_validation_and_human_labels() {
        assert_eq!(validate_cron_schedule("*/10 * * * *").unwrap(), "*/10 * * * *");
        assert_eq!(validate_cron_schedule("0  3\t* * *").unwrap(), "0 3 * * *");
        assert_eq!(cron_human_label("*/10 * * * *"), "Tiap 10 menit");
        assert_eq!(cron_human_label("0 3 * * *"), "Harian 03:00");
        assert_eq!(cron_human_label("0 4 * * 0"), "Minggu 04:00");
        assert_eq!(cron_human_label("15 2 1,15 * *"), "Jadwal kustom");

        assert_eq!(
            extract_cron_script_name("/home/server/scripts/backup-homeserver.sh >> /home/server/logs/backup.log 2>&1"),
            "backup-homeserver.sh"
        );

        for bad in ["* * *", "* * * * * *", "*/10 * * * *\nid", "0 3 * * sun", "0 3 * * ;id"] {
            assert!(validate_cron_schedule(bad).is_err(), "should reject: {bad}");
        }
        for bad_cmd in ["", "   ", "echo hi\nrm -rf /", "echo \0"] {
            assert!(validate_cron_command(bad_cmd).is_err(), "should reject cmd: {bad_cmd:?}");
        }
    }

    #[test]
    fn test_backup_filename_and_site_validators() {
        assert!(validate_backup_filename("poco-homeserver-20261223-030001.tar.gz").is_ok());
        assert!(validate_backup_filename("snap.tgz").is_ok());
        assert!(validate_backup_filename("snap.zip").is_ok());
        for bad in ["../etc/passwd", "a/b.tar.gz", "snap.sh", "foo..bar.tar.gz", ""] {
            assert!(validate_backup_filename(bad).is_err(), "should reject: {bad}");
        }

        assert!(validate_site_slug("my-blog-2026").is_ok());
        for bad in ["", "-bad", "Upper", "a/b", "a_b", &"a".repeat(33)] {
            assert!(validate_site_slug(bad).is_err(), "should reject slug: {bad}");
        }

        assert_eq!(validate_site_hostname("Blog.Example.COM").unwrap(), "blog.example.com");
        assert_eq!(validate_site_hostname("").unwrap(), "");
        for bad in ["localhost", "bad host.com", "a.com; {", "https://a.com", "a.com:7777", "-a.com"] {
            assert!(validate_site_hostname(bad).is_err(), "should reject host: {bad}");
        }

        let initial = ":80 {\n\troot * /srv/sites/default\n\tfile_server\n}\n";
        let added = upsert_caddyfile_site_block(initial, "app.example.com", "my-app", true);
        assert!(added.contains("http://app.example.com {"));
        assert!(added.contains("try_files {path} /index.html"));
        assert!(validate_caddyfile_content(&added).is_ok());

        let updated = upsert_caddyfile_site_block(&added, "app.example.com", "my-app-v2", false);
        assert_eq!(updated.matches("http://app.example.com {").count(), 1);
        assert!(updated.contains("/srv/sites/my-app-v2"));
        assert!(!updated.contains("try_files"));
    }

    #[test]
    fn test_caddyfile_analytics_helper_idempotency_and_preservation() {
        let base = concat!(
            "# Header comment mentioning poco_analytics and /data/access.log\n",
            "{\n",
            "\tauto_https off\n",
            "}\n",
            "\n",
            "(custom_headers) {\n",
            "\theader X-Test \"1\"\n",
            "}\n",
            "\n",
            ":80 {\n",
            "\tencode zstd gzip\n",
            "\troot * /srv/sites/default\n",
            "\tfile_server\n",
            "}\n",
            "\n",
            "http://custom.example.com {\n",
            "\tlog {\n",
            "\t\toutput file /data/custom.log\n",
            "\t}\n",
            "\treverse_proxy host.docker.internal:4000\n",
            "}\n",
            "\n",
            "http://blog.example.com {\n",
            "\tencode zstd gzip\n",
            "\ttry_files {path} /index.html\n",
            "\tfile_server\n",
            "}\n",
        );

        // Comments mentioning poco_analytics must NOT count as enabled
        assert!(!caddyfile_has_analytics(base));

        let once = enable_caddyfile_analytics(base);
        assert!(caddyfile_has_analytics(&once));
        assert!(validate_caddyfile_content(&once).is_ok());

        // Snippet defined once, right after global options block
        assert_eq!(once.matches("(poco_analytics) {").count(), 1);
        let global_end = once.find("auto_https off\n}").unwrap();
        let snippet_pos = once.find("(poco_analytics) {").unwrap();
        let first_site_pos = once.find(":80 {").unwrap();
        assert!(snippet_pos > global_end && snippet_pos < first_site_pos);

        // Injected into :80 and blog.example.com, NOT into global block, (custom_headers), or custom.example.com (already has log {)
        assert_eq!(once.matches("\timport poco_analytics").count(), 2);
        assert!(once.contains(":80 {\n\timport poco_analytics\n"));
        assert!(once.contains("http://blog.example.com {\n\timport poco_analytics\n"));
        assert!(!once.contains("(custom_headers) {\n\timport poco_analytics"));
        assert!(!once.contains("http://custom.example.com {\n\timport poco_analytics"));

        // Strictly idempotent
        let twice = enable_caddyfile_analytics(&once);
        assert_eq!(once, twice);

        // Without global options block: inserts snippet at top and stays idempotent
        let no_global = ":80 {\n\troot * /srv/sites/default\n\tfile_server\n}\n";
        let ng_once = enable_caddyfile_analytics(no_global);
        assert!(ng_once.starts_with("(poco_analytics) {\n"));
        assert!(ng_once.contains(":80 {\n\timport poco_analytics\n"));
        assert!(validate_caddyfile_content(&ng_once).is_ok());
        assert_eq!(ng_once, enable_caddyfile_analytics(&ng_once));

        // upsert_caddyfile_site_block auto-imports poco_analytics when snippet exists
        let deployed = upsert_caddyfile_site_block(&once, "new.example.com", "new-site", true);
        assert!(deployed.contains("http://new.example.com {\n\timport poco_analytics\n"));
        assert!(deployed.contains("try_files {path} /index.html"));
        assert!(validate_caddyfile_content(&deployed).is_ok());
        assert_eq!(deployed, enable_caddyfile_analytics(&deployed));
    }
}
