//! User initiated volume control for the active media app's WASAPI sessions.
//!
//! The process is resolved from GSMTC's active source id. Windows may expose
//! several audio sessions for one process, so volume changes are applied to
//! every matching active session on the default multimedia output.

use super::apartment::ComApartment;
use super::monitor::Signal;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2,
    IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{Interface, Ref, implement};

fn source_executable(source_id: &str) -> Option<String> {
    let id = source_id.to_ascii_lowercase();
    let known = if id.contains("spotify") {
        "spotify.exe"
    } else if id.contains("msedge") || id.contains("microsoftedge") {
        "msedge.exe"
    } else if id.contains("chrome") {
        "chrome.exe"
    } else if id.contains("firefox") {
        "firefox.exe"
    } else if id.contains("applemusic") || id.contains("apple.music") {
        "applemusic.exe"
    } else if id.contains("vlc") {
        "vlc.exe"
    } else if id.ends_with(".exe") {
        return id.rsplit(['\\', '/']).next().map(str::to_owned);
    } else {
        let tail = id.rsplit('!').next().unwrap_or(&id);
        let name = tail.rsplit('.').next().unwrap_or(tail);
        if name.is_empty()
            || !name
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
        {
            return None;
        }
        return Some(format!("{name}.exe"));
    };
    Some(known.to_owned())
}

fn session_manager() -> Result<IAudioSessionManager2, String> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|error| error.to_string())?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
        .map_err(|error| error.to_string())?;
    let manager: IAudioSessionManager2 =
        unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|error| error.to_string())?;
    Ok(manager)
}

struct Session {
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
}

impl Session {
    fn active(&self) -> bool {
        unsafe { self.control.GetState() }.ok() == Some(AudioSessionStateActive)
    }
}

fn enumerate(manager: &IAudioSessionManager2, expected: &str) -> Result<Vec<Session>, String> {
    let sessions = unsafe { manager.GetSessionEnumerator() }.map_err(|error| error.to_string())?;
    let count = unsafe { sessions.GetCount() }.map_err(|error| error.to_string())?;
    let mut matching = Vec::new();
    for index in 0..count {
        let Ok(session) = (unsafe { sessions.GetSession(index) }) else {
            continue;
        };
        let Ok(control) = session.cast::<IAudioSessionControl2>() else {
            continue;
        };
        if unsafe { control.IsSystemSoundsSession() } == windows::core::HRESULT(0) {
            continue;
        }
        let Ok(pid) = (unsafe { control.GetProcessId() }) else {
            continue;
        };
        if !super::process::executable(pid).is_some_and(|file| file.eq_ignore_ascii_case(expected))
        {
            continue;
        }
        if let Ok(volume) = session.cast::<ISimpleAudioVolume>() {
            matching.push(Session { control, volume });
        }
    }
    Ok(matching)
}

fn matching_sessions(source_id: &str) -> Result<Vec<ISimpleAudioVolume>, String> {
    let expected = source_executable(source_id)
        .ok_or("The active media app cannot be matched to an audio session")?;
    Ok(enumerate(&session_manager()?, &expected)?
        .into_iter()
        .filter(Session::active)
        .map(|s| s.volume)
        .collect())
}

#[implement(IAudioSessionNotification)]
struct Created(Signal);

impl IAudioSessionNotification_Impl for Created_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> windows::core::Result<()> {
        self.0.mark();
        Ok(())
    }
}

struct Binding {
    manager: IAudioSessionManager2,
    callback: Option<IAudioSessionNotification>,
    source: String,
    sessions: Vec<Session>,
    updated: Instant,
}

impl Drop for Binding {
    fn drop(&mut self) {
        if let Some(callback) = self.callback.take() {
            let _ = unsafe { self.manager.UnregisterSessionNotification(&callback) };
        }
    }
}

pub(super) struct Monitor {
    created: Signal,
    binding: Option<Binding>,
}

impl Monitor {
    pub fn new(wake: &Arc<Notify>) -> Self {
        Self {
            created: Signal::new(wake),
            binding: None,
        }
    }

