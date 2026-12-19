use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use sysinfo::{Disks, Networks, System};

const ACTIVITY_INTERVAL: Duration = Duration::from_secs(2);
const MEMORY_INTERVAL: Duration = Duration::from_secs(5);
const DISK_INTERVAL: Duration = Duration::from_secs(30);

const BACKGROUND_INTERVAL: Duration = Duration::from_secs(15);

/// Allocate sysinfo providers only on the first enabled sample. A quiet
/// dashboard can reuse the previous sample without dispatching blocking work.
#[derive(Default)]
pub struct Telemetry(Arc<Mutex<Option<Providers>>>);

impl Telemetry {
    pub async fn sample(&self, visible: bool) -> Value {
        if let Ok(guard) = self.0.try_lock() {
            if let Some(providers) = guard.as_ref() {
                if !providers.needs_update(Instant::now(), visible) {
                    return providers.cached.clone();
                }
            }
        }
        let providers = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut providers = providers.lock().unwrap();
            if providers.is_none() {
                // A failed system query must not take down the console connection.
                // Keep the slot empty so the next sample can retry.
                *providers = Providers::new().ok();
            }
            providers
                .as_mut()
                .map_or_else(|| json!({}), |p| p.sample(visible))
        })
        .await
        .unwrap_or_else(|_| json!({}))
    }
}

struct Providers {
    system: System,
    disks: Disks,
    networks: Networks,
    last_activity: Option<Instant>,
    last_memory: Option<Instant>,
    last_disk: Option<Instant>,
    cached: Value,
}

impl Providers {
    fn new() -> Result<Self, sysinfo::Error> {
        let mut system = System::new()?;
        system.refresh_cpu_usage();
        Ok(Self {
            system,
            disks: Disks::new_with_refreshed_list()?,
            networks: Networks::new_with_refreshed_list()?,
            last_activity: None,
            last_memory: None,
            last_disk: None,
            cached: json!({}),
        })
    }

    fn needs_update(&self, now: Instant, visible: bool) -> bool {
        activity_due(self.last_activity, now, visible)
            || memory_due(self.last_memory, now, visible)
            || due(self.last_disk, now, DISK_INTERVAL)
    }

    fn sample(&mut self, visible: bool) -> Value {
        let now = Instant::now();
        if activity_due(self.last_activity, now, visible) {
            self.system.refresh_cpu_usage();
            self.networks.refresh(false);
            self.cached["cpu"] = json!(percentage(self.system.global_cpu_usage() as f64));
            if let Some(previous) = self.last_activity {
                let seconds = now.duration_since(previous).as_secs_f64();
                let received: u64 = self.networks.iter().map(|(_, data)| data.received()).sum();
                let transmitted: u64 = self
                    .networks
                    .iter()
                    .map(|(_, data)| data.transmitted())
                    .sum();
                self.cached["network_down_kbps"] = json!(bitrate(received, seconds));
                self.cached["network_up_kbps"] = json!(bitrate(transmitted, seconds));
            }
            self.last_activity = Some(now);
        }
        if memory_due(self.last_memory, now, visible) {
            self.system.refresh_memory();
            let total = self.system.total_memory();
            let used = self.system.used_memory().min(total);
            self.cached["memory"] = json!(ratio(used, total));
            self.cached["memory_used_mb"] = json!(to_mb(used));
            self.cached["memory_total_mb"] = json!(to_mb(total));
            self.last_memory = Some(now);
        }
        if due(self.last_disk, now, DISK_INTERVAL) {
            self.disks.refresh(false);
            let disk = self
                .disks
                .iter()
                .find(|disk| disk.mount_point().to_str() == Some("/"))
                .or_else(|| self.disks.iter().max_by_key(|disk| disk.total_space()));
            let (total, free) = disk
                .map(|disk| (disk.total_space(), disk.available_space()))
                .unwrap_or((0, 0));
            self.cached["disk"] = json!(ratio(total.saturating_sub(free), total));
            self.cached["disk_free_mb"] = json!(to_mb(free));
            self.cached["disk_total_mb"] = json!(to_mb(total));
            self.last_disk = Some(now);
        }
        self.cached.clone()
    }
}

fn due(previous: Option<Instant>, now: Instant, interval: Duration) -> bool {
    previous.is_none_or(|previous| now.duration_since(previous) >= interval)
}

fn bitrate(bytes: u64, seconds: f64) -> u64 {
    ((bytes as f64 * 8.0 / seconds / 1000.0).round() as u64).min(u32::MAX as u64)
}

fn percentage(value: f64) -> u8 {
    value.round().clamp(0.0, 100.0) as u8
}
fn ratio(used: u64, total: u64) -> u8 {
    if total == 0 {
        0
    } else {
        percentage(used as f64 * 100.0 / total as f64)
    }
}
fn to_mb(bytes: u64) -> u64 {
    bytes / 1_048_576
}

fn activity_due(previous: Option<Instant>, now: Instant, visible: bool) -> bool {
    due(
        previous,
        now,
        if visible {
            ACTIVITY_INTERVAL
        } else {
            BACKGROUND_INTERVAL
        },
    )
}

fn memory_due(previous: Option<Instant>, now: Instant, visible: bool) -> bool {
    due(
        previous,
        now,
        if visible {
            MEMORY_INTERVAL
        } else {
            BACKGROUND_INTERVAL
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_updates_slow_down_until_a_dashboard_returns() {
        let now = Instant::now();
        let past = Some(now - Duration::from_secs(6));
        assert!(!activity_due(past, now, false));
        assert!(!memory_due(past, now, false));
        assert!(activity_due(past, now, true));
        assert!(memory_due(past, now, true));
        assert!(activity_due(past, now + BACKGROUND_INTERVAL, false));
    }
    #[test]
    fn ratios_are_bounded() {
        assert_eq!(ratio(1, 0), 0);
        assert_eq!(ratio(50, 100), 50);
        assert_eq!(ratio(200, 100), 100);
        assert_eq!(to_mb(1_048_576), 1);
    }
}
