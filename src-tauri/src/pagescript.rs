//! Puts a page's scriptlets into its tab before it loads (ADR-0015).
//!
//! The engines run these scripts at document start, before the page's own
//! scripts, which is when scriptlets must run.
//!
//! * macOS (WebKit): a tab's user scripts can only be replaced all together,
//!   so the tab's current scripts (Tauri's own and the media detector) are
//!   read, our previous scriptlet script is dropped, and the rest are added
//!   back, followed by the new one.
//! * Linux (WebKitGTK): our previous user script is removed and the new one
//!   added (top frame, document start).
//! * Windows (WebView2): our previous script is removed by its id and the
//!   new one added. WebView2 runs added scripts in every frame, so ours
//!   checks that it is the top frame, as on the other systems.

use std::collections::HashMap;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::state::Recover;

/// Marks our script, so it can be found and replaced.
const MARKER: &str = "/*tdl-scriptlets*/";

/// What each tab has now (a hash of the script), to avoid needless swaps.
static APPLIED: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// The page script: scriptlets inside a function, with the `scriptletGlobals`
/// object uBlock Origin's scriptlets expect (without it they fail silently),
/// and so their helper functions don't become page globals.
pub fn wrap(js: &str) -> String {
    format!("{MARKER}\n(function () {{\nconst scriptletGlobals = {{}};\n{js}\n}})();")
}

fn hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Sets the scriptlets for the page a tab is about to load.
pub fn apply(app: &AppHandle, label: &str, url: &str) {
    // Not before its view exists: the record below would skip it later.
    if app.get_webview(label).is_none() {
        return;
    }
    let js = app.state::<AppState>().blocker.scriptlet_js(url);
    let h = hash(&js);
    {
        let mut applied = APPLIED.locked();
        let map = applied.get_or_insert_with(HashMap::new);
        // Nothing before and nothing now, or the same script: no change.
        if map.get(label).copied().unwrap_or(hash("")) == h {
            return;
        }
        map.insert(label.to_string(), h);
    }
    #[cfg(target_os = "macos")]
    mac::set(app, label, js);
    #[cfg(target_os = "linux")]
    gtk::set(app, label, js);
    #[cfg(windows)]
    win::set(app, label, js);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    let _ = (app, js);
}

/// The scriptlets for a tab's first page, to put in the webview when it is
/// created (its first load starts before `apply` could reach it). Marked like
/// the others, so the next navigation replaces it. macOS only.
pub fn initial(app: &AppHandle, label: &str, url: &str) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let js = app.state::<AppState>().blocker.scriptlet_js(url);
    APPLIED.locked().get_or_insert_with(HashMap::new).insert(label.to_string(), hash(&js));
    (!js.is_empty()).then(|| wrap(&js))
}

pub fn forget(label: &str) {
    if let Some(map) = APPLIED.locked().as_mut() {
        map.remove(label);
    }
    #[cfg(windows)]
    win::forget(label);
}

/// `wrap`, running only in the top frame (for engines that inject into
/// every frame).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn wrap_top_only(js: &str) -> String {
    format!("{MARKER}\nif (window === window.top) (function () {{\nconst scriptletGlobals = {{}};\n{js}\n}})();")
}

#[cfg(target_os = "linux")]
mod gtk {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use tauri::{AppHandle, Manager};
    use webkit2gtk::{UserContentInjectedFrames, UserContentManagerExt, UserScript, UserScriptInjectionTime, WebViewExt};

    thread_local! {
        /// Our current script in each tab (GTK objects stay on the main thread).
        static SCRIPTS: RefCell<HashMap<String, UserScript>> = RefCell::new(HashMap::new());
    }

    pub fn set(app: &AppHandle, label: &str, js: String) {
        let Some(webview) = app.get_webview(label) else { return };
        let label = label.to_string();
        let _ = webview.with_webview(move |pw| {
            let Some(manager) = pw.inner().user_content_manager() else { return };
            SCRIPTS.with(|scripts| {
                let mut scripts = scripts.borrow_mut();
                if let Some(old) = scripts.remove(&label) {
                    manager.remove_script(&old);
                }
                if !js.is_empty() {
                    let script = UserScript::new(&super::wrap(&js), UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, &[], &[]);
                    manager.add_script(&script);
                    scripts.insert(label, script);
                }
            });
        });
    }
}

#[cfg(windows)]
mod win {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use tauri::{AppHandle, Manager};
    use webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler;
    use windows::core::HSTRING;

    use crate::state::Recover;

    /// Our current script's id in each tab, as WebView2 gave it.
    static IDS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

    pub fn forget(label: &str) {
        if let Some(ids) = IDS.locked().as_mut() {
            ids.remove(label);
        }
    }

    pub fn set(app: &AppHandle, label: &str, js: String) {
        let Some(webview) = app.get_webview(label) else { return };
        let label = label.to_string();
        let _ = webview.with_webview(move |pw| unsafe {
            let Ok(core) = pw.controller().CoreWebView2() else { return };
            if let Some(old) = IDS.locked().get_or_insert_with(HashMap::new).remove(&label) {
                let _ = core.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(old));
            }
            if js.is_empty() {
                return;
            }
            let source = HSTRING::from(super::wrap_top_only(&js));
            let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, id| {
                if result.is_ok() {
                    IDS.locked().get_or_insert_with(HashMap::new).insert(label, id);
                }
                Ok(())
            }));
            if let Err(e) = core.AddScriptToExecuteOnDocumentCreated(&source, &handler) {
                log::warn!("scriptlets: could not add the page script: {e}");
            }
        });
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::MainThreadMarker;
    use objc2_foundation::NSString;
    use objc2_web_kit::{WKUserScript, WKUserScriptInjectionTime, WKWebView};
    use tauri::{AppHandle, Manager};

    use super::MARKER;

    pub fn set(app: &AppHandle, label: &str, js: String) {
        let Some(webview) = app.get_webview(label) else { return };
        let _ = webview.with_webview(move |pw| {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let wk = pw.inner() as *const WKWebView;
            let Some(wk) = (unsafe { wk.as_ref() }) else { return };
            let controller = unsafe { wk.configuration().userContentController() };
            let current = unsafe { controller.userScripts() };
            let keep: Vec<_> = current.iter().filter(|s| !unsafe { s.source() }.to_string().starts_with(MARKER)).collect();
            unsafe { controller.removeAllUserScripts() };
            for s in &keep {
                unsafe { controller.addUserScript(s) };
            }
            if !js.is_empty() {
                let source = NSString::from_str(&super::wrap(&js));
                let script = unsafe {
                    WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                        mtm.alloc::<WKUserScript>(),
                        &source,
                        WKUserScriptInjectionTime::AtDocumentStart,
                        true,
                    )
                };
                unsafe { controller.addUserScript(&script) };
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_top_frame_only_wrapper() {
        let w = super::wrap_top_only("window.x = 1;");
        assert!(w.starts_with(super::MARKER));
        assert!(w.contains("if (window === window.top) (function () {"));
        assert!(w.contains("const scriptletGlobals = {};") && w.contains("window.x = 1;"));
    }

    #[test]
    fn wraps_scriptlets() {
        let w = super::wrap("setConstant(\"a\", \"1\")");
        assert!(w.starts_with(super::MARKER), "found again by the marker");
        assert!(w.contains("const scriptletGlobals = {};"));
        assert!(w.trim_end().ends_with("})();"));
    }
}
