//! Shared application state, managed by Tauri.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use tokio::sync::{oneshot, Semaphore};

use crate::blocker::Blocker;
use crate::detect::DetectedMedia;
use crate::jobs::JobInfo;
use crate::settings::Settings;

pub struct Job {
    pub info: JobInfo,
    pub cancel: Option<oneshot::Sender<()>>,
}

pub struct AppState {
    pub settings: RwLock<Settings>,
    pub jobs: Mutex<HashMap<String, Job>>,
    pub download_slots: Arc<Semaphore>,
    pub detected: Mutex<Vec<DetectedMedia>>,
    pub blocker: Arc<Blocker>,
    pub proxy_port: u16,
    /// Random per launch. Frames use it to tag the messages they relay to the
    /// top frame, so the relay ignores other postMessage traffic.
    pub script_token: String,
    pub page: RwLock<PageInfo>,
}

#[derive(Default, Clone)]
pub struct PageInfo {
    pub url: String,
    pub title: String,
}

impl AppState {
    pub fn settings(&self) -> Settings {
        self.settings.read().expect("settings lock").clone()
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
