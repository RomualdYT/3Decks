use super::{
    actions, platform_name,
    synchronization::{collect_state, state_patch},
};
use crate::{
    protocol,
    state::{Shared, console_state},
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    net::TcpStream,
    sync::{Semaphore, watch},
    time::timeout,
};

/// Also restore idle mode if the peer disconnects during the initial writes.
struct Client<'a> {
    shared: &'a Shared,
    device: &'a str,
    id: u64,
}

impl Drop for Client<'_> {
    fn drop(&mut self) {
        self.shared.client_disconnected(self.id, self.device);
    }
}

pub(super) async fn serve(
    mut stream: TcpStream,
    address: SocketAddr,
    shared: Arc<Shared>,
    authenticated: Arc<Semaphore>,
    mut stop: watch::Receiver<bool>,
    pending_slot: tokio::sync::OwnedSemaphorePermit,
) -> Result<(), String> {
    stream.set_nodelay(true).map_err(|e| e.to_string())?;
    let hello = timeout(Duration::from_secs(5), protocol::read(&mut stream))
        .await
        .map_err(|_| "handshake timeout".to_string())??;
    if hello.get("type").and_then(Value::as_str) != Some("hello")
        || hello.get("protocol").and_then(Value::as_u64) != Some(1)
    {
        let _ = protocol::write(
            &mut stream,
            &json!({"type":"hello.error","reason":"incompatible protocol"}),
        )
        .await;
        return Err("incompatible handshake".into());
    }
    let device = hello.get("device").and_then(Value::as_str).unwrap_or("3DS");
    if device.len() > 64 {
        return Err("device name too long".into());
    }
    let Ok(_auth_slot) = authenticated.try_acquire_owned() else {
        let _ = protocol::write(
            &mut stream,
            &json!({"type":"hello.error","reason":"server busy","code":"server_busy"}),
        )
        .await;
        return Err("authenticated console limit reached".into());
    };
    let auth = shared.authenticate(
        hello.get("token").and_then(Value::as_str),
        hello.get("pair_code").and_then(Value::as_str),
        device,
        address.ip(),
    );
    let issued = match auth {
        Ok(issued) => issued,
        Err(code) => {
            let _ = protocol::write(
                &mut stream,
                &json!({"type":"hello.error","reason":"pairing required","code":code}),
            )
            .await;
            return Err(code.into());
        }
    };
    drop(pending_slot);
    let mut hello_ok = json!({"type":"hello.ok","protocol":1,"page_activity":true,"agent":env!("CARGO_PKG_VERSION"),"host":"3Decks","platform":platform_name()});
    if let Some(token) = issued {
        hello_ok["token"] = json!(token);
    }
    protocol::write(&mut stream, &hello_ok).await?;
    let locale = match hello.get("language").and_then(Value::as_str) {
        Some("fr") => "fr",
        _ => "en",
    };
    let mut config_updates = shared.config_updates.subscribe();
    let mut revoked = shared.revoked.subscribe();
    protocol::write(&mut stream, &shared.config_snapshot(locale)).await?;
    let initial = collect_state(&shared, false).await;
    let mut state_updates = shared.state_updates.subscribe();
    let mut lyrics_updates = shared.lyrics_updates.subscribe();
    let mut chat_updates = shared.chat_updates.subscribe();
    let client = Client {
        shared: &shared,
        device,
        id: shared.client_connected(device, &address.to_string()),
    };
    let incremental = hello["chat_append"] == true;
    let mut chat = chat_updates.borrow_and_update().clone();
    let mut first = console_state((*initial).clone(), locale);
    first["stream_chat"] = (*chat).clone();
    let mut sent_badges = std::collections::VecDeque::new();
    write_badges_if_changed(&mut stream, &shared, &first, &mut sent_badges).await?;
    protocol::write(&mut stream, &first).await?;
    drop(first);
    let lyrics = shared.latest_lyrics.read().unwrap().clone();
    protocol::write(&mut stream, &lyrics).await?;
    let mut last_art_token = 0;
    write_art_if_changed(&mut stream, &shared, &initial, &mut last_art_token).await?;
    let mut previous = initial;
    let mut full_sync = std::time::Instant::now();
    let mut last_mutation: Option<u64> = None;
    let (reader, mut stream) = stream.split();
    let incoming = protocol::frames(reader);
    futures_util::pin_mut!(incoming);
    loop {
        let message = tokio::select! {
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() { break Ok(()); }
                continue;
            }
            revoked_name = revoked.recv() => {
                if revoked_name.as_deref() == Ok(device) { break Err("Console access revoked".into()); }
                continue;
            }
            read = incoming.next() => match read {
                Some(Ok(value)) => value,
                Some(Err(error)) => break Err(error),
                None => break Ok(()),
            },
            changed = config_updates.changed() => {
                if changed.is_ok() {
                    if let Err(error) = protocol::write(&mut stream, &shared.config_snapshot(locale)).await { break Err(error); }
                    continue;
                }
                continue;
            }
            update = state_updates.recv() => {
                if let Ok(update) = update {
                    let payload = if full_sync.elapsed() >= Duration::from_secs(30) {
                        full_sync = std::time::Instant::now();
                        let mut full = (*update).clone();
                        chat = chat_updates.borrow_and_update().clone();
                        full["stream_chat"] = (*chat).clone();
                        write_badges_if_changed(&mut stream, &shared, &full, &mut sent_badges).await?;
                        full
                    } else {
                        state_patch(&previous, &update)
                    };
                    if let Err(error) = protocol::write(&mut stream, &console_state(payload, locale)).await { break Err(error); }
                    if let Err(error) = write_art_if_changed(&mut stream, &shared, &update, &mut last_art_token).await { break Err(error); }
                    previous = update;
                }
                continue;
            }
            changed = chat_updates.changed() => {
                if changed.is_err() { break Ok(()); }
                let current = chat_updates.borrow_and_update().clone();
                let delta = crate::transport::stream_chat::patch(&chat, &current, incremental);
                let mut update = json!({"type":"state.update"});
                update["stream_chat"] = delta;
                write_badges_if_changed(&mut stream, &shared, &update, &mut sent_badges).await?;
                protocol::write(&mut stream, &update).await?;
                chat = current;
                continue;
            }
            update = lyrics_updates.recv() => {
                if let Ok(update) = update {
                    if let Err(error) = protocol::write(&mut stream, &update).await { break Err(error); }
                }
                continue;
            }
        };
        let kind = message.get("type").and_then(Value::as_str);
        let response = match kind {
            Some("ping") => Some(
                json!({"type":"pong","id":message.get("id").and_then(Value::as_u64).unwrap_or(0)}),
            ),
            Some("page.active") => {
                if let Some(visible) = message.get("system_stats").and_then(Value::as_bool) {
                    shared.set_system_dashboard(client.id, visible);
                }
                None
            }
            Some("config.request") => Some(shared.config_snapshot(locale)),
            Some("button.press") | Some("value.set") | Some("audio.output.select") => {
                Some(actions::dispatch(&shared, &message, &mut last_mutation).await)
            }
            Some("hello") => break Err("duplicate handshake".into()),
            _ => None,
        };
        if let Some(response) = response {
            if let Err(e) = protocol::write(&mut stream, &response).await {
                break Err(e);
            }
        }
    }
}

