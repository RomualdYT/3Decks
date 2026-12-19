use super::{ClientSummary, Shared};
use std::sync::atomic::Ordering;

impl Shared {
    pub fn clients(&self) -> Vec<ClientSummary> {
        self.clients.read().unwrap().clone()
    }

    pub fn client_connected(&self, name: &str, address: &str) -> u64 {
        let id = self.next_client.fetch_add(1, Ordering::Relaxed);
        let count = {
            let mut clients = self.clients.write().unwrap();
            clients.push(ClientSummary {
                id,
                address: address.into(),
                device_id: name.into(),
                // Clients without page reporting always receive full-rate stats.
                system_dashboard: true,
                name: name.into(),
            });
            clients.len()
        };
        self.update(|status| {
            status.connected = count;
            status.last_event = format!("Console {name} connected from {address}");
        });
        id
    }

    pub fn needs_system_stats(&self) -> bool {
        let visible = self.status.lock().unwrap().editor_visible;
        visible
            || self
                .clients
                .read()
                .unwrap()
                .iter()
                .any(|client| client.system_dashboard)
    }

    pub fn set_system_dashboard(&self, id: u64, visible: bool) {
        let mut clients = self.clients.write().unwrap();
        if let Some(client) = clients.iter_mut().find(|client| client.id == id) {
            if client.system_dashboard != visible {
                client.system_dashboard = visible;
                if visible {
                    self.state_requests.notify_one();
                }
            }
        }
    }

    pub fn client_disconnected(&self, id: u64, name: &str) {
        let count = {
            let mut clients = self.clients.write().unwrap();
            clients.retain(|client| client.id != id);
            clients.len()
        };
        self.update(|status| {
            status.connected = count;
            status.last_event = format!("Console {name} disconnected");
        });
    }
}
