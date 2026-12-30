# ADR-0012: Full-address blocking with the web engine's content blocker

- Status: accepted for macOS (2026-12-24). Windows and Linux: planned, not built.

## Context

The local proxy sees only the host name of HTTPS requests, because it never decrypts traffic (ADR-0004). Host rules (`||ads.example^`) work there, but path rules don't. Path rules (`/js/flyad.js`, `||site.example/ads/*`, `$third-party` options) make up most of EasyList. On sites that serve ads from their own host, those ads got through.

Each web engine can apply rules to full addresses itself:
- WebKit has content blockers (`WKContentRuleListStore`), on macOS and in WebKitGTK;
- WebView2 can intercept every request (`WebResourceRequested`).

## Decision (macOS)

- **Convert:** each ad list in use is converted by adblock-rust (`content-blocking` feature) to WebKit's content-blocker JSON, network rules only:
  - kept: block, block-cookies and exceptions;
  - left out: element hiding, which stays with the injected cosmetic CSS (it follows single-page navigation and is chunked against bad selectors).
- **Cap:** WebKit allows 150,000 rules per list. Over that (HaGeZi Pro), all exceptions are kept and the last block rules dropped, so a list never blocks more than its exceptions allow.
- **Compile once:**
  - `WKContentRuleListStore` compiles each list and keeps it on disk, so later starts only look it up;
  - the identifier comes from the list's text, because the converter's output order varies between runs;
  - compiled lists of ours that are no longer used are removed.
- **Per tab:** every tab's `WKUserContentController` gets the lists when it opens, and again before each navigation. Sites on "Allow ads on", or all sites with ads switched off, get none.
- **Rebuilt when needed:** at start, after list updates, and when lists are switched on or off.
- **Unchanged:** malware and phishing stay in the proxy and the navigation check. WebKit doesn't report what it blocks, so the shield counter still counts only what the proxy blocked. Settings shows how many full-address rules are active.

Also in this phase:
- **"Dangerous site blocked" page:** a navigation to a listed malware or phishing site now shows a warning page in the tab instead of only a notification. It is a self-contained `data:` page with no network, no detector and no IPC, with the blocked address kept in the address bar and a Back button.
- **List choice:** Settings → Protection offers optional lists, off by default:
  - More: uBlock filters, uBlock Privacy, uBlock Cookie notices, HaGeZi Multi PRO;
  - Regional: EasyList Germany, Italy, Spanish, Dutch, Portuguese, Polish, China, Liste FR.

  Switching one on downloads only that list.

## Consequences

- ➕ Path and third-party rules now apply on macOS. Measured: the three default lists give 120,065 rules, converted in 1.6 s in a debug build (0.13 s in release) and compiled by WebKit in about 3 s the first time; after that they are reused at once.
- ➕ Tested:
  - unit tests: conversion (network rules only, exceptions after blocks), identifiers, the warning page (escaping, self-contained), list choice;
  - an ignored test converts the real lists within WebKit's limit;
  - real-app runs on macOS:
    - `/js/flyad.js` blocked on a local page while a normal script loaded, and the server never saw the request; "Allow ads on" lifted it;
    - a URLhaus domain showed the warning page, and Back returned;
    - switching two lists on grew the rules and downloaded only those two, and switching them off restored the count.
- ➖ The rules are applied per navigation, so changing "Allow ads on" takes effect on the next load (the UI reloads the page).
- ➖ Windows and Linux still block by host only. The planned approach is unchanged:
  - Windows: WebView2's `AddWebResourceRequestedFilter` + `WebResourceRequested`, checking each full URL with adblock-rust;
  - Linux: the same JSON through `WebKitUserContentFilterStore`.

  Neither can be built and tested on this Mac.
- ➖ Scriptlets (uBO `+js`) are not supported: WebKit content blockers can't run them.

## Update (2026-12-30): Windows and Linux

Built on both, compiled and unit-tested in CI, not yet checked by hand:

- **Linux (WebKitGTK):** WebKitGTK accepts the same content-blocker JSON as WebKit on macOS. The lists are compiled into its `WebKitUserContentFilterStore` (stored on disk, looked up on later starts) and added to each tab's user content manager, through the C API because the Rust bindings leave these functions out. Scriptlets are a user script (top frame, document start), removed and added before each page.
- **Windows (WebView2):** there are no content blockers, but every request can be seen: a `WebResourceRequested` hook (frames and workers too, where the runtime supports it) checks the full address, the tab's page and the request type with the ad engine and answers 403. Unlike WebKit, these blocks are counted. Scriptlets are added with `AddScriptToExecuteOnDocumentCreated` and removed by id; WebView2 runs them in every frame, so they check for the top frame.
- On both, scripts can only be added to a view that exists, so a new tab whose first page has scriptlets starts blank, gets them, then loads the page.

