use serde_json::Value;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;
const UPDATE_ENDPOINT: &str =
    "https://github.com/RomualdYT/3Decks/releases/latest/download/latest.json";

#[tauri::command]
pub(crate) fn get_update_capability(app: AppHandle) -> Value {
    serde_json::json!({"configured": option_env!("DECKS_UPDATER_PUBKEY").is_some(), "version": app.package_info().version.to_string()})
}

async fn available_update(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let key = option_env!("DECKS_UPDATER_PUBKEY")
        .ok_or("Les mises à jour signées ne sont pas configurées pour ce build")?;
    let endpoint = url::Url::parse(UPDATE_ENDPOINT).map_err(|error| error.to_string())?;
    app.updater_builder()
        .pubkey(key)
        .endpoints(vec![endpoint])
        .map_err(|error| error.to_string())?
        .build()
        .map_err(|error| error.to_string())?
        .check()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn check_for_updates(app: AppHandle) -> Result<Value, String> {
    let available = available_update(&app).await?;
    Ok(match available {
        Some(update) => {
            serde_json::json!({"available":true,"version":update.version,"notes":update.body})
        }
        None => {
            serde_json::json!({"available":false,"version":app.package_info().version.to_string()})
        }
    })
}

#[tauri::command]
pub(crate) async fn install_update(app: AppHandle) -> Result<(), String> {
    let update = available_update(&app)
        .await?
        .ok_or("Aucune nouvelle version disponible")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|error| error.to_string())?;
    app.restart();
}
