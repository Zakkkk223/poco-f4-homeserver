use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as ChronoDuration, Timelike, Utc};

use crate::drivers::{home_dir, load_power_config, now_iso, SystemDriver};
use crate::events::EventStore;
use crate::models::{MetricPoint, MetricsHistoryResponse, OverviewResponse};

pub const MAX_METRIC_POINTS: usize = 10_080; // 7 days @ 1-min resolution
const MAX_7D_DOWNSAMPLED_POINTS: usize = 168;
const DISK_WRITE_EVERY_N_POINTS: usize = 5;
const DISK_WRITE_MIN_INTERVAL_SECS: u64 = 300;
const ALERT_DEDUP_COOLDOWN_SECS: u64 = 1800; // 30 min

fn metrics_history_path() -> PathBuf {
    home_dir().join(".config").join("poco-metrics-history.json")
}

struct MetricsInner {
    points: VecDeque<MetricPoint>,
    unsaved_since_flush: usize,
    last_saved: Option<Instant>,
    last_battery_status: Option<String>,
}

pub struct MetricsStore {
    inner: Mutex<MetricsInner>,
    persist_path: Option<PathBuf>,
}

impl MetricsStore {
    pub fn new_for_mode(mode: &str) -> Self {
        if mode == "demo" {
            let seeded = generate_demo_history();
            Self {
                inner: Mutex::new(MetricsInner {
                    points: seeded,
                    unsaved_since_flush: 0,
                    last_saved: None,
                    last_battery_status: None,
                }),
                persist_path: None,
            }
        } else {
            let path = metrics_history_path();
            let loaded = load_persisted_points(&path);
            Self {
                inner: Mutex::new(MetricsInner {
                    points: loaded,
                    unsaved_since_flush: 0,
                    last_saved: None,
                    last_battery_status: None,
                }),
                persist_path: Some(path),
            }
        }
    }

    pub fn new_with_path(path: PathBuf) -> Self {
        let loaded = load_persisted_points(&path);
        Self {
            inner: Mutex::new(MetricsInner {
                points: loaded,
                unsaved_since_flush: 0,
                last_saved: None,
                last_battery_status: None,
            }),
            persist_path: Some(path),
        }
    }

