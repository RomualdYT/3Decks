use crate::{
    app::{self, desktop, onboarding, state::Shared},
    platform,
};
use serde_json::Value;
use std::sync::Arc;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub(crate) async fn open_community() -> Result<(), String> {
    let community: Value =
        serde_json::from_str(include_str!("../../../../../resources/community.json"))
            .map_err(|error| error.to_string())?;
    let url = community["invite_url"]
        .as_str()
        .ok_or("Missing community invitation")?;
    #[cfg(target_os = "windows")]
    {
        return platform::windows::shell::open(url).await;
    }
    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(target_os = "macos")]
        let program = "/usr/bin/open";
        #[cfg(not(target_os = "macos"))]
        let program = "xdg-open";
        let status = tokio::process::Command::new(program)
            .arg(url)
            .status()
            .await
            .map_err(|error| error.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("Unable to open community invitation".into())
        }
    }
}

#[tauri::command]
pub(crate) fn get_config(shared: tauri::State<'_, Arc<Shared>>) -> Value {
    shared.config.document()
}

#[tauri::command]
pub(crate) fn get_catalog(shared: tauri::State<'_, Arc<Shared>>) -> Result<Value, String> {
    desktop::catalog(&shared)
}

#[tauri::command]
pub(crate) async fn get_editor_state(
    shared: tauri::State<'_, Arc<Shared>>,
    since: Option<u64>,
) -> Result<app::editor::Update, String> {
    let shared = shared.inner().clone();
    tokio::task::spawn_blocking(move || shared.editor.read(&shared, since))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn get_apps(shared: tauri::State<'_, Arc<Shared>>) -> Result<Value, String> {
    let result = desktop::apps(&shared);
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let mut names: Vec<String> = result["apps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|name| name.as_str().map(str::to_owned))
            .collect();
        #[cfg(target_os = "windows")]
        names.extend(platform::windows::applications::names().await);
        #[cfg(target_os = "macos")]
        names.extend(platform::macos::applications::names().await);
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        return Ok(serde_json::json!({"apps": names}));
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    Ok(result)
}

#[tauri::command]
pub(crate) async fn get_extensions(shared: tauri::State<'_, Arc<Shared>>) -> Result<Value, String> {
    Ok(shared.extensions.lock().await.describe())
}

#[tauri::command]
pub(crate) async fn manage_extension(
    app: AppHandle,
    shared: tauri::State<'_, Arc<Shared>>,
    mut request: Value,
) -> Result<Value, String> {
    if request["operation"] == "install" {
        let (send, receive) = tokio::sync::oneshot::channel();
        app.dialog()
            .file()
            .add_filter("3Decks extensions", &["3deckext", "zip"])
            .pick_file(move |path| {
                let _ = send.send(path);
            });
        let selected = receive.await.map_err(|error| error.to_string())?;
        let Some(selected) = selected else {
            return Ok(serde_json::json!({"cancelled":true}));
        };
        let path = selected
            .as_path()
            .ok_or("Import requires a local archive")?;
        request["path"] = serde_json::json!(path.to_string_lossy());
    }
    let mut host = shared.extensions.lock().await;
    let result = host.manage(request).await?;
    host.refresh();
    shared.publish_extensions(host.changed_catalog(), host.snapshots());
    Ok(result)
}

#[tauri::command]
pub(crate) fn rotate_pairing(shared: tauri::State<'_, Arc<Shared>>) -> Value {
    let code = shared.rotate_pairing();
    serde_json::json!({"required":true,"code":code,"expires_in":0})
}

#[tauri::command]
pub(crate) fn revoke_paired_device(
    shared: tauri::State<'_, Arc<Shared>>,
    device_id: String,
) -> Result<Value, String> {
    Ok(serde_json::json!({"revoked":shared.revoke_device(&device_id)?}))
}

#[tauri::command]
pub(crate) fn save_config(
    shared: tauri::State<'_, Arc<Shared>>,
    document: Value,
) -> Result<Value, String> {
    let saved = shared.config.save(document)?;
    let revision = saved["revision"].as_u64().unwrap_or(0);
    shared.update(|s| {
        s.config_revision = revision;
        s.last_event = format!("Configuration saved (revision {revision})");
    });
    Ok(saved)
}

#[tauri::command]
pub(crate) fn get_onboarding(shared: tauri::State<'_, Arc<Shared>>) -> onboarding::Progress {
    shared.onboarding.read()
}

#[tauri::command]
pub(crate) fn save_onboarding(
    shared: tauri::State<'_, Arc<Shared>>,
    step: u8,
    completed: bool,
) -> Result<onboarding::Progress, String> {
    shared.onboarding.save(step, completed)
}
