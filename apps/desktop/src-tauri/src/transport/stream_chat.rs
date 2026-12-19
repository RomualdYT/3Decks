use crate::app::state::Shared;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

/// Coalesce busy chats into at most four updates per second.
/// Chat delivery stays independent of slow telemetry/media polling.
pub async fn run(shared: Arc<Shared>) {
    let mut stop = shared.stop.subscribe();
    let mut next = tokio::time::Instant::now();
    while !*stop.borrow() {
        tokio::select! {
            _ = stop.changed() => break,
            _ = shared.stream_chat.snapshot_changed.notified() => {},
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = tokio::time::sleep_until(next) => {},
        }
        let snapshot = json!(shared.stream_chat.snapshot());
        if *shared.chat_updates.borrow().as_ref() != snapshot {
            shared.chat_updates.send_replace(Arc::new(snapshot));
            shared.editor.changed();
            next = tokio::time::Instant::now() + Duration::from_millis(250);
        }
    }
}

/// Append only if the previous tail is an exact prefix of the new history.
/// A deletion, edit, badge refresh or channel switch requires a replacement.
pub(super) fn patch(previous: &Value, current: &Value, incremental: bool) -> Value {
    if incremental
        && previous["channel"] == current["channel"]
        && previous["badge_revision"] == current["badge_revision"]
    {
        if let (Some(old), Some(new)) = (
            previous["messages"].as_array(),
            current["messages"].as_array(),
        ) {
            // Only a full history can legitimately discard old rows on append.
            if new.len() >= old.len() && !old.is_empty() {
                let overlap = if new.len() == crate::features::stream_chat::HISTORY_LIMIT {
                    old.iter()
                        .position(|row| row == &new[0])
                        .map(|start| &old[start..])
                } else {
                    Some(old.as_slice())
                };
                if let Some(prefix) = overlap.filter(|rows| new.starts_with(rows)) {
                    let mut chat = serde_json::Map::new();
                    for (key, value) in current.as_object().unwrap() {
                        if key != "messages" {
                            chat.insert(key.clone(), value.clone());
                        }
                    }
                    chat.insert("append".into(), Value::Bool(true));
                    chat.insert(
                        "messages".into(),
                        Value::Array(new[prefix.len()..].to_vec()),
                    );
                    return Value::Object(chat);
                }
            }
        }
    }
    current.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_preserves_legacy_clients_and_replaces_moderated_history() {
        let old = json!({"channel":"a","messages":[1,2]});
        let next = json!({"channel":"a","messages":[1,2,3]});
        assert_eq!(patch(&old, &next, false), next);
        assert_eq!(patch(&old, &next, true)["messages"], json!([3]));
        assert_eq!(patch(&next, &old, true), old);
        for changed in [
            json!({"channel":"b","messages":[1,2,3]}),
            json!({"channel":"a","messages":[2,3]}),
        ] {
            assert_eq!(patch(&old, &changed, true), changed);
        }
    }
    #[test]
    fn chat_handles_a_rolling_history() {
        let old = json!({"messages":(0..20).collect::<Vec<_>>()});
        let new = json!({"messages":(2..22).collect::<Vec<_>>()});
        let delta = patch(&old, &new, true);
        assert_eq!(delta["append"], true);
        assert_eq!(delta["messages"], json!([20, 21]));
    }
}
