mod clients;
mod layout;
mod pairing;
use crate::app::config::{ConfigStore, validate};
use crate::app::onboarding::OnboardingStore;
use crate::features::artwork::ArtworkCache;
use crate::features::extensions::ExtensionHost;
use crate::features::notifications::NotificationFeed;
use crate::features::telemetry::Telemetry;
use crate::platform::windowing::Window;
pub use layout::console_state;
use pairing::{CredentialFile, Pairing, new_code};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use tokio::sync::{Mutex as AsyncMutex, Notify, Semaphore, broadcast, watch};

#[derive(Clone, PartialEq)]
pub struct Status {
    pub running: bool,
    pub error: Option<String>,
    pub tcp_port: u16,
    pub discovery_port: u16,
    pub pairing_code: String,
    pub connected: usize,
    editor_visible: bool,
    pub config_revision: u64,
    pub last_event: String,
}

#[derive(Clone, Serialize)]
pub struct ClientSummary {
    pub id: u64,
    pub address: String,
    pub device_id: String,
    pub name: String,
    #[serde(skip)]
    system_dashboard: bool,
}

#[derive(Clone, Copy)]
enum ControlsPause {
    Off,
    Until(Instant),
    Indefinite,
}

impl ControlsPause {
    fn active(self, now: Instant) -> bool {
        match self {
            Self::Off => false,
            Self::Until(until) => now < until,
            Self::Indefinite => true,
        }
    }
}

pub struct Shared {
    pub(crate) app: AppHandle,
    status: Mutex<Status>,
    credentials: Mutex<CredentialFile>,
    pairing: Mutex<Pairing>,
    credentials_path: PathBuf,
    pub editor: Arc<super::editor::Editor>,
    pub config: ConfigStore,
    pub windows: RwLock<Vec<Window>>,
    pub latest_state: RwLock<Arc<Value>>,
    clients: RwLock<Vec<ClientSummary>>,
    next_client: AtomicU64,
    pub telemetry: Telemetry,
    pub audio_outputs: AsyncMutex<Option<(Instant, Value)>>,
    pub state_collection: AsyncMutex<()>,
    #[cfg(target_os = "windows")]
    pub native: crate::platform::windows::monitor::Monitor,
    pub state_requests: Arc<Notify>,
    pub stream_chat: Arc<crate::features::stream_chat::Service>,
    pub notifications: NotificationFeed,
    pub active: watch::Sender<bool>,
    pub tray_changed: Notify,
    pub artwork: Arc<Mutex<ArtworkCache>>,
    pub onboarding: OnboardingStore,
    pub extensions: Arc<tokio::sync::Mutex<ExtensionHost>>,
    pub extension_catalog: RwLock<Value>,
    pub catalog_revision: AtomicU64,
    pub extension_snapshots: RwLock<Value>,
    pub config_updates: watch::Sender<u64>,
    pub state_updates: broadcast::Sender<Arc<Value>>,
    pub lyrics_updates: broadcast::Sender<Value>,
    pub chat_updates: watch::Sender<Arc<Value>>,
    pub latest_lyrics: RwLock<Value>,
    pub revoked: broadcast::Sender<String>,
    pub actions: Semaphore,
    controls_pause: Mutex<ControlsPause>,
    pub stop: watch::Sender<bool>,
}

impl Shared {
    pub fn lyrics_directory(&self) -> Result<PathBuf, String> {
        self.app
            .path()
            .app_cache_dir()
            .map(|path| path.join("lyrics"))
            .map_err(|error| error.to_string())
    }

