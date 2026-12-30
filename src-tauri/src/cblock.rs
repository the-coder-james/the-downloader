//! Full-URL ad blocking in the web engine itself (phase 4, ADR-0012).
//!
//! * macOS (WebKit) and Linux (WebKitGTK): the lists are converted to
//!   WebKit's content-blocker JSON, compiled by the engine and added to each
//!   tab, as described below.
//! * Windows (WebView2): every request a tab makes goes through a
//!   `WebResourceRequested` hook, checked in full by the ad engine
//!   (`Blocker::blocks_request`): address, page and type.
//!
//! The proxy only sees host names of HTTPS requests (it never decrypts), so
//! path rules ("/js/flyad.js", "||site.com/ads/*") can't apply there. WebKit
//! can apply them itself: each ad list is converted by adblock-rust to
//! WebKit's content-blocker JSON, compiled once by `WKContentRuleListStore`
//! (WebKit keeps compiled lists on disk, so later starts only look them up)
//! and added to every tab's `WKUserContentController`.
//!
//! * Network rules only (block, block-cookies, exceptions). Element hiding
//!   stays with the injected cosmetic CSS, which follows the page.
//! * Sites on "Allow ads on" (or with ads switched off) get no rules: the
//!   tab's lists are removed before it navigates there.
//! * Malware and phishing stay in the proxy and the navigation check.
//! * WebKit doesn't report what its content blockers block, so the shield
//!   counter only counts what the proxy blocks.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use adblock::content_blocking::{CbRule, CbType};
use adblock::lists::{FilterSet, ParseOptions};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::state::Recover;

/// WebKit's limit per compiled list.
pub const MAX_RULES: usize = 150_000;

/// Rules currently in use (all lists), for the status line in Settings.
static RULES_IN_USE: AtomicUsize = AtomicUsize::new(0);
/// Whether each browser webview currently has the lists: avoids redoing it
/// on every navigation.
static APPLIED: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// The ad engine's request type for a WebView2 resource context
/// (`COREWEBVIEW2_WEB_RESOURCE_CONTEXT`), so rules with `$script`, `$image`…
/// apply as written.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn adblock_kind(context: i32) -> &'static str {
    match context {
        1 => "document",
        2 => "stylesheet",
        3 => "image",
        4 => "media",
        5 => "font",
        6 => "script",
        7 | 8 | 10 => "xmlhttprequest",
        11 => "websocket",
        14 => "ping",
        _ => "other",
    }
}

pub fn rules_in_use() -> Option<u64> {
    cfg!(any(target_os = "macos", target_os = "linux")).then(|| RULES_IN_USE.load(Ordering::Relaxed) as u64)
}

/// Converts one filter list to WebKit content-blocker JSON with its network
/// rules. Over WebKit's limit, all exceptions are kept and the last block
/// rules dropped, so the list never blocks more than its exceptions allow.
/// Returns (json, number of rules), or None when nothing converts.
pub fn convert(list: &str) -> Option<(String, usize)> {
    let mut set = FilterSet::new(true);
    set.add_filter_list(list.to_string(), ParseOptions::default());
    let (rules, _) = set.into_content_blocking().ok()?;
    let mut rules: Vec<CbRule> = rules
        .into_iter()
        .filter(|r| matches!(r.action.typ, CbType::Block | CbType::BlockCookies | CbType::IgnorePreviousRules))
        .collect();
    if rules.len() > MAX_RULES {
        let exceptions = rules.iter().filter(|r| r.action.typ == CbType::IgnorePreviousRules).count();
        let mut blocks_left = MAX_RULES.saturating_sub(exceptions);
        rules.retain(|r| {
            if r.action.typ == CbType::IgnorePreviousRules {
                return true;
            }
            let keep = blocks_left > 0;
            blocks_left = blocks_left.saturating_sub(1);
            keep
        });
    }
    if rules.is_empty() {
        return None;
    }
    let n = rules.len();
    serde_json::to_string(&rules).ok().map(|json| (json, n))
}

