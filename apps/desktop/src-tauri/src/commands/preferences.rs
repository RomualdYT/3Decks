use crate::app::state::Shared;
#[cfg(windows)]
use crate::platform;
use serde_json::Value;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

#[tauri::command]
pub(crate) async fn request_notification_access(
    app: AppHandle,
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<Value, String> {
    #[cfg(target_os = "windows")]
    {
        let result = platform::windows::notifications::request_access_on_ui(&app).await?;
        let status = tokio::task::spawn_blocking(platform::windows::notifications::status)
            .await
            .map_err(|error| error.to_string())?;
        shared.notifications.permission_changed(status.clone());
        return Ok(serde_json::json!({"access":result,"status":status}));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, shared);
        Err("Notification access prompts are only implemented on Windows".into())
    }
}

#[tauri::command]
pub(crate) fn get_permission_status(shared: tauri::State<'_, Arc<Shared>>) -> Value {
    #[cfg(target_os = "macos")]
    let accessibility = {
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn AXIsProcessTrusted() -> bool;
        }
        unsafe { AXIsProcessTrusted() }
    };
    #[cfg(not(target_os = "macos"))]
    let accessibility = false;
    serde_json::json!({
        "platform": if cfg!(target_os = "macos") { "darwin" } else if cfg!(target_os = "windows") { "win32" } else { "linux" },
        "local_network": shared.snapshot().running,
        "accessibility": accessibility,
        "notifications": shared.notifications.status(),
        "automation": "prompt_on_use",
    })
}

#[tauri::command]
pub(crate) fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    if enabled {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    }
    .map_err(|error| error.to_string())?;
    app.state::<Arc<Shared>>().tray_changed.notify_one();
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn open_permission_settings(permission: String) -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    {
        let pane = match permission.as_str() {
            "notifications" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"
            }
            "accessibility" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
            "automation" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation"
            }
            _ => return Err("Unknown permission".into()),
        };
        let status = tokio::process::Command::new("/usr/bin/open")
            .arg(pane)
            .status()
            .await
            .map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("Unable to open macOS privacy settings".into());
        }
        Ok(serde_json::json!({"opened":true,"permission":permission}))
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(target_os = "windows")]
        {
            if permission != "notifications" {
                return Err(format!(
                    "Permission settings are not implemented for {permission}"
                ));
            }
            platform::windows::shell::open("ms-settings:notifications").await?;
            Ok(serde_json::json!({"opened":true,"permission":permission}))
        }
        #[cfg(not(target_os = "windows"))]
        Err(format!(
            "Permission settings are not implemented for {permission} on this platform"
        ))
    }
}