    pub fn record_point(&self, pt: MetricPoint) {
        let now = Instant::now();
        let snapshot = {
            let mut guard = self.inner.lock().unwrap();
            if guard.points.len() >= MAX_METRIC_POINTS {
                guard.points.pop_front();
            }
            guard.points.push_back(pt);

            if self.persist_path.is_some() {
                guard.unsaved_since_flush += 1;
                let elapsed_due = guard
                    .last_saved
                    .map(|prev| now.duration_since(prev) >= Duration::from_secs(DISK_WRITE_MIN_INTERVAL_SECS))
                    .unwrap_or(true);
                if guard.unsaved_since_flush >= DISK_WRITE_EVERY_N_POINTS || elapsed_due {
                    guard.unsaved_since_flush = 0;
                    guard.last_saved = Some(now);
                    Some(guard.points.iter().cloned().collect::<Vec<_>>())
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let (Some(path), Some(items)) = (&self.persist_path, snapshot) {
            let _ = save_persisted_points(path, &items);
        }
    }

    pub fn flush_to_disk(&self) {
        let Some(path) = &self.persist_path else {
            return;
        };
        let items = {
            let mut guard = self.inner.lock().unwrap();
            guard.unsaved_since_flush = 0;
            guard.last_saved = Some(Instant::now());
            guard.points.iter().cloned().collect::<Vec<_>>()
        };
        let _ = save_persisted_points(path, &items);
    }

    pub fn record_from_driver(&self, driver: &dyn SystemDriver) {
        let ov = driver.get_overview();
        self.record_overview(&ov);
    }

    pub fn record_overview(&self, ov: &OverviewResponse) {
        self.record_point(MetricPoint {
            ts: now_iso(),
            cpu_percent: (ov.cpu_percent * 10.0).round() / 10.0,
            ram_percent: (ov.ram.percent * 10.0).round() / 10.0,
            temp_c: (ov.battery.temp_c * 10.0).round() / 10.0,
            battery_pct: ov.battery.capacity,
        });
    }

    pub fn evaluate_overview_alerts(
        &self,
        ov: &OverviewResponse,
        events: &EventStore,
        is_startup: bool,
    ) {
        if is_startup && ov.uptime_seconds < 180 {
            events.record(
                "warn",
                "system",
                "Perangkat baru saja restart",
                format!(
                    "Uptime sistem terdeteksi {} detik (< 3 menit). Periksa stabilitas daya dan layanan.",
                    ov.uptime_seconds
                ),
            );
        }

        let power_cfg = load_power_config();
        let max_temp_c = power_cfg.max_temp_c as f64;
        if ov.battery.temp_c >= max_temp_c {
            events.record_dedup(
                "thermal-high",
                Duration::from_secs(ALERT_DEDUP_COOLDOWN_SECS),
                "warn",
                "power",
                "Suhu baterai mencapai batas maksimum",
                format!(
                    "Suhu baterai saat ini {:.1}°C (ambang batas {}°C).",
                    ov.battery.temp_c, power_cfg.max_temp_c
                ),
            );
        }

        let transitioned_to_discharging = {
            let mut guard = self.inner.lock().unwrap();
            let curr_discharging = ov.battery.status.eq_ignore_ascii_case("Discharging");
            let prev_discharging = guard
                .last_battery_status
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case("Discharging"))
                .unwrap_or(false);
            let had_prev = guard.last_battery_status.is_some();
            guard.last_battery_status = Some(ov.battery.status.clone());
            curr_discharging && (!had_prev || !prev_discharging)
        };

        if transitioned_to_discharging {
            events.record_dedup(
                "battery-discharging",
                Duration::from_secs(ALERT_DEDUP_COOLDOWN_SECS),
                "warn",
                "power",
                "Adaptor daya terputus (Discharging)",
                format!(
                    "Baterai sedang menyusut ({}%, {:.1}°C). Periksa kabel charger POCO F4.",
                    ov.battery.capacity, ov.battery.temp_c
                ),
            );
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.lock().unwrap().points.is_empty()
    }

    pub fn query(&self, raw_range: Option<&str>) -> MetricsHistoryResponse {
        let (normalized, hours) = match raw_range.map(|s| s.trim()) {
            Some("1h") => ("1h", 1_i64),
            Some("6h") => ("6h", 6_i64),
            Some("7d") => ("7d", 168_i64),
            _ => ("24h", 24_i64),
        };

        let cutoff = Utc::now() - ChronoDuration::hours(hours) - ChronoDuration::seconds(5);
        let filtered: Vec<MetricPoint> = {
            let guard = self.inner.lock().unwrap();
            guard
                .points
                .iter()
                .filter(|pt| {
                    DateTime::parse_from_rfc3339(&pt.ts)
                        .map(|dt| dt.with_timezone(&Utc) >= cutoff)
                        .unwrap_or(false)
                })
                .cloned()
                .collect()
        };

        let points = if normalized == "7d" && filtered.len() > MAX_7D_DOWNSAMPLED_POINTS {
            downsample_points(&filtered, MAX_7D_DOWNSAMPLED_POINTS)
        } else {
            filtered
        };

        MetricsHistoryResponse {
            range: normalized.to_string(),
            points,
        }
    }

    pub fn spawn_collector(
        self: &Arc<Self>,
        driver: Arc<dyn SystemDriver>,
        events: Arc<EventStore>,
    ) {
        let store = Arc::clone(self);
        tokio::spawn(async move {
            // Initial startup check (reboot/thermal/battery alerts + immediate live sample if empty)
            {
                let d = Arc::clone(&driver);
                let s = Arc::clone(&store);
                let ev = Arc::clone(&events);
                let _ = tokio::task::spawn_blocking(move || {
                    let ov = d.get_overview();
                    s.evaluate_overview_alerts(&ov, ev.as_ref(), true);
                    if d.mode() == "live" && s.is_empty() {
                        s.record_overview(&ov);
                    }
                })
                .await;
            }

            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            // Consume the immediate first tick so subsequent ticks fire every 60 seconds
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let d = Arc::clone(&driver);
                let s = Arc::clone(&store);
                let ev = Arc::clone(&events);
                let _ = tokio::task::spawn_blocking(move || {
                    let ov = d.get_overview();
                    s.record_overview(&ov);
                    s.evaluate_overview_alerts(&ov, ev.as_ref(), false);
                })
                .await;
            }
        });
    }
}

pub fn downsample_points(points: &[MetricPoint], max_buckets: usize) -> Vec<MetricPoint> {
    let n = points.len();
    if n <= max_buckets || max_buckets == 0 {
        return points.to_vec();
    }

    let mut out = Vec::with_capacity(max_buckets);
    for b in 0..max_buckets {
        let start = (b * n) / max_buckets;
        let end = (((b + 1) * n) / max_buckets).max(start + 1).min(n);
        if start >= end {
            continue;
        }
        let slice = &points[start..end];
        let count = slice.len() as f64;
        let avg_cpu = slice.iter().map(|p| p.cpu_percent).sum::<f64>() / count;
        let avg_ram = slice.iter().map(|p| p.ram_percent).sum::<f64>() / count;
        let avg_temp = slice.iter().map(|p| p.temp_c).sum::<f64>() / count;
        let avg_bat = slice.iter().map(|p| p.battery_pct as f64).sum::<f64>() / count;

        out.push(MetricPoint {
            ts: slice.last().unwrap().ts.clone(),
            cpu_percent: (avg_cpu * 10.0).round() / 10.0,
            ram_percent: (avg_ram * 10.0).round() / 10.0,
            temp_c: (avg_temp * 10.0).round() / 10.0,
            battery_pct: avg_bat.round() as i32,
        });
    }
    out
}

fn synth_demo_point(ts_dt: DateTime<Utc>, idx: usize) -> MetricPoint {
    let hour_frac = (ts_dt.hour() as f64) + (ts_dt.minute() as f64) / 60.0;
    let diurnal = ((hour_frac - 8.0) * std::f64::consts::PI / 12.0).sin();
    let micro_a = ((idx as f64) * 0.65).sin();
    let micro_b = ((idx as f64) * 0.92).cos();

    let temp_c = ((33.2 + 1.8 * diurnal + 0.35 * micro_a).clamp(31.0, 35.5) * 10.0).round() / 10.0;
    let cpu_percent =
        ((9.8 + 3.5 * diurnal + 1.9 * micro_b).clamp(5.0, 16.0) * 10.0).round() / 10.0;
    let ram_percent =
        ((31.3 + 2.1 * diurnal + 0.9 * micro_a).clamp(28.0, 35.0) * 10.0).round() / 10.0;
    let battery_pct = (51.5 + 2.6 * ((idx as f64) * 0.35).sin())
        .round()
        .clamp(48.0, 55.0) as i32;

    MetricPoint {
        ts: ts_dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        cpu_percent,
        ram_percent,
        temp_c,
        battery_pct,
    }
}

/// Seeds realistic 7-day history in demo mode:
/// - 144 hourly points covering 168h..=25h ago (days -7 through -1)
/// - 144 dense 10-minute points covering the last 24h (1430m..=0m ago)
/// This gives `1h`, `6h`, `24h` (exact 144 points), and `7d` (downsampled <= 168 points) rich curves.
fn generate_demo_history() -> VecDeque<MetricPoint> {
    let now = Utc::now();
    let older_hourly_count = 144usize;
    let recent_10m_count = 144usize;
    let mut ring = VecDeque::with_capacity(older_hourly_count + recent_10m_count);

    for i in 0..older_hourly_count {
        let hours_ago = (168 - i) as i64; // 168h down to 25h ago
        let ts_dt = now - ChronoDuration::hours(hours_ago);
        ring.push_back(synth_demo_point(ts_dt, i));
    }

    for i in 0..recent_10m_count {
        let mins_ago = ((recent_10m_count - 1 - i) * 10) as i64; // 1430m down to 0m ago
        let ts_dt = now - ChronoDuration::minutes(mins_ago);
        ring.push_back(synth_demo_point(ts_dt, older_hourly_count + i));
    }

    ring
}

fn load_persisted_points(path: &Path) -> VecDeque<MetricPoint> {
    let Ok(raw) = fs::read_to_string(path) else {
        return VecDeque::with_capacity(MAX_METRIC_POINTS);
    };
    let Ok(mut items) = serde_json::from_str::<Vec<MetricPoint>>(&raw) else {
        return VecDeque::with_capacity(MAX_METRIC_POINTS);
    };
    if items.len() > MAX_METRIC_POINTS {
        let drop_n = items.len() - MAX_METRIC_POINTS;
        items.drain(0..drop_n);
    }
    VecDeque::from(items)
}

fn save_persisted_points(path: &Path, items: &[MetricPoint]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let body = serde_json::to_string(items).unwrap_or_else(|_| "[]".to_string());
    fs::write(&tmp_path, body)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BatteryInfo, DiskInfo, LinksConfig, NetworkInfo, RamInfo, ZramInfo};

    fn sample_overview(uptime_seconds: u64, temp_c: f64, bat_status: &str) -> OverviewResponse {
        OverviewResponse {
            mode: "live".to_string(),
            hostname: "poco-server".to_string(),
            uptime_seconds,
            kernel: "4.19.325".to_string(),
            cpu_percent: 12.0,
            load_avg: [0.3, 0.2, 0.1],
            ram: RamInfo {
                used_mb: 2000,
                total_mb: 7680,
                percent: 26.0,
            },
            zram: ZramInfo {
                used_mb: 128,
                total_mb: 3072,
                percent: 4.1,
                algo: "zstd".to_string(),
            },
            disk: DiskInfo {
                used_gb: 25.0,
                total_gb: 226.0,
                percent: 11.0,
            },
            network: NetworkInfo {
                rx_mb: 100.0,
                tx_mb: 50.0,
                tailscale_ip: "100.88.42.14".to_string(),
                wifi_ip: "192.168.1.50".to_string(),
            },
            battery: BatteryInfo {
                capacity: 52,
                status: bat_status.to_string(),
                temp_c,
                voltage_mv: 3920,
                current_ma: 0,
                bypass_charging: true,
                fast_charge: false,
                ki_profile: 1,
            },
            links: LinksConfig::default(),
        }
    }

    #[test]
    fn test_demo_metrics_seeding_and_range_filtering() {
        let store = MetricsStore::new_for_mode("demo");
        assert_eq!(store.len(), 288);

        let r7 = store.query(Some("7d"));
        assert_eq!(r7.range, "7d");
        assert!(r7.points.len() <= MAX_7D_DOWNSAMPLED_POINTS);
        assert!(r7.points.len() >= 144);

        let r24 = store.query(Some("24h"));
        assert_eq!(r24.range, "24h");
        assert_eq!(r24.points.len(), 144);

        let r6 = store.query(Some("6h"));
        assert_eq!(r6.range, "6h");
        assert!(r6.points.len() >= 35 && r6.points.len() <= 38);

        let r1 = store.query(Some("1h"));
        assert_eq!(r1.range, "1h");
        assert!(r1.points.len() >= 6 && r1.points.len() <= 8);

        // Invalid range defaults to 24h
        let fallback = store.query(Some("99d"));
        assert_eq!(fallback.range, "24h");
        assert_eq!(fallback.points.len(), 144);

        for pt in r24.points.iter().chain(r7.points.iter()) {
            assert!(
                pt.temp_c >= 31.0 && pt.temp_c <= 35.5,
                "temp out of range: {}",
                pt.temp_c
            );
            assert!(pt.cpu_percent >= 5.0 && pt.cpu_percent <= 16.0);
            assert!(pt.ram_percent >= 28.0 && pt.ram_percent <= 35.0);
            assert!(pt.battery_pct >= 48 && pt.battery_pct <= 55);
        }
    }

    #[test]
    fn test_ring_buffer_caps_at_7d_points_and_throttles_persistence() {
        let td = tempfile::tempdir().unwrap();
        let path = td.path().join("poco-metrics-history.json");
        let store = MetricsStore::new_with_path(path.clone());

        let ts = now_iso();
        // 1st point flushes immediately (last_saved == None)
        store.record_point(MetricPoint {
            ts: ts.clone(),
            cpu_percent: 10.0,
            ram_percent: 30.0,
            temp_c: 32.0,
            battery_pct: 52,
        });
        let saved_1 = load_persisted_points(&path);
        assert_eq!(saved_1.len(), 1);

        // Next 3 points are throttled (not written until 5th point since last flush)
        for i in 2..=4 {
            store.record_point(MetricPoint {
                ts: ts.clone(),
                cpu_percent: i as f64,
                ram_percent: 30.0,
                temp_c: 32.0,
                battery_pct: 52,
            });
        }
        assert_eq!(load_persisted_points(&path).len(), 1);

        // 5th and 6th points hit DISK_WRITE_EVERY_N_POINTS=5 -> persisted
        for i in 5..=6 {
            store.record_point(MetricPoint {
                ts: ts.clone(),
                cpu_percent: i as f64,
                ram_percent: 30.0,
                temp_c: 32.0,
                battery_pct: 52,
            });
        }
        assert_eq!(load_persisted_points(&path).len(), 6);

        // Cap test (in-memory)
        let cap_store = MetricsStore {
            inner: Mutex::new(MetricsInner {
                points: VecDeque::with_capacity(MAX_METRIC_POINTS),
                unsaved_since_flush: 0,
                last_saved: None,
                last_battery_status: None,
            }),
            persist_path: None,
        };
        for i in 0..(MAX_METRIC_POINTS + 50) {
            cap_store.record_point(MetricPoint {
                ts: ts.clone(),
                cpu_percent: (i % 100) as f64,
                ram_percent: 30.0,
                temp_c: 32.0,
                battery_pct: 52,
            });
        }
        assert_eq!(cap_store.len(), MAX_METRIC_POINTS);
    }

    #[test]
    fn test_auto_event_detection_reboot_thermal_and_discharging() {
        let store = MetricsStore::new_for_mode("demo");
        let events = EventStore::new_for_mode("demo");
        events.clear();

        // Startup reboot (<180s) + high temp (>=40C default) + Discharging
        let ov1 = sample_overview(60, 42.5, "Discharging");
        store.evaluate_overview_alerts(&ov1, &events, true);
        let list = events.list();
        assert_eq!(list.events.len(), 3);
        assert!(list
            .events
            .iter()
            .any(|e| e.title.contains("Perangkat baru saja restart") && e.level == "warn"));
        assert!(list
            .events
            .iter()
            .any(|e| e.category == "power" && e.title.contains("Suhu baterai")));
        assert!(list
            .events
            .iter()
            .any(|e| e.category == "power" && e.title.contains("Discharging")));

        // Calling again immediately should deduplicate thermal & discharging alerts
        store.evaluate_overview_alerts(&ov1, &events, false);
        assert_eq!(events.list().events.len(), 3);
    }
}