    pub fn new(app: AppHandle, tcp_port: u16, discovery_port: u16) -> Result<Self, String> {
        let directory = app.path().app_config_dir().map_err(|e| e.to_string())?;
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        // Preserve local test installations made before the application ID was finalized.
        if let Some(old_directory) = directory
            .parent()
            .map(|parent| parent.join("com.romualdyt.3decks.poc"))
        {
            for (source, destination) in [
                ("config.json", "config.json"),
                ("onboarding.json", "onboarding.json"),
                ("paired-consoles-poc.json", "paired-consoles.json"),
            ] {
                let from = old_directory.join(source);
                let to = directory.join(destination);
                if from.is_file() && !to.exists() {
                    let bytes = fs::read(&from)
                        .map_err(|error| format!("Could not read old {source}: {error}"))?;
                    let valid = match source {
                        "config.json" => serde_json::from_slice::<Value>(&bytes)
                            .ok()
                            .is_some_and(|document| validate(&document).is_ok()),
                        "paired-consoles-poc.json" => {
                            serde_json::from_slice::<CredentialFile>(&bytes).is_ok()
                        }
                        _ => true,
                    };
                    if valid {
                        fs::copy(&from, &to)
                            .map_err(|error| format!("Could not migrate {source}: {error}"))?;
                    }
                }
            }
        }
        let credentials_path = directory.join("paired-consoles.json");
        let config = ConfigStore::new(directory.join("config.json"))?;
        let config_revision = config.document()["revision"].as_u64().unwrap_or(0);
        let credentials = if credentials_path.exists() {
            serde_json::from_slice(&fs::read(&credentials_path).map_err(|e| e.to_string())?)
                .map_err(|e| format!("Invalid credential store: {e}"))?
        } else {
            CredentialFile::default()
        };
        let code = {
            #[cfg(debug_assertions)]
            {
                std::env::var("DECKS_TEST_PAIR_CODE")
                    .ok()
                    .filter(|value| {
                        value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_digit())
                    })
                    .unwrap_or_else(new_code)
            }
            #[cfg(not(debug_assertions))]
            {
                new_code()
            }
        };
        let (stop, _) = watch::channel(false);
        let (config_updates, _) = watch::channel(config_revision);
        let (state_updates, _) = broadcast::channel(32);
        let (lyrics_updates, _) = broadcast::channel(8);
        let stream_chat = Arc::new(crate::features::stream_chat::Service::new(
            directory.join("stream-chat.json"),
        )?);
        let (chat_updates, _) = watch::channel(Arc::new(serde_json::json!(stream_chat.snapshot())));
        let (revoked, _) = broadcast::channel(32);
        let (active, display) = watch::channel(false);
        let mut extension_host = ExtensionHost::new(directory.join("extensions"), display.clone())?;
        let state_requests = Arc::new(Notify::new());
        let notifications = NotificationFeed::start(
            &directory,
            config.feature_enabled("notifications"),
            display,
            stop.subscribe(),
            state_requests.clone(),
        );
        let extension_catalog = extension_host
            .changed_catalog()
            .unwrap_or_else(|| extension_host.catalog());
        let editor = Arc::new(super::editor::Editor::default());
        *editor.previews.write().unwrap() = super::desktop::extension_previews(&Value::Null);
        Ok(Self {
            app,
            status: Mutex::new(Status {
                running: false,
                error: None,
                tcp_port,
                discovery_port,
                pairing_code: code.clone(),
                connected: 0,
                editor_visible: false,
                config_revision,
                last_event: "Starting server…".into(),
            }),
            credentials: Mutex::new(credentials),
            pairing: Mutex::new(Pairing {
                code,
                by_ip: HashMap::new(),
                all: Vec::new(),
            }),
            credentials_path,
            extensions: Arc::new(tokio::sync::Mutex::new(extension_host)),
            extension_catalog: RwLock::new(extension_catalog),
            catalog_revision: AtomicU64::new(1),
            extension_snapshots: RwLock::new(serde_json::json!({})),
            editor: editor.clone(),
            config,
            windows: RwLock::new(Vec::new()),
            latest_state: RwLock::new(Arc::new(serde_json::json!({"type":"state.update"}))),
            clients: RwLock::new(Vec::new()),
            next_client: AtomicU64::new(1),
            telemetry: Telemetry::default(),
            audio_outputs: AsyncMutex::new(None),
            state_collection: AsyncMutex::new(()),
            #[cfg(target_os = "windows")]
            native: crate::platform::windows::monitor::Monitor::start(
                state_requests.clone(),
                editor,
            )?,
            state_requests,
            stream_chat,
            notifications,
            active,
            tray_changed: Notify::new(),
            artwork: Arc::new(Mutex::new(ArtworkCache::default())),
            onboarding: OnboardingStore::new(directory.join("onboarding.json")),
            config_updates,
            state_updates,
            lyrics_updates,
            chat_updates,
            latest_lyrics: RwLock::new(
                serde_json::json!({"type":"media.lyrics","status":"idle","lines":[]}),
            ),
            revoked,
            actions: Semaphore::new(1),
            controls_pause: Mutex::new(ControlsPause::Off),
            stop,
        })
    }

    pub fn publish_extensions(&self, catalog: Option<Value>, snapshots: Value) {
        let catalog_changed = catalog.is_some_and(|catalog| {
            let mut current = self.extension_catalog.write().unwrap();
            if *current == catalog {
                false
            } else {
                *current = catalog;
                self.catalog_revision.fetch_add(1, Ordering::SeqCst);
                true
            }
        });
        let snapshots_changed = {
            let mut current = self.extension_snapshots.write().unwrap();
            if *current == snapshots {
                false
            } else {
                *self.editor.previews.write().unwrap() =
                    super::desktop::extension_previews(&snapshots);
                *current = snapshots;
                true
            }
        };
        if catalog_changed || snapshots_changed {
            self.editor.changed();
            let _ = self.config_updates.send(self.snapshot().config_revision);
        }
    }

    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn editor_visible(&self) -> bool {
        self.status.lock().unwrap().editor_visible
    }

    pub fn set_editor_visible(&self, visible: bool) -> bool {
        let mut status = self.status.lock().unwrap();
        if status.editor_visible == visible {
            return false;
        }
        status.editor_visible = visible;
        if !visible {
            self.editor.reset();
        }
        self.update_activity(&status);
        if visible && status.connected > 0 {
            self.state_requests.notify_one();
        }
        true
    }

    fn update_activity(&self, status: &Status) {
        let active = status.connected > 0 || status.editor_visible;
        self.active.send_if_modified(|current| {
            let changed = *current != active;
            *current = active;
            changed
        });
    }

    pub fn pause_controls(&self, duration: Option<Duration>) {
        *self.controls_pause.lock().unwrap() = match duration {
            Some(value) => ControlsPause::Until(Instant::now() + value),
            None => ControlsPause::Indefinite,
        };
        self.editor.changed();
    }

    pub fn resume_controls(&self) {
        *self.controls_pause.lock().unwrap() = ControlsPause::Off;
        self.editor.changed();
    }

    pub fn tray_refresh_delay(&self) -> Duration {
        let fallback = Duration::from_secs(60);
        match *self.controls_pause.lock().unwrap() {
            ControlsPause::Until(end) => {
                end.saturating_duration_since(Instant::now()).min(fallback)
            }
            _ => fallback,
        }
    }

    pub fn controls_paused(&self) -> bool {
        let mut pause = self.controls_pause.lock().unwrap();
        if matches!(*pause, ControlsPause::Until(_)) && !pause.active(Instant::now()) {
            *pause = ControlsPause::Off;
            self.editor.changed();
        }
        pause.active(Instant::now())
    }

    pub fn update(&self, f: impl FnOnce(&mut Status)) {
        let event = {
            let mut status = self.status.lock().unwrap();
            let previous = status.clone();
            f(&mut status);
            if previous.connected != status.connected {
                self.update_activity(&status);
            }
            if previous.config_revision != status.config_revision {
                self.notifications
                    .set_enabled(self.config.feature_enabled("notifications"));
                self.config_updates.send_replace(status.config_revision);
                self.state_requests.notify_one();
            }
            if previous.connected != status.connected
                || previous.running != status.running
                || previous.error != status.error
                || previous.config_revision != status.config_revision
            {
                self.tray_changed.notify_one();
            }
            if *status != previous {
                self.editor.changed();
            }
            (status.last_event != previous.last_event).then(|| status.last_event.clone())
        };
        if let Some(event) = event {
            crate::app::logging::append(&event);
        }
    }
}

#[cfg(test)]
mod pause_tests {
    use super::ControlsPause;
    use std::time::{Duration, Instant};

    #[test]
    fn timed_pause_expires_but_indefinite_pause_does_not() {
        let now = Instant::now();
        assert!(!ControlsPause::Off.active(now));
        assert!(ControlsPause::Until(now + Duration::from_secs(10)).active(now));
        assert!(!ControlsPause::Until(now - Duration::from_secs(1)).active(now));
        assert!(ControlsPause::Indefinite.active(now));
    }
}
