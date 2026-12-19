use super::{Shared, Window};
use serde_json::Value;

fn extension_text(value: &Value, locale: &str, max_bytes: usize) -> String {
    let text = value
        .as_str()
        .or_else(|| value[locale].as_str())
        .or_else(|| value["en"].as_str())
        .unwrap_or("");
    let mut output = String::new();
    for character in text.chars() {
        if output.len() + character.len_utf8() > max_bytes {
            break;
        }
        output.push(character);
    }
    output
}

/// Resolve extension text per connected console, preserving bilingual data in
/// the shared desktop snapshot. Limits match the console's UTF-8 buffers.
pub fn console_state(mut state: Value, locale: &str) -> Value {
    if let Some(panels) = state["extension_panels"].as_array_mut() {
        for panel in panels {
            panel["title"] = Value::String(extension_text(&panel["title"], locale, 64));
            if let Some(cards) = panel["cards"].as_array_mut() {
                for card in cards {
                    for (field, limit) in [("label", 24), ("detail", 64)] {
                        card[field] = Value::String(extension_text(&card[field], locale, limit));
                    }
                }
            }
        }
    }
    state
}

impl Shared {
    pub fn config_snapshot(&self, locale: &str) -> Value {
        let mut snapshot = self.config.snapshot(locale);
        let document = self.config.shared_document();
        let windows = self.windows.read().unwrap();
        if let (Some(pages), Some(configured)) = (
            snapshot["pages"].as_array_mut(),
            document["pages"].as_array(),
        ) {
            for (page, source) in pages.iter_mut().zip(configured) {
                if source["source"].as_str() == Some("windows")
                    && source["layout"].as_str() == Some("list")
                {
                    page["entries"] = Value::Array(
                        windows
                            .iter()
                            .enumerate()
                            .map(|(index, window)| window.entry(index == 0))
                            .collect(),
                    );
                }
                if let Some(reference) = source["source"]
                    .as_str()
                    .and_then(|value| value.strip_prefix("ext:"))
                {
                    if let Some((id, name)) = reference.split_once('/') {
                        let snapshots = self.extension_snapshots.read().unwrap();
                        let entries = snapshots[id]["sources"][name].as_array();
                        let render: Vec<Value> = entries.into_iter().flatten().take(32).enumerate().map(|(index, entry)| {
                            let label = extension_text(&entry["label"], locale, 24);
                            let detail = extension_text(&entry["detail"], locale, 40);
                            let mut rendered = serde_json::json!({"id":entry["id"],"label":label,"icon":entry["icon"],"color":entry["color"],"active":entry["active"]});
                            if source["layout"] == "list" { rendered["detail"] = serde_json::json!(detail); }
                            else { rendered["slot"] = serde_json::json!(index); }
                            rendered
                        }).collect();
                        if source["layout"] == "list" {
                            page["entries"] = serde_json::json!(render);
                        } else {
                            page["buttons"] =
                                serde_json::json!(render.into_iter().take(6).collect::<Vec<_>>());
                        }
                    }
                }
            }
        }
        snapshot
    }

    pub fn dynamic_window(&self, page: &str, id: &str) -> Option<Window> {
        let document = self.config.shared_document();
        let configured = document["pages"]
            .as_array()?
            .iter()
            .find(|item| item["id"].as_str() == Some(page))?;
        if configured["source"].as_str() != Some("windows") {
            return None;
        }
        self.windows
            .read()
            .unwrap()
            .iter()
            .find(|window| window.id() == id)
            .cloned()
    }

    pub fn dynamic_extension_action(&self, page: &str, button: &str) -> Option<Value> {
        let document = self.config.shared_document();
        let configured = document["pages"]
            .as_array()?
            .iter()
            .find(|item| item["id"].as_str() == Some(page))?;
        let reference = configured["source"].as_str()?.strip_prefix("ext:")?;
        let (id, name) = reference.split_once('/')?;
        let snapshots = self.extension_snapshots.read().unwrap();
        let entry = snapshots[id]["sources"][name]
            .as_array()?
            .iter()
            .find(|entry| entry["id"].as_str() == Some(button))?;
        let action = entry["action"]["id"].as_str()?;
        Some(
            serde_json::json!({"type":format!("ext:{id}/{action}"),"arguments":entry["action"]["arguments"]}),
        )
    }
}
