//! Notification state shared by the 3DS transport and platform readers.
//! A provider failure must never stop the TCP server.

#[cfg(target_os = "macos")]
#[path = "notifications/macos_reader.rs"]
mod macos_reader;
#[cfg(target_os = "windows")]
#[path = "notifications/windows_history.rs"]
mod windows_history;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, watch};

const MAX_NOTIFICATIONS: usize = 8;
const MAX_PAYLOAD_NOTIFICATIONS: usize = 4;
const NOTIFICATION_REFRESH_INTERVAL: Duration = Duration::from_secs(5);

pub(crate) fn event_id(key: &str) -> String {
    hex::encode(&Sha256::digest(key.as_bytes())[..16])
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct RecentNotifications {
    seen: std::collections::VecDeque<String>,
    primed: bool,
}

#[cfg(target_os = "macos")]
impl RecentNotifications {
    fn newest(&mut self, items: &[(String, Value)]) -> Option<Value> {
        let newest = if self.primed {
            items
                .iter()
                .find(|(key, _)| !self.seen.contains(key))
                .map(|(_, payload)| payload.clone())
        } else {
            None
        };
        self.primed = true;
        // Remember every visible event, including ones that were not the newest.
        // Dismissing a newer notification must not announce an older one again.
        for (key, _) in items.iter().rev() {
            if !self.seen.contains(key) {
                self.seen.push_back(key.clone());
                if self.seen.len() > 64 {
                    self.seen.pop_front();
                }
            }
        }
        newest
    }
}

#[derive(Clone, Default)]
pub struct NotificationUpdate {
    pub notifications: Vec<Value>,
    pub newest: Option<Value>,
    pub count: usize,
}

struct NotificationReader {
    #[cfg(target_os = "macos")]
    path: PathBuf,
    #[cfg(target_os = "macos")]
    recent: RecentNotifications,
    #[cfg(target_os = "windows")]
    history: windows_history::History,
    #[cfg(target_os = "windows")]
    subscription: Option<crate::platform::windows::notifications::Subscription>,
    status: Value,
}

impl NotificationReader {
    fn new(data_directory: &std::path::Path) -> Self {
        #[cfg(target_os = "macos")]
        {
            let _ = data_directory;
            let path = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("Library/Group Containers/group.com.apple.usernoted/db2/db");
            let present = path.is_file();
            Self {
                path,
                recent: RecentNotifications::default(),
                status: status(false, present, ""),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            #[cfg(target_os = "windows")]
            let history_path = data_directory.join("notification-history.sqlite3");
            #[cfg(target_os = "windows")]
            let mut status = crate::platform::windows::notifications::initial_status();
            #[cfg(target_os = "windows")]
            let history = match windows_history::History::open(history_path.clone()) {
                Ok(history) => history,
                Err(error) => {
                    status["error"] =
                        json!(format!("Notification history could not be loaded: {error}"));
                    windows_history::History::empty(history_path)
                }
            };
            #[cfg(not(target_os = "windows"))]
            let _ = data_directory;
            #[cfg(not(target_os = "windows"))]
            let status = status(
                false,
                false,
                "Notification provider is not implemented on this platform",
            );
            Self {
                #[cfg(target_os = "windows")]
                history,
                #[cfg(target_os = "windows")]
                subscription: None,
                status,
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn read_failed(&mut self, error: &str, permission_required: bool) {
        if self.status["error"].as_str() != Some(error) {
            crate::app::logging::append(&format!("Notification reader unavailable: {error}"));
        }
        self.status = status(true, false, error);
        if permission_required {
            self.status["access"] = json!("Denied");
            self.status["settings_action"] = json!("notifications");
        }
    }

    fn read(&mut self, enabled: bool) -> NotificationUpdate {
        let empty = NotificationUpdate::default;
        if !enabled {
            #[cfg(target_os = "macos")]
            {
                self.recent = RecentNotifications::default();
            }
            #[cfg(target_os = "macos")]
            let present = self.path.is_file();
            #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
            let present = false;
            #[cfg(target_os = "windows")]
            {
                let clear_error = self.history.clear().err();
                self.status = crate::platform::windows::notifications::status();
                if let Some(error) = clear_error {
                    self.status["error"] = json!(format!(
                        "Notification history could not be cleared: {error}"
                    ));
                }
                return empty();
            }
            #[cfg(not(target_os = "windows"))]
            {
                self.status = status(false, present, "");
            }
            #[cfg(not(target_os = "windows"))]
            return empty();
        }
        #[cfg(target_os = "macos")]
        {
            match self.path.try_exists() {
                Ok(true) => {}
                Ok(false) => {
                    self.read_failed("Notification database not found", false);
                    return empty();
                }
                Err(error) => {
                    self.read_failed(
                        &error.to_string(),
                        error.kind() == std::io::ErrorKind::PermissionDenied,
                    );
                    return empty();
                }
            }
            match macos_reader::read(&self.path) {
                Ok(items) => {
                    if self.status["error"]
                        .as_str()
                        .is_some_and(|error| !error.is_empty())
                    {
                        crate::app::logging::append("Notification reader access restored");
                    }
                    self.status = status(true, true, "");
                    let newest = self.recent.newest(&items);
                    NotificationUpdate {
                        count: items.len(),
                        notifications: items
                            .into_iter()
                            .take(MAX_PAYLOAD_NOTIFICATIONS)
                            .map(|(_, payload)| payload)
                            .collect(),
                        newest,
                    }
                }
                Err(error) => {
                    let permission_required = matches!(
                        &error,
                        rusqlite::Error::SqliteFailure(code, _)
                            if matches!(code.code,
                                rusqlite::ErrorCode::CannotOpen
                                    | rusqlite::ErrorCode::PermissionDenied
                                    | rusqlite::ErrorCode::AuthorizationForStatementDenied)
                    );
                    self.read_failed(&error.to_string(), permission_required);
                    empty()
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            #[cfg(target_os = "windows")]
            {
                match crate::platform::windows::notifications::read() {
                    Ok(update) => {
                        self.status = update.status;
                        if self.status["access"].as_str() != Some("Allowed") {
                            if let Err(error) = self.history.clear() {
                                self.status["error"] = json!(format!(
                                    "Notification history could not be cleared: {error}"
                                ));
                            }
                            return empty();
                        }
                        let (result, history_error) = self.history.ingest(update.items);
                        if let Some(error) = history_error {
                            self.status["error"] =
                                json!(format!("Notification history could not be saved: {error}"));
                        }
                        result
                    }
                    Err(error) => {
                        self.status = crate::platform::windows::notifications::error_status(&error);
                        empty()
                    }
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                self.status = status(
                    true,
                    false,
                    "Notification provider is not implemented on this platform",
                );
                empty()
            }
        }
    }
}

// Only the worker touches WinRT, SQLite or the macOS notification database.
// Readers never wait for provider I/O, including during a console handshake.
#[derive(Default)]
struct Published {
    status: Value,
    update: NotificationUpdate,
}

impl Published {
    fn snapshot(&mut self, announce: bool) -> NotificationUpdate {
        let mut update = self.update.clone();
        if announce {
            self.update.newest = None;
        } else {
            update.newest = None;
        }
        update
    }
}

pub struct NotificationFeed {
    published: Arc<Mutex<Published>>,
    enabled: watch::Sender<bool>,
}

impl NotificationFeed {
    pub fn start(
        path: &std::path::Path,
        enabled: bool,
        active: watch::Receiver<bool>,
        stop: watch::Receiver<bool>,
        state_requests: Arc<Notify>,
    ) -> Self {
        let reader = NotificationReader::new(path);
        let published = Arc::new(Mutex::new(Published {
            status: reader.status.clone(),
            ..Default::default()
        }));
        let (enabled, settings) = watch::channel(enabled);
        tauri::async_runtime::spawn(run(
            reader,
            published.clone(),
            settings,
            active,
            stop,
            state_requests,
        ));
        Self { published, enabled }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.send_if_modified(|current| {
            if *current == enabled {
                return false;
            }
            *current = enabled;
            self.published.lock().unwrap().update = NotificationUpdate::default();
            true
        });
    }

    #[cfg(target_os = "windows")]
    pub fn permission_changed(&self, status: Value) {
        self.enabled.send_modify(|_| {
            let mut published = self.published.lock().unwrap();
            published.status = status;
            published.update = NotificationUpdate::default();
        });
    }

    pub fn status(&self) -> Value {
        self.published.lock().unwrap().status.clone()
    }

    pub fn snapshot(&self, announce: bool) -> NotificationUpdate {
        self.published.lock().unwrap().snapshot(announce)
    }
}

async fn run(
    mut reader: NotificationReader,
    published: Arc<Mutex<Published>>,
    mut settings: watch::Receiver<bool>,
    mut active: watch::Receiver<bool>,
    mut stop: watch::Receiver<bool>,
    state_requests: Arc<Notify>,
) {
    let wake = Arc::new(Notify::new());
    while !*stop.borrow() {
        #[cfg(target_os = "windows")]
        let events = wake.clone();
        let enabled = *settings.borrow_and_update();
        let result = tokio::task::spawn_blocking(move || {
            let update = reader.read(enabled);
            #[cfg(target_os = "windows")]
            if !enabled || reader.status["access"] != "Allowed" {
                reader.subscription = None;
            } else if reader.subscription.is_none() {
                reader.subscription =
                    crate::platform::windows::notifications::Subscription::try_start(events);
            }
            (reader, update)
        })
        .await;
        let Ok((next, update)) = result else { break };
        reader = next;
        {
            // Keep the settings read lock until publication so disabling the
            // feature cannot race a late provider response.
            let setting = settings.borrow();
            if setting.has_changed() {
                continue;
            }
            let mut current = published.lock().unwrap();
            let changed = update.newest.is_some() || current.update.count != update.count;
            *current = Published {
                status: reader.status.clone(),
                update,
            };
            if changed && *active.borrow() {
                state_requests.notify_one();
            }
        }

        loop {
            let visible = *active.borrow_and_update();
            #[cfg(target_os = "windows")]
            let subscribed = reader.subscription.is_some();
            #[cfg(not(target_os = "windows"))]
            let subscribed = false;
            let interval = if visible && !subscribed {
                NOTIFICATION_REFRESH_INTERVAL
            } else {
                Duration::from_secs(30)
            };
            tokio::select! {
                _ = stop.changed() => return,
                changed = settings.changed() => {
                    if changed.is_err() { return; }
                    break;
                }
                changed = active.changed(), if enabled => {
                    if changed.is_err() { return; }
                    if *active.borrow() { break; }
                }
                _ = wake.notified(), if visible && subscribed => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    break;
                }
                _ = tokio::time::sleep(interval), if enabled => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabling_immediately_discards_cached_notifications() {
        let (enabled, mut settings) = watch::channel(true);
        let feed = NotificationFeed {
            enabled,
            published: Default::default(),
        };
        feed.published.lock().unwrap().update.count = 1;
        feed.set_enabled(true);
        assert!(!settings.has_changed().unwrap());
        assert_eq!(feed.snapshot(false).count, 1);
        feed.set_enabled(false);
        assert!(!*settings.borrow_and_update());
        assert_eq!(feed.snapshot(false).count, 0);
    }

    #[test]
    fn handshakes_do_not_consume_or_replay_alerts() {
        let mut feed = Published::default();
        feed.update.newest = Some(json!({"title":"new"}));
        feed.update.count = 1;
        assert!(feed.snapshot(false).newest.is_none());
        assert_eq!(feed.snapshot(true).newest.unwrap()["title"], "new");
        assert!(feed.snapshot(true).newest.is_none());
        assert_eq!(feed.snapshot(true).count, 1);
    }
}

#[cfg(not(target_os = "windows"))]
fn status(enabled: bool, available: bool, error: &str) -> Value {
    json!({
        "provider": if cfg!(target_os = "macos") { "macos_notification_database" } else { "none" },
        "enabled": enabled,
        "available": available,
        "access": if !enabled { "Disabled" } else if available { "Allowed" } else { "Unavailable" },
        "error": error,
        "settings_action": "",
    })
}
