//! Top-level desktop windows. Handles are revalidated before activation.
use crate::platform::windowing::Window;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
    ShowWindow,
};
use windows::core::BOOL;

unsafe extern "system" fn collect(hwnd: HWND, context: LPARAM) -> BOOL {
    let windows = unsafe { &mut *(context.0 as *mut Vec<Window>) };
    if windows.len() >= 32 {
        return false.into();
    }
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok() {
        return true.into();
    }
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if !(1..=2048).contains(&length) {
        return true.into();
    }
    let mut text = vec![0_u16; length as usize + 1];
    let count = unsafe { GetWindowTextW(hwnd, &mut text) };
    if count <= 0 {
        return true.into();
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return true.into();
    }
    windows.push(Window {
        app: super::process::display_name(pid).unwrap_or_else(|| format!("PID {pid}")),
        title: String::from_utf16_lossy(&text[..count as usize]),
        pid: i64::from(pid),
        number: hwnd.0 as isize as i64,
    });
    true.into()
}

fn list_sync() -> Vec<Window> {
    let mut windows = Vec::new();
    let context = LPARAM((&mut windows as *mut Vec<Window>) as isize);
    // Returning false at the 32-window cap is intentional; the collected list is valid.
    let _ = unsafe { EnumWindows(Some(collect), context) };
    windows
}

pub async fn list() -> Vec<Window> {
    tokio::task::spawn_blocking(list_sync)
        .await
        .unwrap_or_default()
}

pub async fn focus(window: &Window) -> Result<&'static str, String> {
    let window = window.clone();
    tokio::task::spawn_blocking(move || {
        let hwnd = HWND(window.number as isize as *mut std::ffi::c_void);
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || i64::from(pid) != window.pid {
            return Err("Window is no longer available".into());
        }
        if unsafe { IsIconic(hwnd) }.as_bool() {
            let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
        }
        if unsafe { SetForegroundWindow(hwnd) }.as_bool() {
            Ok("Window focused")
        } else {
            Err("Windows denied foreground activation for this window".into())
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Keep the draft in the same webview. Old WebView2 runtimes may support
/// neither hint, so visibility restoration is independent of both interfaces.
pub fn set_editor_activity(window: &tauri::WebviewWindow, visible: bool) {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_3, ICoreWebView2_19,
        },
        TrySuspendCompletedHandler,
    };
    use windows::core::Interface;

    let _ = window.with_webview(move |webview| {
        // SAFETY: all controller operations run on the owning UI thread.
        unsafe {
            let controller = webview.controller();
            if visible {
                let _ = controller.SetIsVisible(true);
            }
            let Ok(core) = controller.CoreWebView2() else {
                return;
            };
            if let Ok(memory) = core.cast::<ICoreWebView2_19>() {
                let target = if visible {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                };
                let _ = memory.SetMemoryUsageTargetLevel(target);
            }
            if let Ok(page) = core.cast::<ICoreWebView2_3>() {
                if visible {
                    let _ = page.Resume();
                } else if controller.SetIsVisible(false).is_ok() {
                    let done = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                    let _ = page.TrySuspend(&done);
                }
            }
        }
    });
}
