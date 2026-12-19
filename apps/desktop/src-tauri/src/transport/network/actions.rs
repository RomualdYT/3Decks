use crate::{audio, obs, platform::windowing, state::Shared, system};
use serde_json::{Value, json};

pub(super) async fn dispatch(
    shared: &Shared,
    message: &Value,
    last_mutation: &mut Option<u64>,
) -> Value {
    let kind = message.get("type").and_then(Value::as_str);
    let Some(id) = message.get("id").and_then(Value::as_u64) else {
        return action_result(0, false, "Invalid request ID");
    };
    if last_mutation.is_some_and(|previous| id <= previous) {
        return action_result(id, false, "Request already processed");
    }
    *last_mutation = Some(id);
    let Ok(action_slot) = shared.actions.acquire().await else {
        return action_result(id, false, "Server stopping");
    };
    let outcome = if shared.controls_paused() {
        Err("Controls are paused from the desktop menu".into())
    } else if kind == Some("value.set") {
        perform_value(shared, message)
            .await
            .map(|note| (note, None))
    } else if kind == Some("audio.output.select") {
        if !shared.config.feature_enabled("audio_output") {
            Err("Audio output feature is disabled".into())
        } else {
            match message.get("output").and_then(Value::as_str) {
                Some(token) => audio::select_token(token)
                    .await
                    .map(|_| ("Audio output changed", None)),
                None => Err("Audio output identifier missing".into()),
            }
        }
    } else {
        perform_button(shared, message, action_slot).await
    };
    if outcome
        .as_ref()
        .is_ok_and(|(note, _)| *note == "Audio output changed")
    {
        *shared.audio_outputs.lock().await = None;
    }
    if outcome.is_ok() {
        #[cfg(target_os = "windows")]
        shared.native.invalidate();
        shared.state_requests.notify_one();
    }
    match outcome {
        Ok((note, flag)) => {
            let mut result = action_result(id, true, note);
            if let Some(flag) = flag {
                result[flag] = json!(true);
            }
            result
        }
        Err(note) => {
            crate::app::logging::append(&format!("Action request {id} failed: {note}"));
            action_result(id, false, &note)
        }
    }
}

