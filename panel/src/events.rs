use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, Utc};

use crate::drivers::{home_dir, now_iso};
use crate::models::{EventClearResponse, EventReadResponse, EventsResponse, PanelEvent, APP_VERSION};

pub const MAX_EVENTS: usize = 100;

static EVENT_SEQ: AtomicU64 = AtomicU64::new(1);

fn default_events_path() -> PathBuf {
    home_dir().join(".config").join("poco-events.json")
}

fn next_event_id() -> String {
    let seq = EVENT_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts_ms = Utc::now().timestamp_millis();
    format!("evt-{ts_ms:x}-{seq:04x}")
}

fn normalize_level(level: &str) -> &'static str {
    match level.trim().to_ascii_lowercase().as_str() {
        "success" => "success",
        "warn" | "warning" => "warn",
        "error" | "err" | "critical" => "error",
        _ => "info",
    }
}

pub struct EventStore {
    events: Mutex<VecDeque<PanelEvent>>,
    dedup_seen: Mutex<HashMap<String, Instant>>,
    persist_path: Option<PathBuf>,
}

impl EventStore {
    pub fn new_for_mode(mode: &str) -> Self {
        if mode == "demo" {
            Self {
                events: Mutex::new(seed_demo_events()),
                dedup_seen: Mutex::new(HashMap::new()),
                persist_path: None,
            }
        } else {
            let path = default_events_path();
            let loaded = load_persisted_events(&path);
            Self {
                events: Mutex::new(loaded),
                dedup_seen: Mutex::new(HashMap::new()),
                persist_path: Some(path),
            }
        }
    }

    pub fn new_with_path(path: PathBuf) -> Self {
        let loaded = load_persisted_events(&path);
        Self {
            events: Mutex::new(loaded),
            dedup_seen: Mutex::new(HashMap::new()),
            persist_path: Some(path),
        }
    }

    pub fn record(
        &self,
        level: &str,
        category: &str,
        title: impl Into<String>,
        detail: impl Into<String>,
    ) -> PanelEvent {
        let evt = PanelEvent {
            id: next_event_id(),
            ts: now_iso(),
            level: normalize_level(level).to_string(),
            category: category.trim().to_string(),
            title: title.into(),
            detail: detail.into(),
            read: false,
        };

        let snapshot = {
            let mut guard = self.events.lock().unwrap();
            guard.push_front(evt.clone());
            while guard.len() > MAX_EVENTS {
                guard.pop_back();
            }
            self.persist_path
                .as_ref()
                .map(|_| guard.iter().cloned().collect::<Vec<_>>())
        };

        if let (Some(path), Some(items)) = (&self.persist_path, snapshot) {
            let _ = save_persisted_events(path, &items);
        }

        evt
    }

    /// Records an event only if `dedup_key` has not fired within `cooldown`.
    /// Returns `true` if a new event was recorded.
    pub fn record_dedup(
        &self,
        dedup_key: &str,
        cooldown: Duration,
        level: &str,
        category: &str,
        title: impl Into<String>,
        detail: impl Into<String>,
    ) -> bool {
        let now = Instant::now();
        {
            let mut map = self.dedup_seen.lock().unwrap();
            if let Some(last) = map.get(dedup_key) {
                if now.duration_since(*last) < cooldown {
                    return false;
                }
            }
            map.insert(dedup_key.to_string(), now);
        }
        self.record(level, category, title, detail);
        true
    }

    pub fn list(&self) -> EventsResponse {
        let guard = self.events.lock().unwrap();
        let events: Vec<PanelEvent> = guard.iter().cloned().collect();
        let unread_count = events.iter().filter(|e| !e.read).count();
        EventsResponse {
            unread_count,
            events,
        }
    }

    pub fn mark_read(&self, id: Option<&str>) -> EventReadResponse {
        let target_id = id.map(str::trim).filter(|s| !s.is_empty());
        let (unread_count, snapshot) = {
            let mut guard = self.events.lock().unwrap();
            let mut changed = false;
            match target_id {
                Some(wanted) => {
                    for evt in guard.iter_mut() {
                        if evt.id == wanted && !evt.read {
                            evt.read = true;
                            changed = true;
                            break;
                        }
                    }
                }
                None => {
                    for evt in guard.iter_mut() {
                        if !evt.read {
                            evt.read = true;
                            changed = true;
                        }
                    }
                }
            }
            let unread = guard.iter().filter(|e| !e.read).count();
            let snap = if changed {
                self.persist_path
                    .as_ref()
                    .map(|_| guard.iter().cloned().collect::<Vec<_>>())
            } else {
                None
            };
            (unread, snap)
        };

        if let (Some(path), Some(items)) = (&self.persist_path, snapshot) {
            let _ = save_persisted_events(path, &items);
        }

        EventReadResponse {
            ok: true,
            unread_count,
        }
    }

