//! Bookmarks and browsing history for the built-in browser, kept in
//! `places.json` in the app data folder. Only the built-in browser's pages are
//! recorded, and history can be switched off (Settings → Browser).
//!
//! Changes are written by a background task a moment later (see `lib.rs`),
//! and once more when the app quits, so a page load never waits on the disk.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::detect::clean_url;
use crate::state::now_ms;

const MAX_HISTORY: usize = 2000;
const MAX_BOOKMARKS: usize = 1000;
const MAX_TITLE: usize = 300;
/// How many history entries the UI gets at once.
const LIST_LIMIT: usize = 300;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub last_visit: u64,
    pub visits: u32,
}

#[derive(Serialize, Deserialize, Default)]
struct Data {
    #[serde(default)]
    bookmarks: Vec<Bookmark>,
    /// Newest first.
    #[serde(default)]
    history: Vec<Visit>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlacesList {
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<Visit>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub bookmarked: bool,
}

pub struct Places {
    path: Option<PathBuf>,
    data: Mutex<Data>,
    dirty: AtomicBool,
    /// Held from taking the snapshot until it is on disk, so saves from the
    /// timer, "Clear history" and quitting can't overtake each other.
    saving: Mutex<()>,
}

fn title_of(title: &str) -> String {
    title.trim().chars().take(MAX_TITLE).collect()
}

/// The address to store, or None for pages that are not worth keeping.
fn key(url: &str) -> Option<String> {
    clean_url(url).map(|u| u.to_string())
}

/// True when every word of the query is in the URL or the title.
fn matches(words: &[String], url: &str, title: &str) -> bool {
    let url = url.to_lowercase();
    let title = title.to_lowercase();
    words.iter().all(|w| url.contains(w.as_str()) || title.contains(w.as_str()))
}

fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(|w| w.to_lowercase()).collect()
}

/// "https://www.example.com/x" → "example.com/x", for matching what people type.
fn bare(url: &str) -> &str {
    let s = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    s.strip_prefix("www.").unwrap_or(s)
}

