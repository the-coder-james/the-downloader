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
use crate::state::{Recover, RecoverRw};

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
    /// Used unless switched off; the others are opt-in (Settings → Protection).
    pub default_on: bool,
    /// For grouping in Settings: "Ads", "Malware", "Regional" or "More".
    pub group: &'static str,
}

pub const LISTS: &[FilterList] = &[
    FilterList {
        id: "easylist",
        name: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
        category: Category::Ads,
        default_on: true,
        group: "Ads",
    },
    FilterList {
        id: "easyprivacy",
        name: "EasyPrivacy",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        category: Category::Ads,
        default_on: true,
        group: "Ads",
    },
    FilterList {
        id: "pgl",
        name: "Peter Lowe's ad servers",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
        category: Category::Ads,
        default_on: true,
        group: "Ads",
    },
    FilterList {
        id: "urlhaus",
        name: "URLhaus malware domains",
        url: "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-agh-online.txt",
        category: Category::Malware,
        default_on: true,
        group: "Malware",
    },
    FilterList {
        id: "phishing",
        name: "Phishing domains",
        url: "https://malware-filter.gitlab.io/malware-filter/phishing-filter-agh.txt",
        category: Category::Malware,
        default_on: true,
        group: "Malware",
    },
    FilterList {
        id: "hagezi-tif",
        name: "HaGeZi Threat Intelligence (mini)",
        url: "https://cdn.jsdelivr.net/gh/hagezi/dns-blocklists@latest/adblock/tif.mini.txt",
        category: Category::Malware,
        default_on: true,
        group: "Malware",
    },
    FilterList {
        id: "ubo-filters",
        name: "uBlock filters",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.txt",
        category: Category::Ads,
        default_on: false,
        group: "More",
    },
    FilterList {
        id: "ubo-privacy",
        name: "uBlock filters – Privacy",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.txt",
        category: Category::Ads,
        default_on: false,
        group: "More",
    },
    FilterList {
        id: "ubo-cookies",
        name: "uBlock filters – Cookie notices",
        url: "https://ublockorigin.github.io/uAssets/filters/annoyances-cookies.txt",
        category: Category::Ads,
        default_on: false,
        group: "More",
    },
    FilterList {
        id: "hagezi-pro",
        name: "HaGeZi Multi PRO (large: ads, trackers, more)",
        url: "https://cdn.jsdelivr.net/gh/hagezi/dns-blocklists@latest/adblock/pro.txt",
        category: Category::Ads,
        default_on: false,
        group: "More",
    },
    FilterList {
        id: "easylist-de",
        name: "EasyList Germany",
        url: "https://easylist.to/easylistgermany/easylistgermany.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
    FilterList {
        id: "liste-fr",
        name: "Liste FR (French)",
        url: "https://easylist-downloads.adblockplus.org/liste_fr.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
    FilterList {
        id: "easylist-it",
        name: "EasyList Italy",
        url: "https://easylist-downloads.adblockplus.org/easylistitaly.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
    FilterList {
        id: "easylist-es",
        name: "EasyList Spanish",
        url: "https://easylist-downloads.adblockplus.org/easylistspanish.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
    FilterList {
        id: "easylist-nl",
        name: "EasyList Dutch",
        url: "https://easylist-downloads.adblockplus.org/easylistdutch.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
    FilterList {
        id: "easylist-pt",
        name: "EasyList Portuguese",
        url: "https://easylist-downloads.adblockplus.org/easylistportuguese.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
    FilterList {
        id: "easylist-pl",
        name: "EasyList Polish",
        url: "https://easylist-downloads.adblockplus.org/easylistpolish.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
    FilterList {
        id: "easylist-cn",
        name: "EasyList China",
        url: "https://easylist-downloads.adblockplus.org/easylistchina.txt",
        category: Category::Ads,
        default_on: false,
        group: "Regional",
    },
];

/// Lists that can be switched on in Settings.
pub fn optional_ids() -> Vec<&'static str> {
    LISTS.iter().filter(|l| !l.default_on).map(|l| l.id).collect()
}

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
    /// Off unless chosen in Settings.
    pub optional: bool,
    pub enabled: bool,
    pub group: String,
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
    /// Rules the web engine applies to full addresses (macOS); None where
    /// only host-level blocking exists.
    pub full_url_rules: Option<u64>,
    /// "off", "setting up", "ready (N scriptlets)" or "error: ...".
    pub scriptlets: String,
}

pub struct Blocker {
    dir: PathBuf,
    ads: RwLock<Option<Arc<Engine>>>,
    malware: RwLock<Option<Arc<Engine>>>,
    ads_enabled: AtomicBool,
    malware_enabled: AtomicBool,
    allowlist: RwLock<Vec<String>>,
    /// Optional lists switched on in Settings.
    extra: RwLock<Vec<String>>,
    /// Scriptlet resources (scriptlets.rs), and whether to inject them.
    scriptlet_resources: RwLock<Option<Vec<adblock::resources::Resource>>>,
    scriptlets_on: AtomicBool,
    scriptlets_state: RwLock<String>,
    /// One engine rebuild at a time, so a slow one can't overwrite a newer one.
    build_lock: Mutex<()>,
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
            extra: RwLock::new(Vec::new()),
            scriptlet_resources: RwLock::new(None),
            scriptlets_on: AtomicBool::new(false),
            scriptlets_state: RwLock::new("off".into()),
            build_lock: Mutex::new(()),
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
        *self.allowlist.write_lock() = allowlist;
        self.bump();
    }

    /// Sets the optional lists in use. Returns true when that changed (the
    /// engines then need a rebuild, and new lists a download).
    pub fn set_extra_lists(&self, ids: &[String]) -> bool {
        let mut ids: Vec<String> = ids.iter().filter(|i| optional_ids().contains(&i.as_str())).cloned().collect();
        ids.sort();
        ids.dedup();
        let mut current = self.extra.write_lock();
        if *current == ids {
            return false;
        }
        *current = ids;
        drop(current);
        self.bump();
        true
    }

    /// The lists in use: the default ones and the optional ones switched on.
    fn active_lists(&self) -> Vec<&'static FilterList> {
        let extra = self.extra.read_lock();
        LISTS.iter().filter(|l| l.default_on || extra.iter().any(|e| e == l.id)).collect()
    }

    /// Whether some list in use has never been downloaded.
    pub fn missing_lists(&self) -> bool {
        self.active_lists().iter().any(|l| !self.list_path(l.id).is_file())
    }

    /// The active tab's page, and the pages of all open tabs.
    pub fn set_pages(&self, active: &str, all: &[String]) {
        *self.page_host.write_lock() = host_of(active);
        *self.open_hosts.write_lock() = all.iter().map(|u| host_of(u)).filter(|h| !h.is_empty()).collect();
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
        let page = self.page_host.read_lock().clone();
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
        let mut r = self.recent.locked();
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
        let engine = engine.read_lock().clone();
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
        let page_host = self.page_host.read_lock().clone();
        // Never block a site the user chose to open, in any tab.
        if (!page_host.is_empty() && host_matches(&host, &page_host))
            || self.open_hosts.read_lock().iter().any(|h| host_matches(&host, h))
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

    /// A request a page makes, checked in full: address, page and type. For
    /// web engines that show the app every request (WebView2 on Windows),
    /// where the proxy only sees host names of HTTPS requests. Ad and tracker
    /// rules only; the page itself (a navigation) is never blocked here.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn blocks_request(&self, url: &str, page: &str, kind: &str) -> bool {
        let host = host_of(url);
        if host.is_empty() || kind == "document" || !self.ads_wanted_on(page) {
            return false;
        }
        if Self::engine_blocks(&self.ads, url, page, kind) {
            self.note(&host, Category::Ads);
            return true;
        }
        false
    }

    /// Whether ad blocking applies on a page: ads on, and the site not on
    /// "Allow ads on".
    pub fn ads_wanted_on(&self, url: &str) -> bool {
        let host = host_of(url);
        self.ads_enabled.load(Ordering::Relaxed)
            && !self.allowlist.read_lock().iter().any(|d| !host.is_empty() && host_matches(&host, d))
    }

    /// The text of each downloaded ad list (for the content blocker), or the
    /// seed list before any download.
    pub fn ad_list_texts(&self) -> Vec<(&'static str, String)> {
        let texts: Vec<(&'static str, String)> = self
            .active_lists()
            .into_iter()
            .filter(|l| l.category == Category::Ads)
            .filter_map(|l| std::fs::read_to_string(self.list_path(l.id)).ok().map(|t| (l.id, t)))
            .collect();
        if texts.is_empty() {
            vec![("seed", SEED_ADS.to_string())]
        } else {
            texts
        }
    }

    /// Element-hiding CSS for a page, or None.
    pub fn cosmetic_css(&self, url: &str) -> Option<String> {
        if !self.ads_enabled.load(Ordering::Relaxed) {
            return None;
        }
        let host = host_of(url);
        if self.allowlist.read_lock().iter().any(|d| host_matches(&host, d)) {
            return None;
        }
        let engine = self.ads.read_lock().clone()?;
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
        for list in self.active_lists().into_iter().filter(|l| l.category == category) {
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
        // Debug builds only: extra rules for scripted tests.
        if cfg!(debug_assertions) && category == Category::Ads {
            if let Ok(rules) = std::env::var("TDL_DEV_RULES") {
                set.add_filter_list(rules.replace("\\n", "\n"), ParseOptions::default());
            }
        }
        let mut engine = Engine::new_with_filter_set(set);
        if category == Category::Ads {
            if let Some(res) = self.scriptlet_resources.read_lock().clone() {
                engine.use_resources(res);
            }
        }
        (Some(engine), lists)
    }

    /// Hands the scriptlet resources to the ad engine (rebuilds it).
    pub fn set_scriptlet_resources(&self, resources: Vec<adblock::resources::Resource>) {
        let n = resources.iter().filter(|r| !r.name.ends_with(".fn")).count();
        let _guard = self.build_lock.locked();
        *self.scriptlet_resources.write_lock() = Some(resources);
        let (ads, _) = self.build(Category::Ads);
        *self.ads.write_lock() = ads.map(Arc::new);
        *self.scriptlets_state.write_lock() = format!("ready ({n} scriptlets)");
        self.bump();
    }

    pub fn set_scriptlets_on(&self, on: bool) {
        self.scriptlets_on.store(on, Ordering::Relaxed);
        if !on {
            *self.scriptlets_state.write_lock() = "off".into();
        }
        self.bump();
    }

    pub fn set_scriptlets_state(&self, state: &str) {
        *self.scriptlets_state.write_lock() = state.into();
        self.bump();
    }

    /// The scriptlets to run on a page (empty: none), when switched on and ads
    /// are blocked there.
    pub fn scriptlet_js(&self, url: &str) -> String {
        if !self.scriptlets_on.load(Ordering::Relaxed) || !self.ads_wanted_on(url) || self.scriptlet_resources.read_lock().is_none() {
            return String::new();
        }
        let Some(engine) = self.ads.read_lock().clone() else { return String::new() };
        engine.url_cosmetic_resources(url).injected_script
    }

    /// (Re)builds both engines from the list files on disk. Slow: run it off
    /// the main thread.
    pub fn load(&self) {
        let _guard = self.build_lock.locked();
        let (ads, _) = self.build(Category::Ads);
        *self.ads.write_lock() = ads.map(Arc::new);
        let (malware, _) = self.build(Category::Malware);
        *self.malware.write_lock() = malware.map(Arc::new);
        self.bump();
    }

    pub fn needs_update(&self) -> bool {
        self.active_lists().iter().any(|l| {
            std::fs::metadata(self.list_path(l.id))
                .and_then(|m| m.modified())
                .map(|t| t.elapsed().map(|e| e > MAX_AGE).unwrap_or(true))
                .unwrap_or(true)
        })
    }

    /// Downloads every list, keeps the old copy of any that fails, then
    /// rebuilds the engines. Returns the ids that failed.
    pub async fn update(self: &Arc<Self>) -> Result<Vec<String>, String> {
        self.fetch(false).await
    }

    /// Downloads only lists in use that were never downloaded (a list just
    /// switched on), then rebuilds the engines.
    pub async fn download_missing(self: &Arc<Self>) -> Result<Vec<String>, String> {
        self.fetch(true).await
    }

    async fn fetch(self: &Arc<Self>, only_missing: bool) -> Result<Vec<String>, String> {
        if self.updating.swap(true, Ordering::SeqCst) {
            return Err("An update is already running".into());
        }
        self.bump();
        let result = self.update_inner(only_missing).await;
        self.updating.store(false, Ordering::SeqCst);
        self.bump();
        result
    }

    async fn update_inner(self: &Arc<Self>, only_missing: bool) -> Result<Vec<String>, String> {
        tokio::fs::create_dir_all(&self.dir).await.map_err(|e| e.to_string())?;
        let client = reqwest::Client::builder()
            .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(90))
            .build()
            .map_err(|e| e.to_string())?;
        let mut failed = Vec::new();
        for list in self.active_lists().into_iter().filter(|l| !only_missing || !self.list_path(l.id).is_file()) {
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
                    optional: !l.default_on,
                    enabled: l.default_on || self.extra.read_lock().iter().any(|e| e == l.id),
                    group: l.group.into(),
                }
            })
            .collect();
        BlockerStatus {
            ads_enabled: self.ads_enabled.load(Ordering::Relaxed),
            malware_enabled: self.malware_enabled.load(Ordering::Relaxed),
            blocked_ads: self.blocked_ads.load(Ordering::Relaxed),
            blocked_malware: self.blocked_malware.load(Ordering::Relaxed),
            updating: self.updating.load(Ordering::Relaxed),
            ready: self.ads.read_lock().is_some(),
            full_url_rules: crate::cblock::rules_in_use(),
            scriptlets: self.scriptlets_state.read_lock().clone(),
            lists,
            recent: self.recent.locked().iter().rev().cloned().collect(),
        }
    }
}

/// A blocker built from rule text, for tests in other modules too.
#[cfg(test)]
pub fn blocker_with(ads: &str, malware: &str) -> Blocker {
    let b = Blocker::new(std::env::temp_dir(), true, true, vec![]);
    let mut a = FilterSet::new(false);
    a.add_filter_list(ads.to_string(), ParseOptions::default());
    *b.ads.write_lock() = Some(Arc::new(Engine::new_with_filter_set(a)));
    let mut m = FilterSet::new(false);
    m.add_filter_list(malware.to_string(), ParseOptions::default());
    *b.malware.write_lock() = Some(Arc::new(Engine::new_with_filter_set(m)));
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_whole_requests() {
        let b = blocker_with("/ads/*.js\n||tracker.test^$third-party", "");
        // A first-party ad path: what the proxy can't see over HTTPS.
        assert!(b.blocks_request("https://news.test/ads/banner.js", "https://news.test/story", "script"));
        assert!(!b.blocks_request("https://news.test/app.js", "https://news.test/story", "script"));
        assert!(b.blocks_request("https://tracker.test/p.gif", "https://news.test/story", "image"));
        assert!(!b.blocks_request("https://news.test/ads/banner.js", "https://news.test/", "document"), "never the page itself");
        assert_eq!(b.status().blocked_ads, 2, "counted");
        b.configure(true, true, vec!["news.test".into()]);
        assert!(!b.blocks_request("https://news.test/ads/banner.js", "https://news.test/story", "script"), "Allow ads on");
        b.configure(false, true, vec![]);
        assert!(!b.blocks_request("https://tracker.test/p.gif", "https://news.test/story", "image"), "ads off");
    }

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

    #[test]
    fn optional_lists_are_off_until_chosen() {
        let dir = std::env::temp_dir().join(format!("tdl-lists-{}", uuid::Uuid::new_v4().simple()));
        let b = Blocker::new(dir.clone(), true, true, vec![]);
        let ids = |b: &Blocker| b.active_lists().iter().map(|l| l.id).collect::<Vec<_>>();
        assert!(!ids(&b).contains(&"ubo-filters"));
        assert!(ids(&b).contains(&"easylist"));
        assert!(b.set_extra_lists(&["ubo-filters".into(), "not-a-list".into(), "easylist".into()]));
        assert!(ids(&b).contains(&"ubo-filters"));
        assert!(!b.set_extra_lists(&["ubo-filters".into()]), "no change");
        let st = b.status();
        let ubo = st.lists.iter().find(|l| l.id == "ubo-filters").unwrap();
        assert!(ubo.optional && ubo.enabled && ubo.group == "More");
        assert!(b.missing_lists());
        // Unique ids, every optional list is an ad list with an https address.
        let mut seen = std::collections::HashSet::new();
        for l in LISTS {
            assert!(seen.insert(l.id), "{}", l.id);
            assert!(l.url.starts_with("https://"));
            assert!(l.default_on || l.category == Category::Ads);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
