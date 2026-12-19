//! Requests a graceful close of all top-level windows belonging to a named app.
//! Windows applications may show a save dialog or ignore WM_CLOSE.
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    WM_CLOSE,
};
use windows::core::BOOL;

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::{Win32::Foundation::CloseHandle, core::PWSTR};

pub(super) fn executable(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut path = vec![0_u16; 32768];
    let mut length = path.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { CloseHandle(handle) };
    result.ok()?;
    let path = String::from_utf16_lossy(&path[..length as usize]);
    std::path::Path::new(&path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

fn stem(file: &str) -> Option<String> {
    std::path::Path::new(file)
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
}

// Short-lived display cache only. Always re-query the PID for control actions.
pub(super) fn display_name(pid: u32) -> Option<String> {
    static NAMES: LazyLock<Mutex<HashMap<u32, (Instant, String)>>> =
        LazyLock::new(Default::default);
    const TTL: Duration = Duration::from_secs(5);
    if let Some((at, name)) = NAMES.lock().unwrap().get(&pid) {
        if at.elapsed() < TTL {
            return Some(name.clone());
        }
    }
    let name = stem(&executable(pid)?)?;
    let mut names = NAMES.lock().unwrap();
    if names.len() >= 256 {
        names.retain(|_, (at, _)| at.elapsed() < TTL);
    }
    if names.len() < 256 {
        names.insert(pid, (Instant::now(), name.clone()));
    }
    Some(name)
}

struct CloseRequest {
    name: String,
    posted: usize,
}

unsafe extern "system" fn request_close(hwnd: HWND, context: LPARAM) -> BOOL {
    let request = unsafe { &mut *(context.0 as *mut CloseRequest) };
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok() {
        return true.into();
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return true.into();
    }
    let matches = executable(pid)
        .and_then(|file| stem(&file))
        .is_some_and(|name| name.eq_ignore_ascii_case(&request.name));
    if matches && unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok() {
        request.posted += 1;
    }
    true.into()
}

pub async fn quit_app(target: &str) -> Result<(), String> {
    let name = std::path::Path::new(target)
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or("Invalid application target")?
        .to_owned();
    tokio::task::spawn_blocking(move || {
        let mut request = CloseRequest { name, posted: 0 };
        let context = LPARAM((&mut request as *mut CloseRequest) as isize);
        unsafe { EnumWindows(Some(request_close), context) }.map_err(|error| error.to_string())?;
        if request.posted > 0 {
            Ok(())
        } else {
            Err(format!("No closable window found for {}", request.name))
        }
    })
    .await
    .map_err(|error| error.to_string())?
}