/// Bump when `convert` changes, so stored lists are compiled again.
const CONVERSION: &str = "cblock-1";

/// A stable identifier for a list's compiled rules. Taken from the list's
/// text (the conversion's output order varies between runs), so WebKit's
/// stored copy is reused until the list itself changes.
pub fn identifier(id: &str, list_text: &str) -> String {
    let mut h = Sha256::new();
    h.update(CONVERSION.as_bytes());
    h.update(b"\n");
    h.update(list_text.as_bytes());
    let hash = h.finalize();
    let hex: String = hash.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("tdl-{id}-{hex}")
}

/// Should a tab showing `url` get the lists?
fn wanted(app: &AppHandle, url: &str) -> bool {
    app.state::<AppState>().blocker.ads_wanted_on(url)
}

/// Converts the ad lists and hands them to the web engine, then applies them
/// to every open tab. Slow (seconds): runs off the main thread.
pub fn rebuild(app: &AppHandle) {
    if !cfg!(any(target_os = "macos", target_os = "linux")) {
        // Windows checks each request with the engine itself: nothing to build.
        apply_all(app);
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let lists = app.state::<AppState>().blocker.ad_list_texts();
        let converted = tokio::task::spawn_blocking(move || {
            let started = std::time::Instant::now();
            let out: Vec<(String, String, usize)> = lists
                .into_iter()
                .filter_map(|(id, text)| convert(&text).map(|(json, n)| (identifier(id, &text), json, n)))
                .collect();
            log::info!(
                "content blocker: converted {} lists, {} rules in {:.1}s",
                out.len(),
                out.iter().map(|x| x.2).sum::<usize>(),
                started.elapsed().as_secs_f32()
            );
            out
        })
        .await
        .unwrap_or_default();
        #[cfg(target_os = "macos")]
        mac::install(&app, converted);
        #[cfg(target_os = "linux")]
        gtk::install(&app, converted);
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        drop(converted);
    });
}

/// Gives a tab the lists or takes them away, for the page it is going to.
pub fn apply(app: &AppHandle, label: &str, url: &str) {
    // Not before its view exists: the record below would skip it later.
    if app.get_webview(label).is_none() {
        return;
    }
    // Windows: one hook per tab decides per request (and per page).
    #[cfg(windows)]
    win::hook(app, label);
    let want = wanted(app, url);
    {
        let mut applied = APPLIED.locked();
        let map = applied.get_or_insert_with(HashMap::new);
        if map.get(label) == Some(&want) {
            return;
        }
        map.insert(label.to_string(), want);
    }
    #[cfg(target_os = "macos")]
    mac::set(app, label, want);
    #[cfg(target_os = "linux")]
    gtk::set(app, label, want);
}

/// Re-applies to every open tab (after a rebuild or a settings change).
pub fn apply_all(app: &AppHandle) {
    APPLIED.locked().take();
    let state = app.state::<AppState>();
    let tabs: Vec<(String, String)> = state.browser.locked().tabs.iter().map(|t| (t.id.clone(), t.url.clone())).collect();
    for (label, url) in tabs {
        apply(app, &label, &url);
    }
}

pub fn forget(label: &str) {
    if let Some(map) = APPLIED.locked().as_mut() {
        map.remove(label);
    }
    #[cfg(windows)]
    win::forget(label);
}

#[cfg(windows)]
mod win {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use tauri::{AppHandle, Manager};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{take_pwstr, WebResourceRequestedEventHandler};
    use windows::core::{Interface, HSTRING, PWSTR};
    use windows::Win32::System::Com::IStream;

    use crate::state::{AppState, Recover};

    /// Tabs whose webview already has the hook.
    static HOOKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

    pub fn forget(label: &str) {
        if let Some(set) = HOOKED.locked().as_mut() {
            set.remove(label);
        }
    }

