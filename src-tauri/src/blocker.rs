//! Ad and malware blocking for the built-in browser.
//!
//! Two adblock-rust engines: one built from ad/tracker lists, one from
//! malware/phishing lists. The local proxy asks them about every host the
//! browser connects to; navigation is checked against the malware engine; the
//! injected script asks for cosmetic (element-hiding) CSS.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use serde::Serialize;

use crate::state::now_ms;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Ads,
    Malware,
}

pub struct FilterList {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub category: Category,
}

pub const LISTS: &[FilterList] = &[
    FilterList {
        id: "easylist",
        name: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
        category: Category::Ads,
    },
    FilterList {
        id: "easyprivacy",
        name: "EasyPrivacy",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        category: Category::Ads,
    },
    FilterList {
        id: "pgl",
        name: "Peter Lowe's ad servers",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
        category: Category::Ads,
    },
    FilterList {
        id: "urlhaus",
        name: "URLhaus malware domains",
        url: "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-agh-online.txt",
        category: Category::Malware,
    },
    FilterList {
        id: "phishing",
        name: "Phishing domains",
        url: "https://malware-filter.gitlab.io/malware-filter/phishing-filter-agh.txt",
        category: Category::Malware,
    },
    FilterList {
        id: "hagezi-tif",
        name: "HaGeZi Threat Intelligence (mini)",
        url: "https://cdn.jsdelivr.net/gh/hagezi/dns-blocklists@latest/adblock/tif.mini.txt",
        category: Category::Malware,
    },
];

/// Used until the real lists have been downloaded once.
const SEED_ADS: &str = "\
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||adservice.google.com^
||googletagservices.com^
||amazon-adsystem.com^
||adnxs.com^
||taboola.com^
||outbrain.com^
||popads.net^
||popcash.net^
||propellerads.com^
||adsterra.com^
||exoclick.com^
||onclickads.net^
||ad-maven.com^
||hilltopads.net^
||juicyads.com^
";

