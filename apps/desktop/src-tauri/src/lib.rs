mod app;
mod commands;
mod features;
mod platform;
mod transport;

use app::{logging, state, tray};
use features::{artwork, obs};
use platform::{audio, system};
use transport::{network, protocol};

use state::Shared;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_window_state::{AppHandleExt as WindowStateAppExt, StateFlags};

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|arg| arg == "--tray-only") {
                // On Windows this callback runs inside synchronous WM_COPYDATA.
                // Return before creating WebView2 and serialize with tray activation.
                tray::request_editor(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(if cfg!(target_os = "windows") {
                    StateFlags::all().difference(StateFlags::DECORATIONS)
                } else {
                    StateFlags::all()
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--tray-only"]),
        ))
        .setup(|app| {
            logging::init(app.handle()).map_err(std::io::Error::other)?;
            if let Some(key) = option_env!("DECKS_UPDATER_PUBKEY") {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().pubkey(key).build())?;
            }
            let tcp_port = port_from_env("DECKS_TCP_PORT", 38123);
            let discovery_port = port_from_env("DECKS_DISCOVERY_PORT", 38122);
            let shared = Arc::new(
                Shared::new(app.handle().clone(), tcp_port, discovery_port)
                    .map_err(std::io::Error::other)?,
            );
            app.manage(std::sync::Mutex::new(app::hibernation::Sleep::default()));
            app.manage(shared.clone());
            tauri::async_runtime::spawn(app::editor::run(shared.clone()));
            let chat = shared.stream_chat.clone();
            let chat_stop = shared.stop.subscribe();
            tauri::async_runtime::spawn(async move {
                chat.run(chat_stop).await;
            });
            let tray_menu = tray::TrayMenu::install(app.handle())?;
            app.manage(tray_menu);
            app.state::<tray::TrayMenu>().refresh(app.handle(), &shared);
            if std::env::var("DECKS_START_TRAY_ONLY").as_deref() != Ok("1")
                && !std::env::args().any(|arg| arg == "--tray-only")
            {
                open_editor_at(app.handle(), "")?;
            }
            tauri::async_runtime::spawn(async move {
                if let Err(error) = network::run(shared.clone()).await {
                    shared.update(|s| {
                        s.running = false;
                        s.last_event = format!("Server unavailable: {error}");
                        s.error = Some(error);
                    });
                }
            });
            let menu_app = app.handle().clone();
            let menu_shared = app.state::<Arc<Shared>>().inner().clone();
            tauri::async_runtime::spawn(async move {
                let mut stop = menu_shared.stop.subscribe();
                while !*stop.borrow() {
                    // External autostart changes have no native menu event.
                    tokio::select! {
                        _ = stop.changed() => break,
                        _ = menu_shared.tray_changed.notified() => {},
                        _ = tokio::time::sleep(menu_shared.tray_refresh_delay()) => {},
                    }
                    let Some(menu) = menu_app.try_state::<tray::TrayMenu>() else {
                        break;
                    };
                    menu.refresh(&menu_app, &menu_shared);
                }
            });
            #[cfg(debug_assertions)]
            if let Ok(milliseconds) = std::env::var("DECKS_TEST_CLOSE_AFTER_MS")
                .unwrap_or_default()
                .parse::<u64>()
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(milliseconds)).await;
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = window.destroy();
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Resized(_) | WindowEvent::Focused(_) => {
                    if let Ok(minimized) = window.is_minimized() {
                        editor_visibility(window.app_handle(), !minimized);
                    }
                }
                WindowEvent::Destroyed => {
                    #[cfg(windows)]
                    app::hibernation::cancel(window.app_handle());
                    window.state::<Arc<Shared>>().set_editor_visible(false);
                }
                _ => {}
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.app_handle().save_window_state(StateFlags::all());
                let _ = window.destroy();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::editor::open_community,
            commands::editor::get_config,
            commands::editor::get_catalog,
            commands::editor::get_editor_state,
            app::hibernation::editor_checkpoint,
            app::hibernation::editor_resume,
            app::hibernation::editor_resumed,
            commands::editor::get_apps,
            commands::editor::get_extensions,
            commands::editor::manage_extension,
            commands::editor::rotate_pairing,
            commands::editor::revoke_paired_device,
            commands::editor::save_config,
            commands::media::get_stream_chat,
            commands::media::configure_stream_chat,
            commands::media::authorize_stream_chat,
            commands::media::disconnect_stream_chat,
            commands::media::open_stream_chat_authorization,
            commands::media::test_obs,
            commands::media::get_audio_outputs,
            commands::media::select_audio_output,
            commands::media::open_audio_settings,
            commands::preferences::request_notification_access,
            commands::media::get_artwork,
            commands::editor::get_onboarding,
            commands::editor::save_onboarding,
            commands::preferences::get_permission_status,
            commands::preferences::open_permission_settings,
            commands::preferences::get_autostart,
            commands::preferences::set_autostart,
            commands::updates::get_update_capability,
            commands::updates::check_for_updates,
            commands::updates::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("3Decks failed to start");
    app.run(|_app, event| {
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
}

fn editor_visibility(app: &AppHandle, visible: bool) {
    if !app.state::<Arc<Shared>>().set_editor_visible(visible) {
        return;
    }
    let _ = app.emit("editor-visible", visible);
    #[cfg(target_os = "windows")]
    if let Some(window) = app.get_webview_window("main") {
        app::hibernation::activity(window, visible);
    }
}

pub(crate) fn open_editor_at(app: &AppHandle, route: &str) -> tauri::Result<()> {
    let existing_window = app.get_webview_window("main");
    let existing = existing_window.is_some();
    let window = if let Some(window) = existing_window {
        window
    } else {
        let (width, height) = app
            .primary_monitor()?
            .map(|monitor| {
                let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
                (
                    (size.width * 0.92).min(1440.0).max(980.0),
                    (size.height * 0.88).min(900.0).max(700.0),
                )
            })
            .unwrap_or((1360.0, 820.0));
        let page = if route.is_empty() {
            "index.html".to_owned()
        } else {
            format!("index.html#{route}")
        };
        let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(page.into()))
            .title("3Decks")
            .inner_size(width, height)
            .min_inner_size(980.0, 700.0)
            .center()
            .visible(false);
        #[cfg(target_os = "macos")]
        {
            builder = builder
                .title("")
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                // Wry's vertical inset places the native control centers near y=36,
                // aligned with the 72 px editor toolbar.
                .traffic_light_position(tauri::LogicalPosition::new(18.0, 32.0));
        }
        #[cfg(target_os = "windows")]
        {
            builder = builder.decorations(false).shadow(true);
        }
        // The window-state plugin restores on creation. A second restore can
        // hold its cache lock while waiting for the UI thread during tray startup.
        builder.build()?
    };
    if existing && !route.is_empty() {
        window.eval(format!("window.location.hash = '#{route}'"))?;
    }
    window.unminimize()?;
    window.show()?;
    editor_visibility(app, true);
    window.set_focus()?;
    Ok(())
}

fn port_from_env(key: &str, default: u16) -> u16 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .filter(|port| *port >= 1024)
        .unwrap_or(default)
}