    /// Adds the request hook to a tab's webview, once.
    pub fn hook(app: &AppHandle, label: &str) {
        let Some(webview) = app.get_webview(label) else { return };
        if !HOOKED.locked().get_or_insert_with(HashSet::new).insert(label.to_string()) {
            return;
        }
        let (app, label) = (app.clone(), label.to_string());
        let _ = webview.with_webview(move |pw| unsafe {
            let env = pw.environment();
            let Ok(core) = pw.controller().CoreWebView2() else { return };
            let all = HSTRING::from("*");
            // Frames and workers too, where the runtime supports it.
            let filtered = match core.cast::<ICoreWebView2_22>() {
                Ok(core22) => core22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &all,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                ),
                Err(_) => core.AddWebResourceRequestedFilter(&all, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
            };
            if let Err(e) = filtered {
                log::warn!("content blocker: no request filter for {label}: {e}");
                return;
            }
            let tab = label.clone();
            let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let uri = {
                    let mut uri = PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    take_pwstr(uri)
                };
                // Only web requests; the app's own protocols are left alone.
                if !(uri.starts_with("http://") || uri.starts_with("https://")) {
                    return Ok(());
                }
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                args.ResourceContext(&mut context)?;
                let page = crate::browser::page_of(&app, &tab).0;
                let kind = super::adblock_kind(context.0);
                if app.state::<AppState>().blocker.blocks_request(&uri, &page, kind) {
                    let response = env.CreateWebResourceResponse(None::<&IStream>, 403, &HSTRING::from("Blocked"), &HSTRING::new())?;
                    args.SetResponse(&response)?;
                }
                Ok(())
            }));
            let mut token = 0i64;
            if let Err(e) = core.add_WebResourceRequested(&handler, &mut token) {
                log::warn!("content blocker: no request hook for {label}: {e}");
            }
        });
    }
}

#[cfg(target_os = "linux")]
mod gtk {
    //! WebKitGTK's content filters: the same JSON as WebKit on macOS,
    //! compiled into a store on disk and added to each tab. Through the C API:
    //! the Rust bindings leave these functions out.

    use std::cell::{Cell, RefCell};
    use std::ffi::CString;
    use std::rc::Rc;

    use tauri::{AppHandle, Manager};
    use webkit2gtk::glib::translate::ToGlibPtr;
    use webkit2gtk::{ffi as wk, gio, glib, WebViewExt};

    use super::RULES_IN_USE;

    /// A compiled filter (one reference to it).
    struct Filter(*mut wk::WebKitUserContentFilter);

    impl Drop for Filter {
        fn drop(&mut self) {
            unsafe { wk::webkit_user_content_filter_unref(self.0) }
        }
    }

    thread_local! {
        /// The store and the filters live on the main thread, like GTK.
        static STORE: Cell<*mut wk::WebKitUserContentFilterStore> = const { Cell::new(std::ptr::null_mut()) };
        static FILTERS: RefCell<Vec<Filter>> = const { RefCell::new(Vec::new()) };
    }

    /// One list on its way: looked up, or compiled when not stored yet.
    struct Step {
        identifier: CString,
        json: String,
        done: Box<dyn FnOnce(Option<Filter>)>,
    }