/// How old the lists may get before they are downloaded again.
const MAX_AGE: Duration = Duration::from_secs(4 * 24 * 3600);
const RECENT_MAX: usize = 50;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BlockedEntry {
    pub host: String,
    pub category: Category,
    pub at: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListInfo {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub downloaded: bool,
    pub updated_at: Option<u64>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BlockerStatus {
    pub ads_enabled: bool,
    pub malware_enabled: bool,
    pub blocked_ads: u64,
    pub blocked_malware: u64,
    pub updating: bool,
    pub ready: bool,
    pub lists: Vec<ListInfo>,
    pub recent: Vec<BlockedEntry>,
}

pub struct Blocker {
    dir: PathBuf,
    ads: RwLock<Option<Arc<Engine>>>,
    malware: RwLock<Option<Arc<Engine>>>,
    ads_enabled: AtomicBool,
    malware_enabled: AtomicBool,
    allowlist: RwLock<Vec<String>>,
    /// Host of the page in the active tab, for first/third-party matching.
    page_host: RwLock<String>,
    /// Hosts of every open tab: never ad-blocked, since the user opened them.
    open_hosts: RwLock<Vec<String>>,
    blocked_ads: AtomicU64,
    blocked_malware: AtomicU64,
    updating: AtomicBool,
    recent: Mutex<VecDeque<BlockedEntry>>,
    /// Bumped on every change, so the UI is only told when something happened.
    pub revision: AtomicU64,
}

fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_default()
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

impl Blocker {
    pub fn new(dir: PathBuf, ads: bool, malware: bool, allowlist: Vec<String>) -> Self {
        Self {
            dir,
            ads: RwLock::new(None),
            malware: RwLock::new(None),
            ads_enabled: AtomicBool::new(ads),
            malware_enabled: AtomicBool::new(malware),
            allowlist: RwLock::new(allowlist),
            page_host: RwLock::new(String::new()),
            open_hosts: RwLock::new(Vec::new()),
            blocked_ads: AtomicU64::new(0),
            blocked_malware: AtomicU64::new(0),
            updating: AtomicBool::new(false),
            recent: Mutex::new(VecDeque::new()),
            revision: AtomicU64::new(0),
        }
    }

    pub fn configure(&self, ads: bool, malware: bool, allowlist: Vec<String>) {
        self.ads_enabled.store(ads, Ordering::Relaxed);
        self.malware_enabled.store(malware, Ordering::Relaxed);
        *self.allowlist.write().unwrap() = allowlist;
        self.bump();
    }

    /// The active tab's page, and the pages of all open tabs.
    pub fn set_pages(&self, active: &str, all: &[String]) {
        *self.page_host.write().unwrap() = host_of(active);
        *self.open_hosts.write().unwrap() = all.iter().map(|u| host_of(u)).filter(|h| !h.is_empty()).collect();
    }

    #[cfg(test)]
    pub fn set_page(&self, url: &str) {
        self.set_pages(url, &[url.to_string()]);
    }

    fn bump(&self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    fn list_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.txt"))
    }

    fn ads_allowed_on_page(&self) -> bool {
        let page = self.page_host.read().unwrap().clone();
        !page.is_empty()
            && self
                .allowlist
                .read()
                .unwrap()
                .iter()
                .any(|d| host_matches(&page, d))
    }

    fn note(&self, host: &str, category: Category) {
        match category {
            Category::Ads => self.blocked_ads.fetch_add(1, Ordering::Relaxed),
            Category::Malware => self.blocked_malware.fetch_add(1, Ordering::Relaxed),
        };
        let mut r = self.recent.lock().unwrap();
        // Collapse repeats of the same host in a row.
        if r.back().map(|e| e.host == host).unwrap_or(false) {
            return;
        }
        r.push_back(BlockedEntry { host: host.to_string(), category, at: now_ms() });
        while r.len() > RECENT_MAX {
            r.pop_front();
        }
        drop(r);
        self.bump();
    }

    fn engine_blocks(engine: &RwLock<Option<Arc<Engine>>>, url: &str, source: &str, kind: &str) -> bool {
        let engine = engine.read().unwrap().clone();
        let Some(engine) = engine else { return false };
        match Request::new(url, source, kind, "GET") {
            Ok(req) => engine.check_network_request(&req).should_block(),
            Err(_) => false,
        }
    }

    /// Is this URL on a malware/phishing list? Used for navigations and popups.
    pub fn is_malicious(&self, url: &str) -> bool {
        if !self.malware_enabled.load(Ordering::Relaxed) {
            return false;
        }
        Self::engine_blocks(&self.malware, url, "", "document")
            || Self::engine_blocks(&self.malware, url, "", "other")
    }

    /// Checks a request made through the proxy. For HTTPS only the host is
    /// known, so `url` is then `https://host/`.
    pub fn check(&self, url: &str) -> Option<Category> {
        let host = host_of(url);
        if host.is_empty() {
            return None;
        }
        if self.is_malicious(url) {
            self.note(&host, Category::Malware);
            return Some(Category::Malware);
        }
        if !self.ads_enabled.load(Ordering::Relaxed) || self.ads_allowed_on_page() {
            return None;
        }
        let page_host = self.page_host.read().unwrap().clone();
        // Never block a site the user chose to open, in any tab.
        if (!page_host.is_empty() && host_matches(&host, &page_host))
            || self.open_hosts.read().unwrap().iter().any(|h| host_matches(&host, h))
        {
            return None;
        }
        let source = if page_host.is_empty() { String::new() } else { format!("https://{page_host}/") };
        if Self::engine_blocks(&self.ads, url, &source, "other")
            || Self::engine_blocks(&self.ads, url, &source, "script")
        {
            self.note(&host, Category::Ads);
            return Some(Category::Ads);
        }
        None
    }

    /// Element-hiding CSS for a page, or None.
    pub fn cosmetic_css(&self, url: &str) -> Option<String> {
        if !self.ads_enabled.load(Ordering::Relaxed) {
            return None;
        }
        let host = host_of(url);
        if self.allowlist.read().unwrap().iter().any(|d| host_matches(&host, d)) {
            return None;
        }
        let engine = self.ads.read().unwrap().clone()?;
        let res = engine.url_cosmetic_resources(url);
        if res.hide_selectors.is_empty() {
            return None;
        }
        // Chunk the selectors so one bad selector only disables its own chunk.
        let selectors: Vec<&String> = res.hide_selectors.iter().collect();
        let mut css = String::new();
        for chunk in selectors.chunks(100) {
            let joined: Vec<&str> = chunk.iter().map(|s| s.as_str()).collect();
            css.push_str(&joined.join(",\n"));
            css.push_str(" { display: none !important; }\n");
        }
        Some(css)
    }

    fn build(&self, category: Category) -> (Option<Engine>, usize) {
        let mut set = FilterSet::new(false);
        let mut lists = 0;
        for list in LISTS.iter().filter(|l| l.category == category) {
            if let Ok(text) = std::fs::read_to_string(self.list_path(list.id)) {
                set.add_filter_list(text, ParseOptions::default());
                lists += 1;
            }
        }
        if lists == 0 {
            if category == Category::Ads {
                set.add_filter_list(SEED_ADS.to_string(), ParseOptions::default());
            } else {
                return (None, 0);
            }
        }
        (Some(Engine::new_with_filter_set(set)), lists)
    }

    /// (Re)builds both engines from the list files on disk. Slow: run it off
    /// the main thread.
    pub fn load(&self) {
        let (ads, _) = self.build(Category::Ads);
        *self.ads.write().unwrap() = ads.map(Arc::new);
        let (malware, _) = self.build(Category::Malware);
        *self.malware.write().unwrap() = malware.map(Arc::new);
        self.bump();
    }

    pub fn needs_update(&self) -> bool {
        LISTS.iter().any(|l| {
            std::fs::metadata(self.list_path(l.id))
                .and_then(|m| m.modified())
                .map(|t| t.elapsed().map(|e| e > MAX_AGE).unwrap_or(true))
                .unwrap_or(true)
        })
    }

    /// Downloads every list, keeps the old copy of any that fails, then
    /// rebuilds the engines. Returns the ids that failed.
    pub async fn update(self: &Arc<Self>) -> Result<Vec<String>, String> {
        if self.updating.swap(true, Ordering::SeqCst) {
            return Err("An update is already running".into());
        }
        self.bump();
        let result = self.update_inner().await;
        self.updating.store(false, Ordering::SeqCst);
        self.bump();
        result
    }

    async fn update_inner(self: &Arc<Self>) -> Result<Vec<String>, String> {
        tokio::fs::create_dir_all(&self.dir).await.map_err(|e| e.to_string())?;
        let client = reqwest::Client::builder()
            .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(90))
            .build()
            .map_err(|e| e.to_string())?;
        let mut failed = Vec::new();
        for list in LISTS {
            let ok = async {
                let resp = client.get(list.url).send().await.ok()?.error_for_status().ok()?;
                let text = resp.text().await.ok()?;
                // A list with almost nothing in it is probably an error page.
                if text.lines().filter(|l| l.starts_with("||")).count() < 5 {
                    return None;
                }
                let tmp = self.list_path(&format!("{}.tmp", list.id));
                tokio::fs::write(&tmp, text).await.ok()?;
                tokio::fs::rename(&tmp, self.list_path(list.id)).await.ok()
            }
            .await;
            if ok.is_none() {
                failed.push(list.id.to_string());
            }
        }
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.load()).await.map_err(|e| e.to_string())?;
        Ok(failed)
    }

    pub fn status(&self) -> BlockerStatus {
        let lists = LISTS
            .iter()
            .map(|l| {
                let modified = std::fs::metadata(self.list_path(l.id)).and_then(|m| m.modified()).ok();
                ListInfo {
                    id: l.id.into(),
                    name: l.name.into(),
                    category: l.category,
                    downloaded: modified.is_some(),
                    updated_at: modified
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64),
                }
            })
            .collect();
        BlockerStatus {
            ads_enabled: self.ads_enabled.load(Ordering::Relaxed),
            malware_enabled: self.malware_enabled.load(Ordering::Relaxed),
            blocked_ads: self.blocked_ads.load(Ordering::Relaxed),
            blocked_malware: self.blocked_malware.load(Ordering::Relaxed),
            updating: self.updating.load(Ordering::Relaxed),
            ready: self.ads.read().unwrap().is_some(),
            lists,
            recent: self.recent.lock().unwrap().iter().rev().cloned().collect(),
        }
    }
}

