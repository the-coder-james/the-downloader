//! Shared application state, managed by Tauri.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tokio::sync::{oneshot, Notify};

use crate::blocker::Blocker;
use crate::detect::DetectedMedia;
use crate::jobs::JobInfo;
use crate::settings::Settings;

/// How a running download is stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stop {
    /// Throw it away.
    Cancel,
    /// A live recording: keep what was recorded so far.
    Keep,
}

pub struct Job {
    pub info: JobInfo,
    pub cancel: Option<oneshot::Sender<Stop>>,
    /// yt-dlp's process id while it runs (its process group on Unix).
    pub pid: Option<u32>,
}

pub struct AppState {
    pub settings: RwLock<Settings>,
    pub jobs: Mutex<HashMap<String, Job>>,
    pub slots: Arc<Slots>,
    pub detected: Mutex<Vec<DetectedMedia>>,
    pub blocker: Arc<Blocker>,
    pub proxy_port: u16,
    /// Random per launch. Frames use it to tag the messages they relay to the
    /// top frame, so the relay ignores other postMessage traffic.
    pub script_token: String,
    /// Open tabs (or the browser window) and where the active tab is drawn.
    pub browser: Mutex<crate::browser::Browser>,
    /// Bookmarks and browsing history.
    pub places: crate::places::Places,
    /// Whole-file blobs being sent by pages (see blobsave.rs).
    pub blob_saves: crate::blobsave::Transfers,
    /// Recordings from players (see mserec.rs).
    pub recorders: crate::mserec::Recorders,
    /// DNS-over-HTTPS for the browser's proxy (off unless chosen).
    pub doh: Arc<crate::doh::Resolver>,
    /// Google Safe Browsing (optional, user's own key).
    pub safe_browsing: Arc<crate::safebrowsing::Checker>,
    /// The language the UI is shown in ("en" or "ja"), as the UI resolved it
    /// (it knows the system language). Used for pages the app draws itself.
    pub ui_language: RwLock<String>,
    /// Local hosts the user opened, which pages may reach (proxy.rs).
    pub local_access: Arc<crate::proxy::LocalAccess>,
}

impl AppState {
    pub fn settings(&self) -> Settings {
        self.settings.read().expect("settings lock").clone()
    }

    pub fn japanese(&self) -> bool {
        self.ui_language.read().map(|l| l.as_str() == "ja").unwrap_or(false)
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Limits how many downloads run at once. Unlike a semaphore, the limit can
/// change while jobs are waiting or running: raising it starts waiting jobs
/// at once; lowering it lets running jobs finish and holds new ones back.
pub struct Slots {
    limit: AtomicUsize,
    active: Mutex<usize>,
    notify: Notify,
}

pub struct SlotGuard(Arc<Slots>);

impl Slots {
    pub fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self { limit: AtomicUsize::new(limit.max(1)), active: Mutex::new(0), notify: Notify::new() })
    }

    pub fn set_limit(&self, limit: usize) {
        self.limit.store(limit.max(1), Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn active(&self) -> usize {
        *self.active.lock().unwrap()
    }

    pub async fn acquire(self: &Arc<Self>) -> SlotGuard {
        loop {
            // Register for a wake-up before checking, so a release between
            // the check and the wait is not missed.
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut active = self.active.lock().unwrap();
                if *active < self.limit.load(Ordering::SeqCst) {
                    *active += 1;
                    return SlotGuard(self.clone());
                }
            }
            notified.await;
        }
    }
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        *self.0.active.lock().unwrap() -= 1;
        self.0.notify.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn limit_can_change_while_waiting() {
        let slots = Slots::new(1);
        let first = slots.acquire().await;
        let s2 = slots.clone();
        let waiting = tokio::spawn(async move { s2.acquire().await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiting.is_finished(), "second job must wait");

        slots.set_limit(2);
        let second = tokio::time::timeout(Duration::from_secs(1), waiting).await.unwrap().unwrap();
        assert_eq!(slots.active(), 2);

        // Lowering the limit holds back new jobs until enough finish.
        slots.set_limit(1);
        let s3 = slots.clone();
        let third = tokio::spawn(async move { s3.acquire().await });
        drop(first);
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!third.is_finished(), "still 1 running with a limit of 1");
        drop(second);
        let _third = tokio::time::timeout(Duration::from_secs(1), third).await.unwrap().unwrap();
        assert_eq!(slots.active(), 1);
    }
}
