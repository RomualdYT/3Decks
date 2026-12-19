//! Out-of-context WinEvents use the installing thread's message loop.
//! The hooks and teardown therefore stay on Tauri's main thread.
use std::{cell::RefCell, sync::Arc};
use tokio::sync::{Notify, oneshot};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE,
            EVENT_SYSTEM_FOREGROUND, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
        },
    },
};

struct Hooks {
    handles: Vec<HWINEVENTHOOK>,
    wake: Arc<Notify>,
}

thread_local! {
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
}

unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if hwnd.is_invalid() || object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    let _ = HOOKS.try_with(|hooks| {
        if let Ok(guard) = hooks.try_borrow() {
            if let Some(hooks) = guard.as_ref() {
                hooks.wake.notify_one();
            }
        }
    });
}

impl Hooks {
    fn install(wake: Arc<Notify>) -> Option<Self> {
        let mut hooks = Self {
            handles: Vec::new(),
            wake,
        };
        for (start, end) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
        ] {
            let handle = unsafe {
                SetWinEventHook(
                    start,
                    end,
                    None,
                    Some(changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if handle.is_invalid() {
                return None;
            }
            hooks.handles.push(handle);
        }
        Some(hooks)
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for handle in self.handles.drain(..) {
            let _ = unsafe { UnhookWinEvent(handle) };
        }
    }
}

pub async fn listen(app: &tauri::AppHandle, wake: Option<Arc<Notify>>) -> bool {
    let (reply, result) = oneshot::channel();
    if app
        .run_on_main_thread(move || {
            let hooks = wake.and_then(Hooks::install);
            let installed = hooks.is_some();
            HOOKS.set(hooks);
            let _ = reply.send(installed);
        })
        .is_err()
    {
        return false;
    }
    result.await.unwrap_or(false)
}