    unsafe extern "C" fn on_loaded(_: *mut glib::gobject_ffi::GObject, result: *mut gio::ffi::GAsyncResult, data: glib::ffi::gpointer) {
        let step = unsafe { Box::from_raw(data as *mut Step) };
        let store = STORE.get();
        let mut error = std::ptr::null_mut();
        let filter = unsafe { wk::webkit_user_content_filter_store_load_finish(store, result, &mut error) };
        if !error.is_null() {
            unsafe { glib::ffi::g_error_free(error) };
        }
        if !filter.is_null() {
            log::info!("content blocker: reusing {}", step.identifier.to_string_lossy());
            (step.done)(Some(Filter(filter)));
            return;
        }
        // Not stored yet (first run, or the list changed): compile it.
        log::info!("content blocker: compiling {}", step.identifier.to_string_lossy());
        unsafe {
            let bytes = glib::ffi::g_bytes_new(step.json.as_ptr() as glib::ffi::gconstpointer, step.json.len());
            let id = step.identifier.as_ptr();
            let raw = Box::into_raw(step);
            wk::webkit_user_content_filter_store_save(store, id, bytes, std::ptr::null_mut(), Some(on_saved), raw as glib::ffi::gpointer);
            glib::ffi::g_bytes_unref(bytes);
        }
    }

    unsafe extern "C" fn on_saved(_: *mut glib::gobject_ffi::GObject, result: *mut gio::ffi::GAsyncResult, data: glib::ffi::gpointer) {
        let step = unsafe { Box::from_raw(data as *mut Step) };
        let mut error = std::ptr::null_mut();
        let filter = unsafe { wk::webkit_user_content_filter_store_save_finish(STORE.get(), result, &mut error) };
        if !error.is_null() {
            let message = unsafe { std::ffi::CStr::from_ptr((*error).message) }.to_string_lossy().into_owned();
            log::warn!("content blocker: compiling {} failed: {message}", step.identifier.to_string_lossy());
            unsafe { glib::ffi::g_error_free(error) };
        }
        (step.done)((!filter.is_null()).then(|| Filter(filter)));
    }