impl Places {
    /// Reads `path` if it exists. Unreadable files start empty (and are
    /// replaced on the next save), like the download history.
    pub fn load(path: Option<PathBuf>) -> Self {
        let data = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|text| {
                serde_json::from_str(&text).unwrap_or_else(|e| {
                    log::warn!("places.json could not be read, starting empty: {e}");
                    if let Some(p) = &path {
                        crate::files::keep_unreadable(p);
                    }
                    Data::default()
                })
            })
            .unwrap_or_default();
        Self { path, data: Mutex::new(data), dirty: AtomicBool::new(false), saving: Mutex::new(()) }
    }

    fn changed(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    /// Writes the file if anything changed since the last save.
    pub fn save_if_dirty(&self) {
        let _saving = self.saving.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let Some(path) = &self.path else { return };
        let text = {
            let data = self.data.lock().unwrap();
            match serde_json::to_string(&*data) {
                Ok(t) => t,
                Err(_) => return,
            }
        };
        if crate::files::write_private(path, text.as_bytes()).is_err() {
            log::warn!("could not save bookmarks and history");
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// Records a page load. Returns false when the page is not recorded.
    pub fn visit(&self, url: &str, title: &str) -> bool {
        let Some(url) = key(url) else { return false };
        let mut data = self.data.lock().unwrap();
        let entry = match data.history.iter().position(|v| v.url == url) {
            Some(i) => {
                let mut v = data.history.remove(i);
                v.visits = v.visits.saturating_add(1);
                if !title.trim().is_empty() {
                    v.title = title_of(title);
                }
                v
            }
            None => Visit { url, title: title_of(title), last_visit: 0, visits: 1 },
        };
        data.history.insert(0, Visit { last_visit: now_ms(), ..entry });
        data.history.truncate(MAX_HISTORY);
        drop(data);
        self.changed();
        true
    }

    /// Titles usually arrive after the load: fill them in.
    pub fn set_title(&self, url: &str, title: &str) {
        let (Some(url), title) = (key(url), title_of(title)) else { return };
        if title.is_empty() {
            return;
        }
        let mut data = self.data.lock().unwrap();
        let mut changed = false;
        if let Some(v) = data.history.iter_mut().find(|v| v.url == url) {
            if v.title != title {
                v.title = title.clone();
                changed = true;
            }
        }
        // A bookmark keeps the title it was saved with, unless it had none.
        if let Some(b) = data.bookmarks.iter_mut().find(|b| b.url == url && b.title.is_empty()) {
            b.title = title;
            changed = true;
        }
        drop(data);
        if changed {
            self.changed();
        }
    }

    #[cfg(test)]
    fn is_bookmarked(&self, url: &str) -> bool {
        let Some(url) = key(url) else { return false };
        self.data.lock().unwrap().bookmarks.iter().any(|b| b.url == url)
    }

    /// Adds a bookmark (newest first). Adding one that exists updates its title.
    pub fn add_bookmark(&self, url: &str, title: &str) -> Result<(), String> {
        let url = key(url).ok_or("Only web pages can be bookmarked")?;
        let mut data = self.data.lock().unwrap();
        if let Some(b) = data.bookmarks.iter_mut().find(|b| b.url == url) {
            if !title.trim().is_empty() {
                b.title = title_of(title);
            }
        } else {
            if data.bookmarks.len() >= MAX_BOOKMARKS {
                return Err(format!("You can keep up to {MAX_BOOKMARKS} bookmarks. Remove some first."));
            }
            data.bookmarks.insert(0, Bookmark { url, title: title_of(title), added_at: now_ms() });
        }
        drop(data);
        self.changed();
        Ok(())
    }

    pub fn remove_bookmark(&self, url: &str) {
        let Some(url) = key(url) else { return };
        let mut data = self.data.lock().unwrap();
        let before = data.bookmarks.len();
        data.bookmarks.retain(|b| b.url != url);
        let removed = data.bookmarks.len() != before;
        drop(data);
        if removed {
            self.changed();
        }
    }

    pub fn remove_visit(&self, url: &str) {
        let Some(url) = key(url) else { return };
        self.data.lock().unwrap().history.retain(|v| v.url != url);
        self.changed();
    }

    pub fn clear_history(&self) {
        self.data.lock().unwrap().history.clear();
        self.changed();
    }

    /// All bookmarks and the latest history, both filtered by `query`.
    pub fn list(&self, query: &str) -> PlacesList {
        let w = words(query);
        let data = self.data.lock().unwrap();
        PlacesList {
            bookmarks: data.bookmarks.iter().filter(|b| matches(&w, &b.url, &b.title)).cloned().collect(),
            history: data
                .history
                .iter()
                .filter(|v| matches(&w, &v.url, &v.title))
                .take(LIST_LIMIT)
                .cloned()
                .collect(),
        }
    }

    /// Address bar suggestions: bookmarks and visited pages whose address or
    /// title contains every typed word. Pages whose address starts with what
    /// was typed come first, then bookmarks, then the most visited.
    pub fn suggest(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let w = words(query);
        if w.is_empty() {
            return vec![];
        }
        let typed = query.trim().to_lowercase();
        let typed = bare(&typed);
        let now = now_ms();
        let data = self.data.lock().unwrap();

        let mut scored: Vec<(f64, Suggestion)> = Vec::new();
        let mut add = |url: &str, title: &str, score: f64, bookmarked: bool| {
            if let Some(found) = scored.iter_mut().find(|(_, s)| s.url == url) {
                found.0 += score;
                found.1.bookmarked |= bookmarked;
                if found.1.title.is_empty() {
                    found.1.title = title.to_string();
                }
            } else {
                scored.push((score, Suggestion { url: url.into(), title: title.into(), bookmarked }));
            }
        };
        for b in data.bookmarks.iter().filter(|b| matches(&w, &b.url, &b.title)) {
            add(&b.url, &b.title, 20.0, true);
        }
        for v in data.history.iter().filter(|v| matches(&w, &v.url, &v.title)) {
            let days = now.saturating_sub(v.last_visit) as f64 / 86_400_000.0;
            let recency = 10.0 / (1.0 + days);
            add(&v.url, &v.title, recency + (v.visits as f64).ln_1p() * 3.0, false);
        }
        for (score, s) in &mut scored {
            if bare(&s.url.to_lowercase()).starts_with(typed) {
                *score += 50.0;
            }
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().take(limit).map(|(_, s)| s).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file() -> PathBuf {
        std::env::temp_dir().join(format!("tdl-places-{}.json", uuid::Uuid::new_v4().simple()))
    }

    #[test]
    fn visits_are_deduplicated_newest_first() {
        let p = Places::load(None);
        assert!(p.visit("https://a.com/", "A"));
        assert!(p.visit("https://b.com/", "B"));
        assert!(p.visit("https://a.com/", ""));
        let h = p.list("").history;
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].url, "https://a.com/");
        assert_eq!(h[0].visits, 2);
        assert_eq!(h[0].title, "A", "an empty title keeps the old one");
        assert!(!p.visit("about:blank", ""));
        assert!(!p.visit("file:///etc/passwd", ""));
        assert_eq!(p.list("").history.len(), 2);
    }

    #[test]
    fn saves_at_the_same_time_keep_everything() {
        let path = temp_file();
        let p = Places::load(Some(path.clone()));
        // The timer, "Clear history" and quitting can all save at once.
        std::thread::scope(|s| {
            for t in 0..4 {
                let p = &p;
                s.spawn(move || {
                    for i in 0..50 {
                        p.visit(&format!("https://site{t}.test/{i}"), "");
                        p.save_if_dirty();
                    }
                });
            }
        });
        p.save_if_dirty();
        let again = Places::load(Some(path.clone()));
        assert_eq!(again.data.lock().unwrap().history.len(), 200, "the last save has every visit");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_unreadable_file_is_kept_aside() {
        let path = temp_file();
        std::fs::write(&path, "{ not json").unwrap();
        let p = Places::load(Some(path.clone()));
        assert!(p.list("").history.is_empty());
        let mut bad = path.clone().into_os_string();
        bad.push(".bad");
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), "{ not json", "kept for recovery, not overwritten");
        let _ = std::fs::remove_file(bad);
    }

    #[test]
    fn history_is_capped() {
        let p = Places::load(None);
        for i in 0..MAX_HISTORY + 5 {
            p.visit(&format!("https://site.test/{i}"), "");
        }
        assert_eq!(p.data.lock().unwrap().history.len(), MAX_HISTORY);
        assert_eq!(p.list("").history.len(), LIST_LIMIT);
    }

    #[test]
    fn titles_fill_in_later() {
        let p = Places::load(None);
        p.visit("https://a.com/x", "");
        p.add_bookmark("https://a.com/x", "").unwrap();
        p.set_title("https://a.com/x", "Page X");
        let l = p.list("");
        assert_eq!(l.history[0].title, "Page X");
        assert_eq!(l.bookmarks[0].title, "Page X");
        // A bookmark's own title is kept.
        p.set_title("https://a.com/x", "Renamed");
        assert_eq!(p.list("").bookmarks[0].title, "Page X");
    }

    #[test]
    fn bookmarks_add_and_remove() {
        let p = Places::load(None);
        p.add_bookmark("https://v.com/watch?id=1", "One").unwrap();
        p.add_bookmark("https://v.com/watch?id=1", "One, renamed").unwrap();
        assert!(p.is_bookmarked("https://v.com/watch?id=1"));
        assert_eq!(p.list("").bookmarks.len(), 1);
        assert_eq!(p.list("").bookmarks[0].title, "One, renamed");
        assert!(p.add_bookmark("javascript:alert(1)", "x").is_err());
        p.remove_bookmark("https://v.com/watch?id=1");
        assert!(!p.is_bookmarked("https://v.com/watch?id=1"));
    }

    #[test]
    fn list_filters_by_every_word() {
        let p = Places::load(None);
        p.visit("https://videos.example.com/cats", "Funny cats");
        p.visit("https://videos.example.com/dogs", "Good dogs");
        assert_eq!(p.list("funny").history.len(), 1);
        assert_eq!(p.list("example cats").history.len(), 1);
        assert_eq!(p.list("example").history.len(), 2);
        assert_eq!(p.list("birds").history.len(), 0);
    }

    #[test]
    fn suggestions_rank_typed_prefix_then_bookmarks() {
        let p = Places::load(None);
        p.visit("https://news.test/vimeo-story", "A story about Vimeo");
        for _ in 0..5 {
            p.visit("https://other.test/?q=vimeo", "Search: vimeo");
        }
        p.visit("https://vimeo.com/123", "A film");
        p.add_bookmark("https://archive.test/vimeo-list", "Vimeo list").unwrap();

        let s = p.suggest("vimeo", 8);
        assert_eq!(s[0].url, "https://vimeo.com/123", "what was typed is the start of the address");
        assert_eq!(s[1].url, "https://archive.test/vimeo-list");
        assert!(s[1].bookmarked);
        assert_eq!(s.len(), 4);
        assert!(p.suggest("   ", 8).is_empty());
        assert_eq!(p.suggest("vimeo", 2).len(), 2);
        // "www." and the scheme don't count when matching the start.
        p.visit("https://www.dailymotion.com/video/x1", "Clip");
        assert_eq!(p.suggest("dailym", 8)[0].url, "https://www.dailymotion.com/video/x1");
    }

    #[test]
    fn saves_and_loads() {
        let path = temp_file();
        let p = Places::load(Some(path.clone()));
        p.visit("https://a.com/", "A");
        p.add_bookmark("https://b.com/", "B").unwrap();
        p.save_if_dirty();
        assert!(!p.dirty.load(Ordering::Acquire));

        let again = Places::load(Some(path.clone()));
        let l = again.list("");
        assert_eq!(l.history.len(), 1);
        assert_eq!(l.bookmarks[0].title, "B");
        let _ = std::fs::remove_file(&path);

        std::fs::write(&path, "not json").unwrap();
        assert!(Places::load(Some(path.clone())).list("").history.is_empty());
        let _ = std::fs::remove_file(&path);
    }
}
