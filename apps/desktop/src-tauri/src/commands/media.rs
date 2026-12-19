use crate::{app::state::Shared, audio, features, obs, system};
use serde_json::Value;
use std::sync::Arc;

#[tauri::command]
pub(crate) fn get_stream_chat(
    shared: tauri::State<'_, Arc<Shared>>,
) -> features::stream_chat::View {
    shared.stream_chat.view()
}

#[tauri::command]
pub(crate) fn configure_stream_chat(
    shared: tauri::State<'_, Arc<Shared>>,
    settings: features::stream_chat::Settings,
) -> Result<features::stream_chat::View, String> {
    shared.stream_chat.configure(settings)
}

#[tauri::command]
pub(crate) async fn authorize_stream_chat(
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<features::stream_chat::View, String> {
    shared.stream_chat.authorize().await
}

#[tauri::command]
pub(crate) async fn disconnect_stream_chat(
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<features::stream_chat::View, String> {
    shared.stream_chat.disconnect().await
}

#[tauri::command]
pub(crate) async fn open_stream_chat_authorization(
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<(), String> {
    let authorization = shared
        .stream_chat
        .view()
        .authorization
        .ok_or("authorization_expired")?;
    // The backend validates the Twitch activation URL before exposing it.
    system::perform(
        &serde_json::json!({"type":"url.open", "url":authorization.url}),
        5,
    )
    .await?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn test_obs(config: Value) -> Result<Value, String> {
    let settings =
        obs::ObsConfig::from_document(&serde_json::json!({"integrations":{"obs":config}}))?;
    obs::status(&settings).await
}

#[tauri::command]
pub(crate) async fn get_audio_outputs() -> Result<Vec<audio::Output>, String> {
    audio::outputs().await
}

#[tauri::command]
pub(crate) async fn select_audio_output(id: String) -> Result<String, String> {
    audio::select(&id).await
}

#[tauri::command]
pub(crate) async fn open_audio_settings() -> Result<(), String> {
    audio::open_settings().await
}

#[tauri::command]
pub(crate) fn get_artwork(shared: tauri::State<'_, Arc<Shared>>) -> tauri::ipc::Response {
    tauri::ipc::Response::new(shared.artwork.lock().unwrap().preview().unwrap_or_default())
}