    /// Looks up or compiles each list, keeps them, then applies to every tab.
    pub fn install(app: &AppHandle, converted: Vec<(String, String, usize)>) {
        let Some(dir) = app.path().app_cache_dir().ok().map(|d| d.join("content-filters")) else { return };
        let _ = std::fs::create_dir_all(&dir);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if STORE.get().is_null() {
                let Ok(path) = CString::new(dir.to_string_lossy().as_bytes()) else { return };
                STORE.set(unsafe { wk::webkit_user_content_filter_store_new(path.as_ptr()) });
            }
            let total: usize = converted.iter().map(|x| x.2).sum();
            let pending = Rc::new(Cell::new(converted.len()));
            let found: Rc<RefCell<Vec<Filter>>> = Rc::new(RefCell::new(Vec::new()));
            let finish = {
                let (found, handle) = (found.clone(), handle.clone());
                Rc::new(move || {
                    let filters = std::mem::take(&mut *found.borrow_mut());
                    log::info!("content blocker: {} lists ready", filters.len());
                    FILTERS.with(|f| *f.borrow_mut() = filters);
                    RULES_IN_USE.store(total, std::sync::atomic::Ordering::Relaxed);
                    super::apply_all(&handle);
                })
            };
            if converted.is_empty() {
                finish();
                return;
            }
            for (identifier, json, _) in converted {
                let Ok(identifier) = CString::new(identifier) else { continue };
                let (found, pending, finish) = (found.clone(), pending.clone(), finish.clone());
                let done = Box::new(move |filter: Option<Filter>| {
                    if let Some(f) = filter {
                        found.borrow_mut().push(f);
                    }
                    pending.set(pending.get() - 1);
                    if pending.get() == 0 {
                        finish();
                    }
                });
                let id = identifier.as_ptr();
                let step = Box::into_raw(Box::new(Step { identifier, json, done }));
                unsafe { wk::webkit_user_content_filter_store_load(STORE.get(), id, std::ptr::null_mut(), Some(on_loaded), step as glib::ffi::gpointer) };
            }
        });
    }

    /// Adds or removes the filters on one webview.
    pub fn set(app: &AppHandle, label: &str, on: bool) {
        let Some(webview) = app.get_webview(label) else { return };
        let _ = webview.with_webview(move |pw| {
            let Some(manager) = pw.inner().user_content_manager() else { return };
            let manager: *mut wk::WebKitUserContentManager = manager.to_glib_none().0;
            unsafe { wk::webkit_user_content_manager_remove_all_filters(manager) };
            if on {
                FILTERS.with(|filters| {
                    for f in filters.borrow().iter() {
                        unsafe { wk::webkit_user_content_manager_add_filter(manager, f.0) };
                    }
                });
            }
        });
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::rc::Rc;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSArray, NSError, NSString};
    use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKWebView};
    use tauri::{AppHandle, Manager};

    use super::RULES_IN_USE;

    thread_local! {
        /// Compiled lists. WebKit objects stay on the main thread.
        static LISTS: RefCell<Vec<Retained<WKContentRuleList>>> = const { RefCell::new(Vec::new()) };
    }

    /// Looks up or compiles each list, keeps them, removes stale ones, then
    /// applies to every tab. All on the main thread.
    pub fn install(app: &AppHandle, converted: Vec<(String, String, usize)>) {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else {
                log::warn!("content blocker: no WebKit rule list store");
                return;
            };
            let total: usize = converted.iter().map(|x| x.2).sum();
            let wanted: Vec<String> = converted.iter().map(|x| x.0.clone()).collect();
            let pending = Rc::new(RefCell::new(converted.len()));
            let found: Rc<RefCell<Vec<Retained<WKContentRuleList>>>> = Rc::new(RefCell::new(Vec::new()));

            let finish = {
                let store = store.clone();
                let handle = handle.clone();
                let found = found.clone();
                Rc::new(move || {
                    let lists = std::mem::take(&mut *found.borrow_mut());
                    log::info!("content blocker: {} lists ready", lists.len());
                    LISTS.with(|l| *l.borrow_mut() = lists);
                    RULES_IN_USE.store(total, std::sync::atomic::Ordering::Relaxed);
                    remove_stale(&store, wanted.clone());
                    super::apply_all(&handle);
                })
            };
            if converted.is_empty() {
                finish();
                return;
            }

            for (identifier, json, _) in converted {
                let id_ns = NSString::from_str(&identifier);
                let store2 = store.clone();
                let found = found.clone();
                let pending = pending.clone();
                let finish = finish.clone();
                let lookup = RcBlock::new(move |list: *mut WKContentRuleList, _err: *mut NSError| {
                    let done = {
                        let found = found.clone();
                        let pending = pending.clone();
                        let finish = finish.clone();
                        move |list: Option<Retained<WKContentRuleList>>| {
                            if let Some(l) = list {
                                found.borrow_mut().push(l);
                            }
                            *pending.borrow_mut() -= 1;
                            if *pending.borrow() == 0 {
                                finish();
                            }
                        }
                    };
                    if let Some(existing) = unsafe { Retained::retain(list) } {
                        log::info!("content blocker: reusing {}", identifier_for_log(&id_ns));
                        done(Some(existing));
                        return;
                    }
                    log::info!("content blocker: compiling {}", identifier_for_log(&id_ns));
                    // Not compiled yet (first run, or the list changed).
                    let name = NSString::from_str(&identifier_for_log(&id_ns));
                    let json_ns = NSString::from_str(&json);
                    let compiled = RcBlock::new(move |list: *mut WKContentRuleList, err: *mut NSError| {
                        let list = unsafe { Retained::retain(list) };
                        if list.is_none() {
                            let why = unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string()).unwrap_or_default();
                            log::warn!("content blocker: compiling {name} failed: {why}");
                        }
                        done(list);
                    });
                    unsafe {
                        store2.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                            Some(&id_ns),
                            Some(&json_ns),
                            Some(&compiled),
                        )
                    };
                });
                unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&NSString::from_str(&identifier)), Some(&lookup)) };
            }
        });
    }

    fn identifier_for_log(id: &NSString) -> String {
        id.to_string()
    }

    /// Removes compiled lists of ours that are no longer used.
    fn remove_stale(store: &Retained<WKContentRuleListStore>, wanted: Vec<String>) {
        let store2 = store.clone();
        let block = RcBlock::new(move |ids: *mut NSArray<NSString>| {
            let Some(ids) = (unsafe { ids.as_ref() }) else { return };
            for id in ids.iter() {
                let s = id.to_string();
                if s.starts_with("tdl-") && !wanted.contains(&s) {
                    let noop = RcBlock::new(|_err: *mut NSError| {});
                    unsafe { store2.removeContentRuleListForIdentifier_completionHandler(Some(&id), Some(&noop)) };
                }
            }
        });
        unsafe { store.getAvailableContentRuleListIdentifiers(Some(&block)) };
    }

    /// Adds or removes the lists on one webview.
    pub fn set(app: &AppHandle, label: &str, on: bool) {
        let Some(webview) = app.get_webview(label) else { return };
        let _ = webview.with_webview(move |pw| {
            let wk = pw.inner() as *const WKWebView;
            let Some(wk) = (unsafe { wk.as_ref() }) else { return };
            let controller = unsafe { wk.configuration().userContentController() };
            unsafe { controller.removeAllContentRuleLists() };
            if on {
                LISTS.with(|lists| {
                    for l in lists.borrow().iter() {
                        unsafe { controller.addContentRuleList(l) };
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_webview2_request_types() {
        assert_eq!(adblock_kind(1), "document");
        assert_eq!(adblock_kind(6), "script");
        assert_eq!(adblock_kind(3), "image");
        assert_eq!(adblock_kind(8), "xmlhttprequest", "fetch");
        assert_eq!(adblock_kind(16), "other");
        assert_eq!(adblock_kind(99), "other");
    }

    #[test]
    fn converts_network_rules_only() {
        let list = "\
||ads.example.com^
/js/flyad.js
@@||example.com/js/flyad.js
example.com##.banner
##.ad-slot
";
        let (json, n) = convert(list).unwrap();
        let rules: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        assert_eq!(rules.len(), n);
        let kinds: Vec<&str> = rules.iter().map(|r| r["action"]["type"].as_str().unwrap()).collect();
        assert!(kinds.contains(&"block"));
        assert!(!kinds.contains(&"css-display-none"), "element hiding stays with the cosmetic CSS");
        // Exceptions come after the blocks they undo.
        let first_exception = kinds.iter().position(|k| *k == "ignore-previous-rules").unwrap();
        assert!(kinds[..first_exception].contains(&"block"));
        assert!(json.contains("flyad"));
    }

    #[test]
    fn nothing_to_convert() {
        assert!(convert("! only a comment\nexample.com##.x\n").is_none());
    }

    #[test]
    fn identifiers_follow_the_rules() {
        let a = identifier("easylist", "||a.test^");
        assert!(a.starts_with("tdl-easylist-") && a.len() == "tdl-easylist-".len() + 12);
        assert_eq!(a, identifier("easylist", "||a.test^"), "the same list keeps its compiled rules");
        assert_ne!(a, identifier("easylist", "||b.test^"));
    }

    /// The real lists, if this machine has them (from a run of the app): they
    /// convert within WebKit's limit. `cargo test -- --ignored real_lists`.
    #[test]
    #[ignore = "reads the app's downloaded filter lists"]
    fn real_lists_convert() {
        let dir = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap()
            .join("Library/Application Support/dev.thedownloader.desktop/filters");
        for id in ["easylist", "easyprivacy", "pgl"] {
            let Ok(text) = std::fs::read_to_string(dir.join(format!("{id}.txt"))) else { continue };
            let t = std::time::Instant::now();
            let (json, n) = convert(&text).unwrap();
            println!("{id}: {n} rules, {} KB JSON, {:.2}s", json.len() / 1024, t.elapsed().as_secs_f32());
            assert!(n <= MAX_RULES);
        }
    }
}