    pub fn reset(&mut self) {
        self.binding = None;
    }

    pub fn read(&mut self, source: &str, reset: bool) -> Option<u8> {
        let created = self.created.take();
        if reset
            || self
                .binding
                .as_ref()
                .is_some_and(|binding| binding.source != source)
        {
            self.reset();
        }
        let changed = created && self.binding.is_some();
        if self.binding.is_none() {
            let expected = source_executable(source)?;
            let manager = session_manager().ok()?;
            let callback: IAudioSessionNotification = Created(self.created.clone()).into();
            let callback = unsafe { manager.RegisterSessionNotification(&callback) }
                .ok()
                .map(|_| callback);
            let mut binding = Binding {
                manager,
                callback,
                source: source.to_owned(),
                sessions: Vec::new(),
                updated: Instant::now(),
            };
            binding.sessions = enumerate(&binding.manager, &expected).ok()?;
            self.binding = Some(binding);
        }
        let binding = self.binding.as_mut()?;
        let ttl = if binding.callback.is_some() { 30 } else { 2 };
        if changed || binding.updated.elapsed() >= Duration::from_secs(ttl) {
            let Ok(sessions) = enumerate(&binding.manager, &source_executable(source)?) else {
                self.binding = None;
                return None;
            };
            binding.sessions = sessions;
            binding.updated = Instant::now();
        }
        average_volume(
            binding
                .sessions
                .iter()
                .filter(|s| s.active())
                .map(|s| &s.volume),
        )
    }
}

fn average_volume<'a>(sessions: impl IntoIterator<Item = &'a ISimpleAudioVolume>) -> Option<u8> {
    let (total, count) = sessions
        .into_iter()
        .filter_map(|session| unsafe { session.GetMasterVolume().ok() })
        .filter(|volume| volume.is_finite())
        .fold((0.0_f32, 0_u32), |(total, count), volume| {
            (total + volume, count + 1)
        });
    (count > 0).then(|| ((total / count as f32).clamp(0.0, 1.0) * 100.0).round() as u8)
}

pub async fn set_active_media_volume(value: u8) -> Result<(), String> {
    let source_id = super::media::active_source_app_id()
        .await?
        .ok_or("No active media session")?;
    tokio::task::spawn_blocking(move || {
        let _apartment = ComApartment::enter()?;
        let sessions = matching_sessions(&source_id)?;
        if sessions.is_empty() {
            return Err("No active audio session matched the current media app".into());
        }
        for session in sessions {
            unsafe { session.SetMasterVolume(f32::from(value) / 100.0, std::ptr::null()) }
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

pub async fn change_active_media_volume(direction: i8, step: u8) -> Result<(), String> {
    let source_id = super::media::active_source_app_id()
        .await?
        .ok_or("No active media session")?;
    tokio::task::spawn_blocking(move || {
        let _apartment = ComApartment::enter()?;
        let sessions = matching_sessions(&source_id)?;
        let current = average_volume(&sessions)
            .ok_or("No active audio session matched the current media app")?;
        let next = (i16::from(current) + i16::from(direction) * i16::from(step)).clamp(0, 100);
        for session in sessions {
            unsafe { session.SetMasterVolume(next as f32 / 100.0, std::ptr::null()) }
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::source_executable;

    #[test]
    fn maps_common_gsmtc_source_ids_to_process_names() {
        for (source, expected) in [
            ("Spotify.exe", "spotify.exe"),
            ("Microsoft.MicrosoftEdge_123!MSEdge", "msedge.exe"),
            ("Google.Chrome_123!Chrome", "chrome.exe"),
            ("AppleInc.AppleMusicWin_123!AppleMusic", "applemusic.exe"),
        ] {
            assert_eq!(source_executable(source).as_deref(), Some(expected));
        }
        assert_eq!(
            source_executable("Unknown!Player"),
            Some("player.exe".into())
        );
        assert_eq!(source_executable("!!!"), None);
    }
}
