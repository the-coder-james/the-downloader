# ADR-0015: uBlock-style scriptlets (opt-in, macOS)

- Status: accepted for macOS (2026-12-24).

## Context

Anti-adblock walls ("please disable your ad blocker") and some annoyances can't be handled by blocking requests or hiding elements. Filter lists, uBlock filters above all, handle them with *scriptlets*: small functions run in the page before its own scripts, for example `site##+js(set-constant, adblockDetected, false)`. adblock-rust picks the scriptlets for a page and fills in their arguments, but the functions themselves come from uBlock Origin (GPLv3), which publishes them as JavaScript modules.

## Decision

- **Opt-in:** Settings → Protection → "Anti-adblock fixes", off by default, macOS only for now.
- **Not bundled, pinned.** When switched on:
  - the app downloads the 35 source files it needs from uBlock Origin's repository at a fixed release tag (1.78.2);
  - each file is checked against a SHA-256 built into the app (per file, because GitHub's generated tarballs aren't guaranteed to stay byte-identical);
  - nothing else and nothing newer is accepted until an app update changes the pins;
  - GPLv3 code is therefore downloaded at run time, like the filter lists, not shipped in the app.
- **Converted in a sandbox.** Deno (the app's managed JavaScript runtime) runs the app's own converter with `--no-remote --no-prompt --no-config --no-lock --no-npm` and read access to that one folder only. That means no network, no writes and no environment. The output (adblock-rust resources) is checked (complete, unique names) and cached; the downloaded sources are deleted.
- **Only untrusted scriptlets run.** uBlock Origin's `trusted-*` scriptlets, which can set arbitrary values or rewrite responses, need a trust level that no list in this app has. adblock-rust refuses them, and a test checks that.
- **Injection (macOS):** before each navigation, the page's scriptlets go into the tab's user scripts at document start, in the top frame only.
  - A tab's user scripts can only be replaced all together, so the app reads them, drops its previous scriptlet script (found by a marker comment) and adds back the rest (Tauri's own scripts and the media detector), then the new one.
  - A new tab's first page starts loading before that can happen, so its scriptlets go into the webview when it is created, under the same marker.
  - The scriptlets run inside a function that defines the `scriptletGlobals` object they expect. Without it they fail silently; this was found in testing. Their helper functions don't become page globals.
  - Pages on "Allow ads on", or with ads off, get none.

## Consequences

- ➕ Anti-adblock walls and similar breakage handled by the lists' own fixes, with no code from the lists themselves (only named, pinned scriptlets with arguments).
- ➕ Tested:
  - unit tests: pinned files, the trust rule, rules for IP-address hosts, the wrapper;
  - the full pipeline for real (`cargo test -- --ignored real_scriptlets`): 35 files verified, 132 resources;
  - the real script checked in headless Chrome;
  - a real-app run on macOS: a page's head script saw the scriptlet's value on a new tab's first page and on the next page in the same tab, and stopped seeing it when switched off, while the media detector kept working.
- ➖ Needs Deno once (Settings → Tools).
- ➖ The pinned uBlock Origin version ages until an app update moves the pins, so new scriptlets added upstream aren't available until then.
- ➖ macOS only. Windows (WebView2 `AddScriptToExecuteOnDocumentCreatedAsync`) and Linux (WebKitGTK user scripts) need the same swap and can't be built here.

## Update (2026-12-30): Windows and Linux

Built on both, compiled and unit-tested in CI, not yet checked by hand:

- **Linux (WebKitGTK):** WebKitGTK accepts the same content-blocker JSON as WebKit on macOS. The lists are compiled into its `WebKitUserContentFilterStore` (stored on disk, looked up on later starts) and added to each tab's user content manager, through the C API because the Rust bindings leave these functions out. Scriptlets are a user script (top frame, document start), removed and added before each page.
- **Windows (WebView2):** there are no content blockers, but every request can be seen: a `WebResourceRequested` hook (frames and workers too, where the runtime supports it) checks the full address, the tab's page and the request type with the ad engine and answers 403. Unlike WebKit, these blocks are counted. Scriptlets are added with `AddScriptToExecuteOnDocumentCreated` and removed by id; WebView2 runs them in every frame, so they check for the top frame.
- On both, scripts can only be added to a view that exists, so a new tab whose first page has scriptlets starts blank, gets them, then loads the page.

