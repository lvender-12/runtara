use gpui::Global;
use tokio::runtime::Handle;

use crate::process::manager::ProcessManager;

pub struct AppState {
    pub tokio: Handle,
    pub http: reqwest::Client,
    pub processes: ProcessManager,
}

impl AppState {
    pub fn new(tokio: Handle, processes: ProcessManager) -> Self {
        Self {
            tokio,
            http: reqwest::Client::new(),
            processes,
        }
    }
}

impl Global for AppState {}