/// A blocker built from rule text, for tests in other modules too.
#[cfg(test)]
pub fn blocker_with(ads: &str, malware: &str) -> Blocker {
    let b = Blocker::new(std::env::temp_dir(), true, true, vec![]);
    let mut a = FilterSet::new(false);
    a.add_filter_list(ads.to_string(), ParseOptions::default());
    *b.ads.write().unwrap() = Some(Arc::new(Engine::new_with_filter_set(a)));
    let mut m = FilterSet::new(false);
    m.add_filter_list(malware.to_string(), ParseOptions::default());
    *b.malware.write().unwrap() = Some(Arc::new(Engine::new_with_filter_set(m)));
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ad_hosts_but_not_the_page_itself() {
        let b = blocker_with("||doubleclick.net^\n||ads.example^", "");
        b.set_page("https://news.example.org/story");
        assert_eq!(b.check("https://securepubads.g.doubleclick.net/"), Some(Category::Ads));
        assert_eq!(b.check("https://cdn.example.org/"), None);
        b.set_page("https://doubleclick.net/");
        assert_eq!(b.check("https://doubleclick.net/"), None);
    }

    #[test]
    fn blocks_malware_even_when_ads_are_off() {
        let b = blocker_with("||doubleclick.net^", "||evil.example^");
        b.configure(false, true, vec![]);
        b.set_page("https://news.example.org/");
        assert_eq!(b.check("https://doubleclick.net/"), None);
        assert_eq!(b.check("https://dl.evil.example/"), Some(Category::Malware));
        assert!(b.is_malicious("https://evil.example/payload.exe"));
    }

    #[test]
    fn allowlist_turns_off_ads_for_a_site() {
        let b = blocker_with("||doubleclick.net^", "");
        b.configure(true, true, vec!["news.example.org".into()]);
        b.set_page("https://news.example.org/a");
        assert_eq!(b.check("https://doubleclick.net/"), None);
    }

    #[test]
    fn never_blocks_any_open_tab() {
        let b = blocker_with("||doubleclick.net^\n||ads.example^", "");
        b.set_pages("https://news.example.org/", &["https://news.example.org/".into(), "https://ads.example/".into()]);
        assert_eq!(b.check("https://ads.example/"), None, "a background tab's own site loads");
        assert_eq!(b.check("https://doubleclick.net/"), Some(Category::Ads));
    }

    #[test]
    fn counts_blocks() {
        let b = blocker_with("||doubleclick.net^", "||evil.example^");
        b.set_page("https://a.example.org/");
        b.check("https://doubleclick.net/");
        b.check("https://evil.example/");
        let s = b.status();
        assert_eq!(s.blocked_ads, 1);
        assert_eq!(s.blocked_malware, 1);
        assert_eq!(s.recent.len(), 2);
    }
}
