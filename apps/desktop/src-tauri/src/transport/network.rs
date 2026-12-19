mod actions;
mod connection;
mod synchronization;

use crate::{features::lyrics, platform::windowing, protocol, state::Shared};
use connection::serve;
use serde_json::{Value, json};
use std::{net::Ipv4Addr, sync::Arc, time::Duration};
use synchronization::collect_state;
use tokio::{
    net::{TcpListener, UdpSocket},
    sync::{Semaphore, watch},
};

const MULTICAST: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 83);
const MAX_DATAGRAM: usize = 512;
const MAX_PENDING: usize = 16;
const MAX_AUTHENTICATED: usize = 8;

pub async fn run(shared: Arc<Shared>) -> Result<(), String> {
    // Bind both sockets before announcing readiness. Alternate ports allow coexistence with Python.
    let status = shared.snapshot();
    let tcp_port = status.tcp_port;
    let discovery_port = status.discovery_port;
    let tcp = TcpListener::bind(("0.0.0.0", tcp_port))
        .await
        .map_err(|e| format!("TCP {tcp_port}: {e}"))?;
    let udp = UdpSocket::bind(("0.0.0.0", discovery_port))
        .await
        .map_err(|e| format!("UDP {discovery_port}: {e}"))?;
    udp.set_broadcast(true).map_err(|e| e.to_string())?;
    // Broadcast/manual address still work if joining this group is unavailable.
    let multicast_error = udp
        .join_multicast_v4(MULTICAST, Ipv4Addr::UNSPECIFIED)
        .err();
    shared.update(|s| {
        s.running = true;
        s.error = None;
        s.last_event = match multicast_error {
            Some(error) => format!("Ready; multicast unavailable: {error}"),
            None => "Ready for Nintendo 3DS discovery".into(),
        };
    });

    let mut stop = shared.stop.subscribe();
    let chat_task = tokio::spawn(super::stream_chat::run(shared.clone()));
    let lyrics_shared = shared.clone();
    let lyrics_task = tokio::spawn(async move { lyrics::run(lyrics_shared).await });
    let udp_shared = shared.clone();
    let udp_stop = shared.stop.subscribe();
    let udp_task = tokio::spawn(async move { discovery_loop(udp, udp_shared, udp_stop).await });
    let state_task = tokio::spawn(publish_state(shared.clone()));
    let extension_task = tokio::spawn(publish_extensions(shared.clone()));
    let window_task = tokio::spawn(publish_windows(shared.clone()));
    let pending = Arc::new(Semaphore::new(MAX_PENDING));
    let authenticated = Arc::new(Semaphore::new(MAX_AUTHENTICATED));

    loop {
        tokio::select! {
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() { break; }
            }
            accepted = tcp.accept() => {
                let (stream, address) = accepted.map_err(|e| e.to_string())?;
                let Ok(pending_slot) = pending.clone().try_acquire_owned() else {
                    tokio::spawn(async move { let mut stream = stream; let _ = protocol::write(&mut stream, &json!({"type":"hello.error","reason":"server busy","code":"server_busy"})).await; });
                    continue;
                };
                let shared = shared.clone();
                let authenticated = authenticated.clone();
                let stop = shared.stop.subscribe();
                tokio::spawn(async move {
                    if let Err(error) = serve(stream, address, shared.clone(), authenticated, stop, pending_slot).await {
                        shared.update(|s| s.last_event = format!("{address}: {error}"));
                    }
                });
            }
        }
    }
    let _ = udp_task.await;
    let _ = state_task.await;
    let _ = extension_task.await;
    let _ = lyrics_task.await;
    let _ = chat_task.await;
    let _ = window_task.await;
    shared.update(|s| {
        s.running = false;
        s.connected = 0;
        s.last_event = "Stopped".into();
    });
    Ok(())
}

