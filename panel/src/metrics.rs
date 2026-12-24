use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Timelike, Utc};

use crate::drivers::{home_dir, now_iso, SystemDriver};
use crate::models::{MetricPoint, MetricsHistoryResponse};

pub const MAX_METRIC_POINTS: usize = 1440;

fn metrics_history_path() -> PathBuf {
    home_dir().join(".config").join("poco-metrics-history.json")
}

pub struct MetricsStore {
    points: Mutex<VecDeque<MetricPoint>>,
    persist_to_disk: bool,
}

impl MetricsStore {
    pub fn new_for_mode(mode: &str) -> Self {
        if mode == "demo" {
            let seeded = generate_demo_history();
            Self {
                points: Mutex::new(seeded),
                persist_to_disk: false,
            }
        } else {
            let loaded = load_persisted_points();
            Self {
                points: Mutex::new(loaded),
                persist_to_disk: true,
            }
        }
    }

    pub fn record_point(&self, pt: MetricPoint) {
        let snapshot = {
            let mut guard = self.points.lock().unwrap();
            if guard.len() >= MAX_METRIC_POINTS {
                guard.pop_front();
            }
            guard.push_back(pt);
            if self.persist_to_disk {
                Some(guard.iter().cloned().collect::<Vec<_>>())
            } else {
                None
            }
        };

        if let Some(items) = snapshot {
            let _ = save_persisted_points(&items);
        }
    }

    pub fn record_from_driver(&self, driver: &dyn SystemDriver) {
        let ov = driver.get_overview();
        self.record_point(MetricPoint {
            ts: now_iso(),
            cpu_percent: (ov.cpu_percent * 10.0).round() / 10.0,
            ram_percent: (ov.ram.percent * 10.0).round() / 10.0,
            temp_c: (ov.battery.temp_c * 10.0).round() / 10.0,
            battery_pct: ov.battery.capacity,
        });
    }

    pub fn len(&self) -> usize {
        self.points.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.lock().unwrap().is_empty()
    }

    pub fn query(&self, raw_range: Option<&str>) -> MetricsHistoryResponse {
        let (normalized, hours) = match raw_range.map(|s| s.trim()) {
            Some("1h") => ("1h", 1_i64),
            Some("6h") => ("6h", 6_i64),
            _ => ("24h", 24_i64),
        };

        let cutoff = Utc::now() - ChronoDuration::hours(hours) - ChronoDuration::seconds(5);
        let guard = self.points.lock().unwrap();
        let filtered: Vec<MetricPoint> = guard
            .iter()
            .filter(|pt| {
                DateTime::parse_from_rfc3339(&pt.ts)
                    .map(|dt| dt.with_timezone(&Utc) >= cutoff)
                    .unwrap_or(false)
            })
            .cloned()
            .collect();

        MetricsHistoryResponse {
            range: normalized.to_string(),
            points: filtered,
        }
    }

    pub fn spawn_collector(self: &Arc<Self>, driver: Arc<dyn SystemDriver>) {
        let store = Arc::clone(self);
        tokio::spawn(async move {
            // In live mode, capture an initial point immediately if store is empty
            if driver.mode() == "live" && store.is_empty() {
                let d = Arc::clone(&driver);
                let s = Arc::clone(&store);
                let _ = tokio::task::spawn_blocking(move || s.record_from_driver(d.as_ref())).await;
            }

            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            // Consume the immediate first tick so subsequent ticks fire every 60 seconds
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let d = Arc::clone(&driver);
                let s = Arc::clone(&store);
                let _ = tokio::task::spawn_blocking(move || s.record_from_driver(d.as_ref())).await;
            }
        });
    }
}

fn generate_demo_history() -> VecDeque<MetricPoint> {
    let now = Utc::now();
    let count = 144usize;
    let mut ring = VecDeque::with_capacity(count);

    for i in 0..count {
        let mins_ago = ((count - 1 - i) * 10) as i64;
        let ts_dt = now - ChronoDuration::minutes(mins_ago);
        let hour_frac = (ts_dt.hour() as f64) + (ts_dt.minute() as f64) / 60.0;
        // Smooth diurnal cycle peaking mid-afternoon (~14:00) and cooling overnight (~02:00)
        let diurnal = ((hour_frac - 8.0) * std::f64::consts::PI / 12.0).sin();
        let micro_a = ((i as f64) * 0.65).sin();
        let micro_b = ((i as f64) * 0.92).cos();

        let temp_c = ((33.2 + 1.8 * diurnal + 0.35 * micro_a).clamp(31.0, 35.5) * 10.0).round() / 10.0;
        let cpu_percent = ((9.8 + 3.5 * diurnal + 1.9 * micro_b).clamp(5.0, 16.0) * 10.0).round() / 10.0;
        let ram_percent = ((31.3 + 2.1 * diurnal + 0.9 * micro_a).clamp(28.0, 35.0) * 10.0).round() / 10.0;
        let battery_pct = (51.5 + 2.6 * ((i as f64) * 0.35).sin()).round().clamp(48.0, 55.0) as i32;

        ring.push_back(MetricPoint {
            ts: ts_dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            cpu_percent,
            ram_percent,
            temp_c,
            battery_pct,
        });
    }

    ring
}

fn load_persisted_points() -> VecDeque<MetricPoint> {
    let path = metrics_history_path();
    let Ok(raw) = fs::read_to_string(&path) else {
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

fn save_persisted_points(items: &[MetricPoint]) -> std::io::Result<()> {
    let path = metrics_history_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let body = serde_json::to_string(items).unwrap_or_else(|_| "[]".to_string());
    fs::write(&tmp_path, body)?;
    fs::rename(&tmp_path, &path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_demo_metrics_seeding_and_range_filtering() {
        let store = MetricsStore::new_for_mode("demo");
        assert_eq!(store.len(), 144);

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

        for pt in &r24.points {
            assert!(pt.temp_c >= 31.0 && pt.temp_c <= 35.5, "temp out of range: {}", pt.temp_c);
            assert!(pt.cpu_percent >= 5.0 && pt.cpu_percent <= 16.0);
            assert!(pt.ram_percent >= 28.0 && pt.ram_percent <= 35.0);
            assert!(pt.battery_pct >= 48 && pt.battery_pct <= 55);
        }
    }

    #[test]
    fn test_ring_buffer_caps_at_1440_points() {
        let store = MetricsStore {
            points: Mutex::new(VecDeque::with_capacity(MAX_METRIC_POINTS)),
            persist_to_disk: false,
        };
        let ts = now_iso();
        for i in 0..(MAX_METRIC_POINTS + 50) {
            store.record_point(MetricPoint {
                ts: ts.clone(),
                cpu_percent: (i % 100) as f64,
                ram_percent: 30.0,
                temp_c: 32.0,
                battery_pct: 52,
            });
        }
        assert_eq!(store.len(), MAX_METRIC_POINTS);
    }
}