/// Send each tiny transparent badge once per console cache residency, before its history patch.
async fn write_badges_if_changed(
    stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    shared: &Shared,
    state: &Value,
    sent: &mut std::collections::VecDeque<u32>,
) -> Result<(), String> {
    if let Some(messages) = state["stream_chat"]["messages"].as_array() {
        for message in messages {
            for badge in message["badges"].as_array().into_iter().flatten().take(3) {
                let Some(token) = badge["token"]
                    .as_u64()
                    .and_then(|token| u32::try_from(token).ok())
                else {
                    continue;
                };
                if sent.contains(&token) {
                    continue;
                }
                if let Some(frame) = shared.stream_chat.badge_frame(token) {
                    protocol::write_binary(stream, &frame).await?;
                    if sent.len() == 64 {
                        sent.pop_front();
                    }
                    sent.push_back(token);
                }
            }
        }
    }
    Ok(())
}

async fn write_art_if_changed(
    stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    shared: &Shared,
    state: &Value,
    last_token: &mut u32,
) -> Result<(), String> {
    let token = state["media"]["art"].as_u64().unwrap_or(0) as u32;
    if token == 0 {
        *last_token = 0;
        return Ok(());
    }
    if token != *last_token {
        let frame = { shared.artwork.lock().unwrap().frame_for_token(token) };
        if let Some(frame) = frame {
            protocol::write_binary(stream, &frame).await?;
            *last_token = token;
        }
    }
    Ok(())
}