async fn publish_state(shared: Arc<Shared>) {
    let mut stop = shared.stop.subscribe();
    let mut active = shared.active.subscribe();
    while !*stop.borrow() {
        if *active.borrow_and_update() {
            let snapshot = collect_state(&shared, true).await;
            let _ = shared.state_updates.send(snapshot);
        }
        let visible = *active.borrow();
        #[cfg(target_os = "windows")]
        if !visible {
            shared.native.idle();
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = active.changed() => {},
            _ = shared.state_requests.notified(), if visible => {
                // Coalesce bursts from volume sliders and playback events.
                tokio::time::sleep(Duration::from_millis(40)).await;
            },
            _ = tokio::time::sleep(shared.config.poll_interval()), if visible => {},
        }
    }
}

async fn publish_extensions(shared: Arc<Shared>) {
    let mut stop = shared.stop.subscribe();
    let changed = shared.extensions.lock().await.changed.clone();
    while !*stop.borrow() {
        {
            let mut host = shared.extensions.lock().await;
            host.refresh();
            shared.publish_extensions(host.changed_catalog(), host.snapshots());
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = changed.notified() => {},
        }
    }
}

async fn publish_windows(shared: Arc<Shared>) {
    let mut stop = shared.stop.subscribe();
    let mut active = shared.active.subscribe();
    let mut config = shared.config_updates.subscribe();
    let wake = Arc::new(tokio::sync::Notify::new());
    #[cfg(target_os = "windows")]
    let mut subscribed = false;
    #[cfg(not(target_os = "windows"))]
    let subscribed = false;
    while !*stop.borrow() {
        let visible = *active.borrow_and_update();
        let enabled = shared.config.feature_enabled("windows");
        #[cfg(target_os = "windows")]
        if subscribed != (visible && enabled) {
            subscribed = crate::platform::windows::window_events::listen(
                &shared.app,
                (visible && enabled).then(|| wake.clone()),
            )
            .await;
        }
        let interval = Duration::from_secs(if subscribed { 20 } else { 3 });
        if visible || !enabled {
            let windows = if enabled {
                windowing::list().await
            } else {
                vec![]
            };
            let mut current = shared.windows.write().unwrap();
            if *current != windows {
                *current = windows;
                drop(current);
                shared.editor.changed();
                shared
                    .config_updates
                    .send_replace(shared.snapshot().config_revision);
            }
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = active.changed() => {},
            _ = config.wait_for(|_| shared.config.feature_enabled("windows") != enabled) => {},
            _ = async {
                wake.notified().await;
                tokio::time::sleep(Duration::from_millis(180)).await;
            }, if subscribed => {}
            _ = tokio::time::sleep(interval), if visible && enabled => {},
        }
    }
}

async fn discovery_loop(socket: UdpSocket, shared: Arc<Shared>, mut stop: watch::Receiver<bool>) {
    let mut buffer = [0_u8; MAX_DATAGRAM + 1];
    loop {
        tokio::select! {
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() { return; }
            }
            received = socket.recv_from(&mut buffer) => {
                let Ok((size, peer)) = received else { continue; };
                if size == 0 || size > MAX_DATAGRAM { continue; }
                let Ok(value) = serde_json::from_slice::<Value>(&buffer[..size]) else { continue; };
                if value.get("type").and_then(Value::as_str) != Some("deck3ds.discover")
                    || value.get("protocol").and_then(Value::as_u64) != Some(1) { continue; }
                let mut reply = json!({
                    "type": "deck3ds.agent", "protocol": 1,
                    "name": "3Decks", "platform": platform_name(),
                    "port": shared.snapshot().tcp_port, "version": env!("CARGO_PKG_VERSION"), "pairing_required": true
                });
                if let Some(nonce) = value.get("nonce").and_then(Value::as_i64) {
                    reply["nonce"] = json!(nonce);
                }
                if let Ok(bytes) = serde_json::to_vec(&reply) {
                    let _ = socket.send_to(&bytes, peer).await;
                    shared.update(|s| s.last_event = format!("Discovery from {}", peer.ip()));
                }
            }
        }
    }
}

fn platform_name() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "macos"
    }
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(target_os = "linux")]
    {
        "linux"
    }
}
