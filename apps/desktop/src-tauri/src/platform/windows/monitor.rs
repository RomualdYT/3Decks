//! A single MTA thread owns the long-lived Core Audio and WinRT objects.
//! Callbacks just mark stale data and coalesce a wakeup. UI actions still
//! resolve the current device directly, even during a slow metadata read.
use super::{audio, media};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{Notify, mpsc, oneshot};

#[derive(Clone)]
pub(super) struct Signal {
    dirty: Arc<AtomicBool>,
    wake: Arc<Notify>,
}

impl Signal {
    pub fn new(wake: &Arc<Notify>) -> Self {
        Self {
            dirty: Default::default(),
            wake: wake.clone(),
        }
    }

    pub fn mark(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            self.wake.notify_one();
        }
    }

    pub fn take(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }
}

pub struct Sample {
    pub output: Result<(u8, bool), String>,
    pub input: Result<u8, String>,
    pub media: Result<Option<media::MediaSnapshot>, String>,
    pub devices_changed: bool,
}

enum Request {
    Read {
        media: bool,
        artwork: bool,
        reply: oneshot::Sender<Sample>,
    },
    Idle,
}

pub struct Monitor {
    requests: mpsc::Sender<Request>,
    refresh: Arc<AtomicBool>,
}

impl Monitor {
    pub fn start(
        wake: Arc<Notify>,
        editor: Arc<crate::app::editor::Editor>,
    ) -> Result<Self, String> {
        let (requests, mut receiver) = mpsc::channel(2);
        let refresh = Arc::new(AtomicBool::new(false));
        let force = refresh.clone();
        std::thread::Builder::new()
            .name("3decks-devices".into())
            .spawn(move || {
                let Ok(_apartment) = super::apartment::WinRtApartment::enter() else {
                    return;
                };
                let _network = NetworkEvents::subscribe(editor);
                let mut audio = None;
                let mut player = None;
                while let Some(request) = receiver.blocking_recv() {
                    let Request::Read {
                        media,
                        artwork,
                        reply,
                    } = request
                    else {
                        audio = None;
                        player = None;
                        continue;
                    };
                    if reply.is_closed() {
                        continue;
                    }
                    let refresh = force.swap(false, Ordering::AcqRel);
                    let levels = audio.get_or_insert_with(|| audio::Monitor::new(&wake));
                    let devices_changed = levels.refresh_devices();
                    let (output, input) = levels.read(refresh);
                    let media = if media {
                        let monitor = player.get_or_insert_with(|| media::Monitor::new(&wake));
                        monitor.read(artwork, refresh || devices_changed)
                    } else {
                        player = None;
                        Ok(None)
                    };
                    let _ = reply.send(Sample {
                        output,
                        input,
                        media,
                        devices_changed,
                    });
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { requests, refresh })
    }

    pub fn invalidate(&self) {
        self.refresh.store(true, Ordering::Release);
    }

    pub fn idle(&self) {
        let _ = self.requests.try_send(Request::Idle);
    }

    pub async fn read(&self, media: bool, artwork: bool) -> Option<Sample> {
        let (reply, result) = oneshot::channel();
        self.requests
            .send(Request::Read {
                media,
                artwork,
                reply,
            })
            .await
            .ok()?;
        result.await.ok()
    }
}

struct NetworkEvents(i64);

impl NetworkEvents {
    fn subscribe(editor: Arc<crate::app::editor::Editor>) -> Option<Self> {
        use windows::Networking::Connectivity::{
            NetworkInformation, NetworkStatusChangedEventHandler,
        };
        let handler = NetworkStatusChangedEventHandler::new(move |_| {
            editor.invalidate_addresses();
            Ok(())
        });
        NetworkInformation::NetworkStatusChanged(&handler)
            .ok()
            .map(Self)
    }
}

impl Drop for NetworkEvents {
    fn drop(&mut self) {
        let _ = windows::Networking::Connectivity::NetworkInformation::RemoveNetworkStatusChanged(
            self.0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesces_changes_until_sampled() {
        let wake = Arc::new(Notify::new());
        let signal = Signal::new(&wake);
        signal.mark();
        signal.clone().mark();
        assert!(signal.take());
        assert!(!signal.take());
        signal.mark();
        assert!(signal.take());
    }

    #[tokio::test]
    #[ignore = "requires an interactive audio session"]
    async fn device_worker_resumes_after_idle() {
        let monitor = Monitor::start(Default::default(), Default::default()).unwrap();
        for _ in 0..2 {
            let sample = monitor.read(true, false).await.unwrap();
            assert!(sample.output.is_ok());
            let cached = monitor.read(false, false).await.unwrap();
            assert!(cached.output.is_ok());
            assert!(cached.media.unwrap().is_none());
            monitor.idle();
        }
    }
}