async fn perform_button(
    shared: &Shared,
    message: &Value,
    action_slot: tokio::sync::SemaphorePermit<'_>,
) -> Result<(&'static str, Option<&'static str>), String> {
    let page = message.get("page").and_then(Value::as_str);
    let button = message.get("button").and_then(Value::as_str);
    match (page, button) {
        (Some("__direct"), Some("volume.up")) => {
            system::change_volume(1, shared.config.volume_step())
                .await
                .map(|note| (note, None))
        }
        (Some("__direct"), Some("volume.down")) => {
            system::change_volume(-1, shared.config.volume_step())
                .await
                .map(|note| (note, None))
        }
        (Some("__direct"), Some("volume.mute_toggle")) => {
            system::perform(&json!("volume.mute_toggle"), shared.config.volume_step())
                .await
                .map(|note| (note, None))
        }
        (Some("__direct"), Some("mic.mute_toggle")) => {
            system::perform(&json!("mic.mute_toggle"), shared.config.volume_step())
                .await
                .map(|note| (note, None))
        }
        (Some("__direct"), Some("audio_output.cycle"))
            if shared.config.feature_enabled("audio_output") =>
        {
            audio::cycle().await.map(|_| ("Audio output changed", None))
        }
        (Some("__direct"), _) => Err("Direct action unavailable".into()),
        (Some(page), Some(button)) => {
            if let Some(window) = shared.dynamic_window(page, button) {
                return windowing::focus(&window).await.map(|note| (note, None));
            }
            let hold = message
                .get("hold")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let action = shared
                .dynamic_extension_action(page, button)
                .or_else(|| shared.config.resolve(page, button, hold))
                .ok_or("Unknown button")?;
            let kind = action
                .as_str()
                .or_else(|| action["type"].as_str())
                .unwrap_or("");
            match kind {
                "modal.volumes" => Ok(("Volumes", Some("open_modal"))),
                "settings.open" => Ok(("Settings", Some("open_settings"))),
                "frame.toggle" => Ok(("Frame", Some("toggle_frame"))),
                kind if kind.starts_with("media.") && !shared.config.feature_enabled("media") => {
                    Err("Media feature is disabled".into())
                }
                kind if kind.starts_with("app_volume.")
                    && !shared.config.feature_enabled("media") =>
                {
                    Err("Media feature is disabled".into())
                }
                "window.focus" => {
                    let app = action["app"].as_str().ok_or("Window app missing")?;
                    let title = action["title"].as_str().unwrap_or("");
                    let window = shared
                        .windows
                        .read()
                        .unwrap()
                        .iter()
                        .find(|window| {
                            window.app == app && (title.is_empty() || window.title == title)
                        })
                        .cloned()
                        .ok_or("Window not found")?;
                    windowing::focus(&window).await.map(|note| (note, None))
                }
                kind if kind.starts_with("audio_output.")
                    && !shared.config.feature_enabled("audio_output") =>
                {
                    Err("Audio output feature is disabled".into())
                }
                "audio_output.cycle" => {
                    audio::cycle().await.map(|_| ("Audio output changed", None))
                }
                "audio_output.set" => audio::select(
                    action["target"]
                        .as_str()
                        .ok_or("Audio output target missing")?,
                )
                .await
                .map(|_| ("Audio output changed", None)),
                kind if kind.starts_with("obs.") => {
                    let config = obs::ObsConfig::from_document(&shared.config.document())?;
                    obs::perform(&config, &action)
                        .await
                        .map(|note| (note, None))
                }
                kind if kind.starts_with("ext:") => {
                    let arguments = action
                        .get("arguments")
                        .filter(|value| value.is_object())
                        .cloned()
                        .unwrap_or_else(|| {
                            Value::Object(
                                action
                                    .as_object()
                                    .into_iter()
                                    .flat_map(|object| object.iter())
                                    .filter(|(key, _)| key.as_str() != "type")
                                    .map(|(key, value)| (key.clone(), value.clone()))
                                    .collect(),
                            )
                        });
                    // Extension commands serialize in their own runtime, not the system-action gate.
                    drop(action_slot);
                    let request = {
                        let host = shared.extensions.lock().await;
                        host.prepare_action(kind, &arguments)?
                    };
                    request
                        .run()
                        .await
                        .map(|_| ("Extension action complete", None))
                }
                _ => system::perform(&action, shared.config.volume_step())
                    .await
                    .map(|note| (note, None)),
            }
        }
        _ => Err("Invalid button request".into()),
    }
}

async fn perform_value(shared: &Shared, message: &Value) -> Result<&'static str, String> {
    let value = message
        .get("value")
        .and_then(Value::as_u64)
        .ok_or("Invalid value")?;
    match message.get("target").and_then(Value::as_str) {
        Some("media_position") if shared.config.feature_enabled("media") => {
            let state = shared.latest_state.read().unwrap().clone();
            let duration = state["media"]["duration"]
                .as_u64()
                .ok_or("Unknown track duration")?;
            if value > duration || duration > 3600 || state["media"]["seekable"] != true {
                return Err("Playback position is unavailable".into());
            }
            system::seek_media(value).await
        }
        Some("volume") if value <= 100 => system::set_volume(value as u8).await,
        Some("app_volume") if value <= 100 && shared.config.feature_enabled("media") => {
            system::set_app_volume(value as u8).await
        }
        Some("volume" | "app_volume") if value > 100 => {
            Err("Volume must be between 0 and 100".into())
        }
        Some("app_volume") => Err("Media controls are disabled".into()),
        _ => Err("Unknown value target".into()),
    }
}

fn action_result(id: u64, ok: bool, message: &str) -> Value {
    json!({"type":"action.result","id":id,"ok":ok,"message":message})
}
