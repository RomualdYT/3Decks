//! Only one editor webview is live at a time. A revision mismatch (for
//! example after reload or a lost IPC response) always returns a full state.
use super::{desktop, state::Shared};
use serde::Serialize;
use serde_json::Value;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::Emitter;
use tokio::sync::Notify;

#[derive(Default)]
pub struct Editor {
    wake: Notify,
    baseline: Mutex<Baseline>,
    network_changed: AtomicBool,
    addresses: Mutex<Option<(Instant, u16, Vec<String>)>>,
    pub previews: std::sync::RwLock<Value>,
}

#[derive(Default)]
struct Baseline {
    revision: u64,
    state: Value,
}

#[derive(Serialize)]
pub struct Update {
    revision: u64,
    full: bool,
    state: Value,
    removed: Vec<String>,
}

type Fields = serde_json::Map<String, Value>;

fn changed_fields(old: &Fields, current: &Fields, skip: Option<&str>) -> Fields {
    current
        .iter()
        .filter(|(key, value)| Some(key.as_str()) != skip && old.get(*key) != Some(*value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

impl Baseline {
    fn delta(&self, next: &Value) -> Option<(Fields, Vec<String>)> {
        let old = self.state.as_object()?;
        let current = next.as_object()?;
        // Only snapshot keys have a deletion list. Resend the full document
        // if the top-level schema changes.
        if old.keys().any(|key| !current.contains_key(key)) {
            return None;
        }
        let mut fields = changed_fields(old, current, Some("snapshot"));
        let previous = old.get("snapshot")?.as_object()?;
        let snapshot = current.get("snapshot")?.as_object()?;
        let removed: Vec<_> = previous
            .keys()
            .filter(|k| !snapshot.contains_key(*k))
            .cloned()
            .collect();
        let changes = changed_fields(previous, snapshot, None);
        if !changes.is_empty() || !removed.is_empty() {
            fields.insert("snapshot".into(), Value::Object(changes));
        }
        Some((fields, removed))
    }

    fn update(&mut self, since: Option<u64>, next: Value) -> Update {
        let delta = since
            .filter(|revision| *revision == self.revision)
            .and_then(|_| self.delta(&next));
        let full = delta.is_none();
        let (state, removed) = match delta {
            Some((fields, removed)) => (Value::Object(fields), removed),
            None => (next.clone(), Vec::new()),
        };
        if full || state.as_object().is_some_and(|fields| !fields.is_empty()) {
            self.revision = self.revision.wrapping_add(1);
            self.state = next;
        }
        Update {
            revision: self.revision,
            full,
            state,
            removed,
        }
    }
}

impl Editor {
    pub fn changed(&self) {
        self.wake.notify_one();
    }

    pub fn reset(&self) {
        self.baseline.lock().unwrap().state = Value::Null;
        self.invalidate_addresses();
    }

    pub fn invalidate_addresses(&self) {
        // The network callback must never wait for adapter enumeration.
        self.network_changed.store(true, Ordering::Release);
        self.changed();
    }

    pub fn addresses(&self, port: u16) -> Vec<String> {
        let mut cache = self.addresses.lock().unwrap();
        let stale = self.network_changed.swap(false, Ordering::AcqRel);
        if let Some((at, cached_port, hints)) = &*cache {
            if !stale && port == *cached_port && at.elapsed() < Duration::from_secs(30) {
                return hints.clone();
            }
        }
        let hints = desktop::address_hints(port);
        *cache = Some((Instant::now(), port, hints.clone()));
        hints
    }

    pub fn read(&self, shared: &Shared, since: Option<u64>) -> Update {
        let state = desktop::state(shared);
        self.baseline.lock().unwrap().update(since, state)
    }
}

pub async fn run(shared: Arc<Shared>) {
    let mut stop = shared.stop.subscribe();
    while !*stop.borrow() {
        tokio::select! {
            _ = stop.changed() => break,
            _ = shared.editor.wake.notified() => {}
        }
        if !shared.editor_visible() {
            continue;
        }
        // Group rapid volume and chat changes into a single invalidation.
        tokio::time::sleep(Duration::from_millis(500)).await;
        if shared.editor_visible() {
            let _ = shared.app.emit_to("main", "editor-changed", ());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn removal_only_patch_and_top_level_schema_change() {
        let mut base = Baseline::default();
        let initial = base.update(None, json!({"port":1,"snapshot":{"notification_new":1}}));
        let next = base.update(Some(initial.revision), json!({"port":1,"snapshot":{}}));
        assert_eq!(next.state, json!({"snapshot":{}}));
        assert_eq!(next.removed, vec!["notification_new"]);
        let full = base.update(Some(next.revision), json!({"snapshot":{}}));
        assert!(full.full);
        assert!(full.state.get("port").is_none());
    }

    #[test]
    fn delta_distinguishes_null_removal_and_lost_updates() {
        let mut base = Baseline::default();
        let first = base.update(
            None,
            json!({"port":1,"snapshot":{"volume":5,"media":"song","notice":1}}),
        );
        assert!(first.full);
        let next = json!({"port":1,"snapshot":{"volume":5,"media":null}});
        let patch = base.update(Some(first.revision), next.clone());
        assert_eq!(patch.state, json!({"snapshot":{"media":null}}));
        assert_eq!(patch.removed, vec!["notice"]);
        let recovered = base.update(Some(first.revision), next.clone());
        assert!(recovered.full);
        assert_eq!(base.update(Some(recovered.revision), next).state, json!({}));
    }
}