    pub fn clear(&self) -> EventClearResponse {
        let should_persist = {
            let mut guard = self.events.lock().unwrap();
            guard.clear();
            self.persist_path.is_some()
        };

        if should_persist {
            if let Some(path) = &self.persist_path {
                let _ = save_persisted_events(path, &[]);
            }
        }

        EventClearResponse { ok: true }
    }
}

fn seed_demo_events() -> VecDeque<PanelEvent> {
    let now = Utc::now();
    let fmt = |dt: chrono::DateTime<Utc>| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string();

    VecDeque::from(vec![
        PanelEvent {
            id: "evt-demo-0001".to_string(),
            ts: fmt(now - ChronoDuration::minutes(18)),
            level: "warn".to_string(),
            category: "power".to_string(),
            title: "Suhu baterai sempat naik".to_string(),
            detail: "Suhu menyentuh 38.6°C saat backup harian; Bypass Charging aktif kembali."
                .to_string(),
            read: false,
        },
        PanelEvent {
            id: "evt-demo-0002".to_string(),
            ts: fmt(now - ChronoDuration::hours(3)),
            level: "success".to_string(),
            category: "backup".to_string(),
            title: "Backup harian selesai".to_string(),
            detail: "Arsip poco-homeserver-20261223-030001.tar.gz (17.6 MiB) disinkronkan ke gdrive."
                .to_string(),
            read: true,
        },
        PanelEvent {
            id: "evt-demo-0003".to_string(),
            ts: fmt(now - ChronoDuration::hours(14)),
            level: "info".to_string(),
            category: "docker".to_string(),
            title: "Pemeliharaan Docker selesai".to_string(),
            detail: "Membersihkan dangling image dan build cache (hemat 412.5 MB).".to_string(),
            read: true,
        },
        PanelEvent {
            id: "evt-demo-0004".to_string(),
            ts: fmt(now - ChronoDuration::hours(26)),
            level: "success".to_string(),
            category: "system".to_string(),
            title: format!("POCO Panel v{APP_VERSION} aktif"),
            detail: "Semua layanan inti (Hermes, 9Router, Uptime Kuma, Caddy) berjalan normal."
                .to_string(),
            read: true,
        },
    ])
}

fn load_persisted_events(path: &Path) -> VecDeque<PanelEvent> {
    let Ok(raw) = fs::read_to_string(path) else {
        return VecDeque::with_capacity(MAX_EVENTS);
    };
    let Ok(mut items) = serde_json::from_str::<Vec<PanelEvent>>(&raw) else {
        return VecDeque::with_capacity(MAX_EVENTS);
    };
    if items.len() > MAX_EVENTS {
        items.truncate(MAX_EVENTS);
    }
    VecDeque::from(items)
}

fn save_persisted_events(path: &Path, items: &[PanelEvent]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(items).unwrap_or_else(|_| "[]".to_string());
    fs::write(&tmp_path, body)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_demo_events_seeding_read_and_clear() {
        let store = EventStore::new_for_mode("demo");
        let list = store.list();
        assert_eq!(list.events.len(), 4);
        assert_eq!(list.unread_count, 1);
        assert!(!list.events[0].read);

        // Mark specific id read
        let first_id = list.events[0].id.clone();
        let res = store.mark_read(Some(&first_id));
        assert!(res.ok);
        assert_eq!(res.unread_count, 0);

        // Record new events -> newest first
        let e1 = store.record("warn", "auth", "Login gagal", "IP 10.0.0.5");
        let e2 = store.record("success", "backup", "Backup OK", "Selesai");
        let list2 = store.list();
        assert_eq!(list2.events[0].id, e2.id);
        assert_eq!(list2.events[1].id, e1.id);
        assert_eq!(list2.unread_count, 2);

        // Mark all read
        let res_all = store.mark_read(None);
        assert_eq!(res_all.unread_count, 0);

        // Clear all
        assert!(store.clear().ok);
        assert!(store.list().events.is_empty());
        assert_eq!(store.list().unread_count, 0);
    }

    #[test]
    fn test_event_ring_cap_dedup_and_disk_persistence() {
        let td = tempfile::tempdir().unwrap();
        let path = td.path().join("poco-events.json");
        let store = EventStore::new_with_path(path.clone());

        assert!(store.record_dedup(
            "thermal",
            Duration::from_secs(60),
            "warn",
            "power",
            "Suhu tinggi",
            "41.2C"
        ));
        assert!(!store.record_dedup(
            "thermal",
            Duration::from_secs(60),
            "warn",
            "power",
            "Suhu tinggi",
            "41.5C"
        ));
        assert_eq!(store.list().events.len(), 1);

        for i in 0..(MAX_EVENTS + 25) {
            store.record("info", "system", format!("Event {i}"), "detail");
        }
        assert_eq!(store.list().events.len(), MAX_EVENTS);

        // Reload from disk verifies persistence
        let reloaded = EventStore::new_with_path(path);
        assert_eq!(reloaded.list().events.len(), MAX_EVENTS);
        assert_eq!(reloaded.list().events[0].title, format!("Event {}", MAX_EVENTS + 24));
    }
}
