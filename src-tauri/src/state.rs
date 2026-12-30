//! Shared application state, managed by Tauri.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock};

use tokio::sync::oneshot;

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
    /// What the last check for a newer version of the app found.
    pub app_update: Mutex<crate::appupdate::Known>,
}

impl AppState {
    pub fn settings(&self) -> Settings {
        self.settings.read_lock().clone()
    }

    pub fn japanese(&self) -> bool {
        self.ui_language.read().map(|l| l.as_str() == "ja").unwrap_or(false)
    }
}

/// Locks that keep working after a panic elsewhere: a panic while a lock is
/// held "poisons" it, and plain `lock().unwrap()` would then make every later
/// command that touches it panic too. The data is still usable.
pub trait Recover<T: ?Sized> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T: ?Sized> Recover<T> for Mutex<T> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// `Recover` for read-write locks.
pub trait RecoverRw<T: ?Sized> {
    fn read_lock(&self) -> std::sync::RwLockReadGuard<'_, T>;
    fn write_lock(&self) -> std::sync::RwLockWriteGuard<'_, T>;
}

impl<T: ?Sized> RecoverRw<T> for RwLock<T> {
    fn read_lock(&self) -> std::sync::RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn write_lock(&self) -> std::sync::RwLockWriteGuard<'_, T> {
        self.write().unwrap_or_else(std::sync::PoisonError::into_inner)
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
/// Waiting jobs start in the order they asked (a playlist runs in order), and
/// a job that stops waiting (cancelled) never keeps a slot.
pub struct Slots {
    state: Mutex<SlotState>,
}

struct SlotState {
    limit: usize,
    active: usize,
    /// Held while the app replaces yt-dlp: nothing new starts.
    held: bool,
    next_ticket: u64,
    waiting: VecDeque<(u64, oneshot::Sender<()>)>,
}

impl SlotState {
    /// Hands free slots to the waiting jobs, first come first served.
    fn grant(&mut self) {
        while !self.held && self.active < self.limit {
            let Some((_, tx)) = self.waiting.pop_front() else { break };
            self.active += 1;
            if tx.send(()).is_err() {
                // That job stopped waiting just now: the slot goes to the next.
                self.active -= 1;
            }
        }
    }
}

pub struct SlotGuard(Arc<Slots>);

/// Held while yt-dlp is being replaced; dropping it lets downloads start.
pub struct SlotHold(Arc<Slots>);

impl Slots {
    pub fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(SlotState { limit: limit.max(1), active: 0, held: false, next_ticket: 0, waiting: VecDeque::new() }),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SlotState> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set_limit(&self, limit: usize) {
        let mut s = self.lock();
        s.limit = limit.max(1);
        s.grant();
    }

    #[cfg(test)]
    pub fn active(&self) -> usize {
        self.lock().active
    }

    /// Stops new downloads from starting, if none is running (checked and
    /// held in one step, so none can start in between).
    pub fn hold_if_idle(self: &Arc<Self>) -> Option<SlotHold> {
        let mut s = self.lock();
        if s.active > 0 || s.held {
            return None;
        }
        s.held = true;
        Some(SlotHold(self.clone()))
    }

    pub async fn acquire(self: &Arc<Self>) -> SlotGuard {
        let rx = {
            let mut s = self.lock();
            if !s.held && s.active < s.limit && s.waiting.is_empty() {
                s.active += 1;
                return SlotGuard(self.clone());
            }
            let (tx, rx) = oneshot::channel();
            let ticket = s.next_ticket;
            s.next_ticket += 1;
            s.waiting.push_back((ticket, tx));
            Waiting { slots: self.clone(), ticket, rx: Some(rx) }
        };
        rx.wait().await
    }
}

/// A job waiting for a slot. If it is dropped while waiting (the job was
/// cancelled), it leaves the queue, or passes on a slot it was just given.
struct Waiting {
    slots: Arc<Slots>,
    ticket: u64,
    rx: Option<oneshot::Receiver<()>>,
}

impl Waiting {
    async fn wait(mut self) -> SlotGuard {
        let rx = self.rx.as_mut().expect("still waiting");
        // The sender lives in the queue until a slot is granted.
        let _ = rx.await;
        self.rx = None;
        SlotGuard(self.slots.clone())
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let Some(mut rx) = self.rx.take() else { return };
        let mut s = self.slots.lock();
        let before = s.waiting.len();
        let ticket = self.ticket;
        s.waiting.retain(|(t, _)| *t != ticket);
        if s.waiting.len() == before && rx.try_recv().is_ok() {
            // Granted but never used: give it back.
            s.active -= 1;
            s.grant();
        }
    }
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        let mut s = self.0.lock();
        s.active -= 1;
        s.grant();
    }
}

impl Drop for SlotHold {
    fn drop(&mut self) {
        let mut s = self.0.lock();
        s.held = false;
        s.grant();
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

    #[tokio::test]
    async fn waiting_jobs_start_in_order() {
        let slots = Slots::new(1);
        let running = slots.acquire().await;
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for i in 0..5 {
            let (s, o) = (slots.clone(), order.clone());
            handles.push(tokio::spawn(async move {
                let g = s.acquire().await;
                o.locked().push(i);
                tokio::time::sleep(Duration::from_millis(5)).await;
                drop(g);
            }));
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        drop(running);
        for h in handles {
            tokio::time::timeout(Duration::from_secs(2), h).await.unwrap().unwrap();
        }
        assert_eq!(*order.locked(), vec![0, 1, 2, 3, 4]);
        assert_eq!(slots.active(), 0);
    }

    #[tokio::test]
    async fn a_cancelled_wait_keeps_no_slot() {
        let slots = Slots::new(1);
        let running = slots.acquire().await;
        // A job waits, then is cancelled (its wait is dropped, as in select!).
        let s = slots.clone();
        let cancelled = tokio::spawn(async move { s.acquire().await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        cancelled.abort();
        let _ = cancelled.await;
        let s = slots.clone();
        let next = tokio::spawn(async move { s.acquire().await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(running);
        let _next = tokio::time::timeout(Duration::from_secs(1), next).await.unwrap().unwrap();
        assert_eq!(slots.active(), 1, "the cancelled job took nothing");
    }

    #[tokio::test]
    async fn a_hold_waits_for_idle_and_holds_new_jobs() {
        let slots = Slots::new(2);
        let running = slots.acquire().await;
        assert!(slots.hold_if_idle().is_none(), "a download is running");
        drop(running);
        let hold = slots.hold_if_idle().expect("idle");
        let s = slots.clone();
        let job = tokio::spawn(async move { s.acquire().await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!job.is_finished(), "nothing starts while yt-dlp is replaced");
        drop(hold);
        let _g = tokio::time::timeout(Duration::from_secs(1), job).await.unwrap().unwrap();
    }
}
