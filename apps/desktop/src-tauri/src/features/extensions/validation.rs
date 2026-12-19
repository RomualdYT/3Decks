use super::{MAX_MESSAGE, portable_path};
use serde_json::{Value, json};
use std::path::Component;
use std::{collections::HashSet, fs, path::Path};

pub(super) fn parse_reference(value: &str) -> Option<(&str, &str)> {
    let rest = value.strip_prefix("ext:")?;
    let (id, name) = rest.split_once('/')?;
    if valid_id(id) && valid_key(name) {
        Some((id, name))
    } else {
        None
    }
}
fn valid_id(value: &str) -> bool {
    (3..=48).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_lowercase())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}
fn valid_key(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_lowercase())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}
pub(super) fn load_manifest(root: &Path) -> Result<Value, String> {
    let path = root.join("extension.json");
    if path.metadata().map_err(|e| e.to_string())?.len() > MAX_MESSAGE as u64 {
        return Err("Manifest exceeds 64 KiB".into());
    }
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let mut value: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if value["api_version"] != 1 {
        return Err("Unsupported extension API".into());
    }
    let id = value["id"].as_str().ok_or("Extension ID missing")?;
    if !valid_id(id) {
        return Err("Invalid extension ID".into());
    }
    if !value["version"]
        .as_str()
        .is_some_and(|version| version.len() < 65 && version.split('.').count() >= 3)
    {
        return Err("Invalid extension version".into());
    }
    for field in ["name", "description"] {
        if !value[field].is_string() && !value[field]["en"].is_string() {
            return Err(format!("{field}: English text required"));
        }
    }
    if !value["author"]
        .as_str()
        .is_some_and(|author| !author.is_empty() && author.len() <= 100)
    {
        return Err("Invalid author".into());
    }
    if value["runtime"] != "native" {
        return Err("Only native extension packages are supported".into());
    }
    if value.get("command").is_some() || value.get("entrypoint").is_some() {
        return Err("Native extensions declare binaries, not commands or scripts".into());
    }
    let binaries = value["binaries"]
        .as_object()
        .ok_or("Native binaries missing")?;
    if binaries.is_empty() || binaries.len() > 6 {
        return Err("Expected 1–6 native binaries".into());
    }
    let mut platforms = HashSet::new();
    for (target, binary) in binaries {
        if !matches!(
            target.as_str(),
            "darwin-aarch64"
                | "darwin-x86_64"
                | "win32-aarch64"
                | "win32-x86_64"
                | "linux-aarch64"
                | "linux-x86_64"
        ) {
            return Err("Unsupported native target".into());
        }
        let relative = portable_path(binary.as_str().ok_or("Invalid native binary path")?)?;
        if relative.components().next() != Some(Component::Normal("bin".as_ref()))
            || !root.join(&relative).is_file()
            || root.join(&relative).is_symlink()
        {
            return Err("Native binary must be a package-local file in bin/".into());
        }
        platforms.insert(target.split('-').next().unwrap());
    }
    let mut platforms: Vec<_> = platforms.into_iter().collect();
    platforms.sort_unstable();
    value["platforms"] = json!(platforms);
    if !value["platforms"].as_array().is_some_and(|platforms| {
        !platforms.is_empty()
            && platforms
                .iter()
                .all(|platform| matches!(platform.as_str(), Some("darwin" | "win32" | "linux")))
    }) {
        return Err("Invalid extension platforms".into());
    }
    if !value["permissions"].is_array() {
        value["permissions"] = json!([]);
    }
    if !value["permissions"].as_array().is_some_and(|permissions| {
        permissions.iter().all(|permission| {
            matches!(
                permission.as_str(),
                Some("network" | "filesystem" | "system" | "notifications")
            )
        })
    }) {
        return Err("Invalid extension permission".into());
    }
    if !value["settings"].is_array() {
        value["settings"] = json!([]);
    }
    if value["settings"]
        .as_array()
        .is_some_and(|settings| settings.len() > 16)
    {
        return Err("Too many extension settings".into());
    }
    if let Some(settings) = value["settings"].as_array_mut() {
        let mut names = HashSet::new();
        for field in settings {
            let name = field["name"]
                .as_str()
                .ok_or("Setting name missing")?
                .to_owned();
            if !valid_key(&name) || !names.insert(name.clone()) {
                return Err("Invalid or duplicate setting name".into());
            }
            let kind = field["type"].as_str().unwrap_or("text").to_owned();
            if !matches!(
                kind.as_str(),
                "text" | "password" | "number" | "boolean" | "select"
            ) {
                return Err("Invalid setting type".into());
            }
            if kind == "password" && !field["default"].is_null() {
                return Err("Password defaults are forbidden".into());
            }
            field["type"] = json!(kind);
            if field["label"].is_null() {
                field["label"] = json!(name);
            }
            if field["description"].is_null() {
                field["description"] = json!("");
            }
            if field["required"].is_null() {
                field["required"] = json!(false);
            }
            if kind == "select"
                && !field["choices"]
                    .as_array()
                    .is_some_and(|choices| (1..=32).contains(&choices.len()))
            {
                return Err("Select setting needs 1–32 choices".into());
            }
        }
    }
    let interval = value["poll_interval"].as_f64().unwrap_or(2.0);
    if !(0.5..=60.0).contains(&interval) {
        return Err("Invalid poll interval".into());
    }
    value["poll_interval"] = json!(interval);
    for (group, max) in [("actions", 32), ("sources", 8), ("dashboards", 8)] {
        if !value[group].is_array() {
            value[group] = json!([]);
        }
        let items = value[group].as_array_mut().unwrap();
        if items.len() > max {
            return Err(format!("Too many {group}"));
        }
        let mut seen = HashSet::new();
        for entry in items {
            let name = entry["id"]
                .as_str()
                .ok_or("Contribution ID missing")?
                .to_owned();
            if !valid_key(&name) || !seen.insert(name) {
                return Err(format!("Invalid or duplicate {group} ID"));
            }
            if !entry["title"].is_string() && !entry["title"]["en"].is_string() {
                return Err(format!("{group} title is required"));
            }
            if entry["description"].is_null() {
                entry["description"] = entry["title"].clone();
            }
            if entry["icon"].is_null() {
                entry["icon"] = json!("app");
            }
            if entry["color"].is_null() {
                entry["color"] = json!("#66CB10");
            }
            if !entry["icon"].as_str().is_some_and(|icon| icon.len() <= 16)
                || !entry["color"].as_str().is_some_and(color_ok)
            {
                return Err(format!("Invalid {group} icon or color"));
            }
        }
    }
    if let Some(actions) = value["actions"].as_array_mut() {
        for action in actions {
            if !action["arguments"].is_array() {
                action["arguments"] = json!([]);
            }
        }
    }
    Ok(value)
}

