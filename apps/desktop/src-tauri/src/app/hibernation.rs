//! A suspended Windows editor can release its webview after five minutes.
//! The draft can contain credentials. It must never enter logs or web storage.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;
#[cfg(windows)]
use tauri::Manager;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Session {
    draft: Option<Value>,
    page: String,
    slot: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Sleep {
    generation: u64,
    minimized: bool,
    checkpoint: Option<Session>,
    resume: Option<Session>,
    #[cfg(windows)]
    timer: Option<tauri::async_runtime::JoinHandle<()>>,
}

impl Sleep {
    #[cfg(any(windows, test))]
    fn transition(&mut self, minimized: bool) -> u64 {
        #[cfg(windows)]
        if let Some(task) = self.timer.take() {
            task.abort();
        }
        self.generation = self.generation.wrapping_add(1);
        self.minimized = minimized;
        self.checkpoint = None;
        self.generation
    }

    fn accept(&mut self, generation: u64, session: Session) {
        if self.minimized && self.generation == generation {
            self.checkpoint = Some(session);
        }
    }

    #[cfg(any(windows, test))]
    fn commit(&mut self, generation: u64) -> bool {
        if self.minimized && self.generation == generation {
            if let Some(session) = self.checkpoint.take() {
                self.resume = Some(session);
                return true;
            }
        }
        false
    }
}

#[tauri::command]
pub(crate) fn editor_checkpoint(
    state: tauri::State<'_, Mutex<Sleep>>,
    generation: u64,
    session: Session,
) {
    state.lock().unwrap().accept(generation, session);
}

#[tauri::command]
pub(crate) fn editor_resume(state: tauri::State<'_, Mutex<Sleep>>) -> Option<Session> {
    state.lock().unwrap().resume.clone()
}

#[tauri::command]
pub(crate) fn editor_resumed(state: tauri::State<'_, Mutex<Sleep>>) {
    state.lock().unwrap().resume = None;
}

#[cfg(windows)]
pub fn cancel(app: &tauri::AppHandle) {
    app.state::<Mutex<Sleep>>()
        .lock()
        .unwrap()
        .transition(false);
}

#[cfg(windows)]
pub fn activity(window: tauri::WebviewWindow, visible: bool) {
    use crate::platform::windows::windowing::set_editor_activity;
    use std::time::Duration;
    use tauri::Emitter;
    const HIBERNATE_AFTER: Duration = Duration::from_secs(300);

    let app = window.app_handle().clone();
    let state = app.state::<Mutex<Sleep>>();
    let generation = state.lock().unwrap().transition(!visible);
    if visible {
        set_editor_activity(&window, true);
        return;
    }
    let _ = window.emit("editor-prepare-sleep", generation);
    let handle = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        // Give the webview time to checkpoint. No reply means suspension only.
        tokio::time::sleep(Duration::from_millis(650)).await;
        schedule(&handle, generation, false);
        tokio::time::sleep(HIBERNATE_AFTER).await;
        schedule(&handle, generation, true);
    });
    let mut sleep = state.lock().unwrap();
    if sleep.generation == generation {
        sleep.timer = Some(task);
    } else {
        task.abort();
    }
}

#[cfg(windows)]
fn schedule(app: &tauri::AppHandle, generation: u64, release: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window("main") else {
            return;
        };
        if !window.is_minimized().unwrap_or(false) {
            return;
        }
        let state = handle.state::<Mutex<Sleep>>();
        if release {
            let confirmed = state.lock().unwrap().commit(generation);
            if confirmed && window.destroy().is_err() {
                state.lock().unwrap().resume = None;
            }
        } else if state.lock().unwrap().generation == generation {
            crate::platform::windows::windowing::set_editor_activity(&window, false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Session {
        Session {
            draft: Some(serde_json::json!({"revision":3})),
            page: "audio".into(),
            slot: Some(2),
        }
    }
    #[test]
    fn only_a_confirmed_current_minimization_can_release_the_editor() {
        let mut sleep = Sleep::default();
        let stale = sleep.transition(true);
        assert!(!sleep.commit(stale));
        sleep.accept(stale, session());
        sleep.transition(false);
        let current = sleep.transition(true);
        sleep.accept(stale, session());
        assert!(!sleep.commit(stale));
        assert!(!sleep.commit(current));
        sleep.accept(current, session());
        assert!(sleep.commit(current));
        sleep.transition(false);
        let saved = sleep.resume.unwrap();
        assert_eq!(saved.page, "audio");
        assert_eq!(saved.slot, Some(2));
        assert_eq!(saved.draft.unwrap()["revision"], 3);
    }
}
