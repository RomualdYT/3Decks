use crate::{artwork, audio, state::Shared, system};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const AUDIO_OUTPUT_INTERVAL: Duration = Duration::from_secs(if cfg!(windows) { 60 } else { 5 });

// Protocol 1 treats missing fields as unchanged. Always keep the heartbeat,
// media clock, localized extensions and transient alerts. Each connection
// compares against its own last successful write, even after receiver lag.
pub(super) fn state_patch(previous: &Value, current: &Value) -> Value {
    let Some(fields) = current.as_object() else {
        return current.clone();
    };
    Value::Object(
        fields
            .iter()
            .filter(|(key, value)| {
                matches!(
                    key.as_str(),
                    "type"
                        | "media"
                        | "extension_panels"
                        | "extension_buttons"
                        | "notification_new"
                ) || previous.get(key) != Some(*value)
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

fn unavailable_outputs() -> Value {
    json!({
        "audio_output": "",
        "audio_output_mode": "unavailable",
        "audio_output_count": 0,
        "audio_output_options": [],
    })
}

fn output_options(devices: &[audio::Output]) -> Value {
    const LIMIT: usize = 12;
    let current = devices.iter().find(|output| output.is_default);
    let mut visible: Vec<_> = devices.iter().take(LIMIT).collect();
    if let Some(default) = current {
        if !visible.iter().any(|output| output.is_default) {
            visible.truncate(LIMIT - 1);
            visible.push(default);
        }
    }
    let options = visible
        .into_iter()
        .map(|output| {
            json!({
                "id": audio::output_token(&output.id),
                "name": output.name,
                "active": output.is_default,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "audio_output": current.map(|device| device.name.as_str()).unwrap_or_default(),
        "audio_output_mode": if cfg!(target_os = "macos") { "direct" } else { "host_only" },
        "audio_output_count": devices.len(),
        "audio_output_options": options,
    })
}

async fn cached_outputs(shared: &Shared, devices_changed: bool) -> Value {
    let mut cache = shared.audio_outputs.lock().await;
    if !devices_changed {
        if let Some((expires, options)) = &*cache {
            if *expires > Instant::now() {
                return options.clone();
            }
        }
    }
    // Build console options and opaque IDs once per device list.
    let (options, ttl) = match audio::outputs().await {
        Ok(devices) => (output_options(&devices), AUDIO_OUTPUT_INTERVAL),
        Err(_) => (unavailable_outputs(), Duration::from_secs(5)),
    };
    *cache = Some((Instant::now() + ttl, options.clone()));
    options
}

fn merge(state: &mut Value, fields: Value) {
    if let (Some(state), Value::Object(fields)) = (state.as_object_mut(), fields) {
        state.extend(fields);
    }
}

pub(super) async fn collect_state(shared: &Shared, announce: bool) -> Arc<Value> {
    // Handshakes and periodic updates share one collector to avoid concurrent COM scans.
    let _collection = shared.state_collection.lock().await;
    let art_enabled = shared.config.feature_enabled("media_artwork");
    let snapshot = system::state_snapshot(
        #[cfg(target_os = "windows")]
        &shared.native,
        shared.config.feature_enabled("media"),
        art_enabled,
    )
    .await;
    let mut state = snapshot.state.into_value();
    let artwork_bytes = snapshot.artwork_bytes;
    let artwork_key = snapshot.artwork_key;
    let art_url = state["media"]["art_url"].as_str().unwrap_or("").to_owned();
    if let Some(media) = state["media"].as_object_mut() {
        media.remove("art_url");
    }
    if let (Some(key), Some(bytes)) = (artwork_key.filter(|_| art_enabled), artwork_bytes) {
        artwork::refresh_bytes(shared.artwork.clone(), &key, &bytes).await;
    } else {
        artwork::refresh(
            shared.artwork.clone(),
            if art_enabled { &art_url } else { "" },
        )
        .await;
    }
    if state["media"].is_object() {
        shared.artwork.lock().unwrap().decorate(&mut state["media"]);
    }
    let update = shared.notifications.snapshot(announce);
    state["notification_count"] = json!(update.count);
    state["notifications"] = Value::Array(update.notifications);
    if let Some(newest) = update.newest {
        state["notification_new"] = newest;
    }
    let outputs = if shared.config.feature_enabled("audio_output") {
        cached_outputs(shared, snapshot.devices_changed).await
    } else {
        unavailable_outputs()
    };
    merge(&mut state, outputs);
    if shared.config.feature_enabled("system_stats") {
        merge(
            &mut state,
            shared
                .telemetry
                .sample(!announce || shared.needs_system_stats())
                .await,
        );
    }
    let extension_snapshots = shared.extension_snapshots.read().unwrap();
    let config = shared.config.shared_document();
    let mut extension_panels = Vec::new();
    let mut extension_buttons = Vec::new();
    if let Some(pages) = config["pages"].as_array() {
        for page in pages {
            let page_id = page["id"].as_str().unwrap_or("");
            if let Some(reference) = page["dashboard"]
                .as_str()
                .and_then(|value| value.strip_prefix("ext:"))
            {
                if let Some((id, name)) = reference.split_once('/') {
                    let panel = extension_snapshots[id]["dashboards"][name].clone();
                    let panel = if panel.is_object() {
                        panel
                    } else {
                        json!({"title":{"en":"Extension unavailable","fr":"Extension indisponible"},"status":"warning","cards":[]})
                    };
                    let mut panel = panel;
                    panel["page"] = json!(page_id);
                    extension_panels.push(panel);
                }
            }
            if let Some(buttons) = page["buttons"].as_array() {
                for button in buttons {
                    if let Some(reference) = button["action"]["type"]
                        .as_str()
                        .and_then(|value| value.strip_prefix("ext:"))
                    {
                        if let Some((id, name)) = reference.split_once('/') {
                            let ready = extension_snapshots.get(id).is_some();
                            let active = extension_snapshots[id]["states"][name]
                                .as_bool()
                                .unwrap_or(false);
                            extension_buttons.push(json!({"page":page_id,"id":button["id"],"available":ready,"active":active}));
                        }
                    }
                }
            }
        }
    }
    drop(extension_snapshots);
    state["extension_panels"] = Value::Array(extension_panels);
    state["extension_buttons"] = Value::Array(extension_buttons);
    let state = Arc::new(state);
    let mut latest = shared.latest_state.write().unwrap();
    if latest.as_ref() != state.as_ref() {
        *latest = state.clone();
        shared.editor.changed();
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_options_keep_the_default_in_the_console_limit() {
        let devices = (0..15)
            .map(|i| audio::Output {
                id: format!("device-{i}"),
                name: i.to_string(),
                is_default: i == 14,
            })
            .collect::<Vec<_>>();
        let state = output_options(&devices);
        assert_eq!(state["audio_output"], "14");
        assert_eq!(state["audio_output_count"], 15);
        let options = state["audio_output_options"].as_array().unwrap();
        assert_eq!(options.len(), 12);
        assert_eq!(options[11]["active"], true);
        assert_eq!(options[11]["id"], audio::output_token("device-14"));
    }

    #[test]
    fn patches_keep_alerts_and_explicit_resets() {
        let before = json!({"type":"state.update","notifications":[1],"media":{"title":"Song"},"volume":5,"notification_new":{"id":"a"}});
        let after = json!({"type":"state.update","notifications":[],"media":null,"volume":5,"notification_new":{"id":"a"}});
        let patch = state_patch(&before, &after);
        assert!(patch.get("volume").is_none());
        assert_eq!(patch["type"], "state.update");
        assert_eq!(patch.get("media"), Some(&Value::Null));
        assert_eq!(patch["notifications"], json!([]));
        assert_eq!(patch["notification_new"]["id"], "a");
    }
}