pub(super) fn validate_values(specs: &Value, values: &Value) -> Result<Value, String> {
    let supplied = values.as_object().ok_or("Parameters must be an object")?;
    let fields = specs.as_array().ok_or("Invalid field declarations")?;
    if fields.len() > 16 {
        return Err("Too many fields".into());
    }
    let mut output = serde_json::Map::new();
    for key in supplied.keys() {
        if !fields.iter().any(|field| field["name"] == *key) {
            return Err(format!("Unknown field: {key}"));
        }
    }
    for field in fields {
        let name = field["name"].as_str().ok_or("Field name missing")?;
        if !valid_key(name) {
            return Err("Invalid field name".into());
        }
        let value = supplied.get(name).or_else(|| field.get("default"));
        if let Some(value) = value {
            let kind = field["type"].as_str().unwrap_or("text");
            let valid = match kind {
                "boolean" => value.is_boolean(),
                "number" => value.as_f64().is_some_and(|number| {
                    number.is_finite()
                        && number >= field["min"].as_f64().unwrap_or(f64::NEG_INFINITY)
                        && number <= field["max"].as_f64().unwrap_or(f64::INFINITY)
                }),
                "select" => value.as_str().is_some_and(|text| {
                    field["choices"]
                        .as_array()
                        .is_some_and(|choices| choices.iter().any(|choice| choice["value"] == text))
                }),
                "text" | "password" => value.as_str().is_some_and(|text| text.len() <= 2048),
                _ => false,
            };
            if !valid {
                return Err(format!("Invalid {name} value"));
            }
            output.insert(name.to_owned(), value.clone());
        } else if field["required"] == true {
            return Err(format!("{name} is required"));
        }
    }
    Ok(Value::Object(output))
}
pub(super) fn validate_snapshot(manifest: &Value, raw: &Value) -> Result<(), String> {
    if !raw.is_object() || serde_json::to_vec(raw).map_err(|e| e.to_string())?.len() > 60_000 {
        return Err("Extension poll must be a bounded object".into());
    }
    if let Some(states) = raw["states"].as_object() {
        if states.len() > 32
            || states
                .iter()
                .any(|(key, value)| !valid_key(key) || !value.is_boolean())
        {
            return Err("Invalid extension states".into());
        }
    }
    for group in ["sources", "dashboards"] {
        let Some(values) = raw[group].as_object() else {
            continue;
        };
        let declared: HashSet<_> = manifest[group]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item["id"].as_str())
            .collect();
        if values.keys().any(|name| !declared.contains(name.as_str())) {
            return Err(format!("Undeclared {group}"));
        }
        for value in values.values() {
            if group == "sources" {
                let entries = value.as_array().ok_or("Source must be a list")?;
                if entries.len() > 32 {
                    return Err("Too many source entries".into());
                }
                let mut seen = HashSet::new();
                for entry in entries {
                    let id = entry["id"].as_str().ok_or("Source entry ID missing")?;
                    if !valid_key(id) || !seen.insert(id) {
                        return Err("Invalid or duplicate source entry".into());
                    }
                    if !localized_ok(&entry["label"], 64) || !localized_ok(&entry["detail"], 80) {
                        return Err("Source label or detail exceeds limit".into());
                    }
                    if !entry["icon"].as_str().is_some_and(|icon| icon.len() <= 16)
                        || !entry["color"].as_str().is_some_and(color_ok)
                        || !entry["active"].is_boolean()
                    {
                        return Err("Invalid source entry display fields".into());
                    }
                    let action = entry["action"]["id"]
                        .as_str()
                        .ok_or("Source action missing")?;
                    let spec = manifest["actions"]
                        .as_array()
                        .and_then(|items| items.iter().find(|item| item["id"] == action))
                        .ok_or("Source action undeclared")?;
                    validate_values(&spec["arguments"], &entry["action"]["arguments"])?;
                }
            } else {
                let cards = value["cards"].as_array().ok_or("Dashboard cards missing")?;
                if cards.len() > 4 || !localized_ok(&value["title"], 64) {
                    return Err("Invalid dashboard".into());
                }
                for card in cards {
                    if !localized_ok(&card["label"], 48)
                        || !card["value"].as_str().is_some_and(|text| text.len() <= 40)
                        || !localized_ok(&card["detail"], 80)
                    {
                        return Err("Invalid dashboard card".into());
                    }
                }
            }
        }
    }
    Ok(())
}
fn localized_ok(value: &Value, max: usize) -> bool {
    value.as_str().is_some_and(|text| text.len() <= max)
        || value["en"].as_str().is_some_and(|text| text.len() <= max)
}
fn color_ok(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}
