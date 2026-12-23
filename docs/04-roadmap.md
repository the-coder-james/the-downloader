# Roadmap

Estimates assume one full-time developer. Each phase ends with something usable.

```mermaid
gantt
  dateFormat  YYYY-MM-DD
  axisFormat  %b
  section Done
  Phase 0 Research, docs, prototype      :done, p0, 2026-12-23, 1d
  section Next
  Phase 1 Ship-ready MVP                 :p1, 2027-01-04, 4w
  Phase 2 Browser experience             :p2, after p1, 3w
  Phase 3 Deeper detection               :p3, after p2, 4w
  Phase 4 Stronger protection            :p4, after p2, 4w
  Phase 5 Browser extension companion    :p5, after p3, 3w
  Phase 6 Polish and growth              :p6, after p5, 4w
```

## Phase 0: research and working prototype ✅ (this delivery)

- Research, architecture, tool choices, ADRs (this folder).
- Tauri v2 app with:
  - **Link mode**: paste a page or stream URL, see title, thumbnail, duration and formats, pick a preset or an exact format, download.
  - **Built-in browser**: separate window, media detector in every frame, a "Download this video" button on hover, a "Found media" list, back/forward/reload, address bar with search.
  - **Pick dialog**: probes the page, the embedded player and the detected streams in parallel; shows the best source.
  - **Downloads**: queue with a concurrency limit, live progress (bytes, speed, ETA, second-stream indicator, post-processing stage), cancel, retry, open, show in folder.
  - **Protection**: ad/tracker and malware/phishing blocking through a local proxy, cosmetic hiding, pop-up blocking, malware navigation blocking, non-video download blocking, per-site "allow ads".
  - **Settings**: folder, quality, file types, cookie source, protection, tool paths and versions, list updates.
- 22 automated tests; clippy and TypeScript clean; checked against real yt-dlp output and the real filter lists.

**Not yet verified by hand:** clicking through the app's windows (link download, browser detection, the pick dialog) on any OS. Only the parts were tested: unit and socket tests, yt-dlp's real output, app start-up, and blocking with the real lists. See the manual checklist in [06-development.md](06-development.md#manual-test-checklist).

## Phase 1: ship-ready MVP (≈ 4 weeks)

| Work | Done when |
|---|---|
| Manual test pass on macOS 14+, Windows 11, Ubuntu 24.04 using the checklist; fix what breaks | Checklist green on all three |
| **Managed tools**: download yt-dlp (standalone binary), ffmpeg and deno on first run, check SHA-256, store them in the app data folder; "Update yt-dlp" button and a weekly automatic `yt-dlp -U` | A fresh machine with no tools downloads a video within 2 minutes of first launch |
| Saved download history (SQLite via `rusqlite`, or JSON) with re-download | History survives a restart |
| Friendlier errors: map common yt-dlp errors (403, 404, geo-block, sign-in required, unsupported URL) to plain advice | Top 10 errors have specific messages |
| Logs: rotating log file, "Copy diagnostics" button (tool versions, OS, last error, no URLs unless the user agrees) | Support can reproduce from a report |
| Concurrency change without restart (resizable semaphore) | Setting applies immediately |
| CI: GitHub Actions with `tauri-action` building a universal macOS app, Windows MSI/NSIS, Linux AppImage/deb | Every tag produces installers |
| Code signing: Apple Developer ID + notarization; Windows Authenticode (Azure Trusted Signing or an OV certificate) | No Gatekeeper/SmartScreen block on install |
| Accessibility pass (keyboard-only use, screen reader labels, contrast) | No blocking issue in an audit |

## Phase 2: browser experience (≈ 3 weeks)

- **Embed the browser in the main window** using the multi-webview API (`tauri` `unstable` feature, `Window::add_child`), positioned from a placeholder element and resized with it. Keep the separate window as a fallback on platforms where it misbehaves.
- **Tabs** (several child webviews sharing the browser profile).
- Better button placement: follow open shadow roots; position over iframes from the top frame; a keyboard shortcut to pick the largest playing video.
- SPA awareness: watch `history.pushState` so page grouping and cosmetic CSS follow in-app navigation.
- Bookmarks and history for the built-in browser; "Open current page in the system browser".
- Clipboard watcher (opt-in): offer to download a copied video link.

## Phase 3: deeper detection (≈ 4 weeks)

| Case | Approach |
|---|---|
| `Blob` objects that hold a whole file | Read the blob in the page (`blob.stream()`) and send it in chunks over a dedicated, size-limited IPC channel to a file |
| Segments that never appear as media URLs (WebSocket, custom fetch wrappers) | **MSE recording**: wrap `SourceBuffer.appendBuffer` and copy the appended bytes per track to disk, then mux with ffmpeg. Disabled automatically when the media element has `MediaKeys` (EME): encrypted data is never recorded |
| Manifests yt-dlp refuses | Optional N_m3u8DL-RE engine, with only non-DRM features enabled |
| Subtitles and audio languages | Show `subtitles` / `automatic_captions` and audio tracks from the probe; `--sub-langs`, `--embed-subs` |
| Live streams | Record button, elapsed time, stop; `--live-from-start` where supported |
| Playlists and channels | Show the entries, select several, queue them |

## Phase 4: stronger protection (≈ 4 weeks, can run alongside phase 3)

| Platform | Full-URL blocking |
|---|---|
| Windows (WebView2) | `ICoreWebView2::AddWebResourceRequestedFilter` + `WebResourceRequested` through `with_webview`, checking each full URL with adblock-rust |
| macOS (WebKit) | Compile the lists to Safari content-blocker JSON (`adblock` crate `content-blocking` feature) and load them with `WKContentRuleListStore` (respecting WebKit's rule limits) |
| Linux (WebKitGTK) | Same JSON through `WebKitUserContentFilterStore` |

Also: uBlock-style scriptlets (`injected_script` from adblock-rust, with the uBO resources file) behind a setting; a proper "Dangerous site blocked" page instead of a notice; list choice in Settings (regional lists, uBlock filters, HaGeZi Pro); optional DNS-over-HTTPS for the browser; an optional, opt-in Safe Browsing lookup (documented privacy trade-off).

## Phase 5: browser extension companion (≈ 3 weeks)

- A Manifest V3 extension (Chrome, Edge, Brave, Firefox) that reuses the detector logic, plus `webRequest` (Firefox) and `declarativeNetRequest` / `devtools.network` (Chromium) to see media requests in the user's real browser.
- Native messaging host (installed by the app) to send "download this" with the page URL, stream URL, referer and, if the user allows it, cookies for that site.
- Lets people use their existing sessions and browser without switching to the built-in one.

## Phase 6: polish and growth (≈ 4 weeks)

- Auto-update with `tauri-plugin-updater` (signed updates).
- Localisation (i18n) and right-to-left layout.
- Post-processing presets: trim, convert, extract audio, H.264 for old devices, file name templates.
- Scheduled downloads, bandwidth limit (`--limit-rate`), proxy setting for downloads.
- Optional, opt-in crash reports (no URLs).

## Risks

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Sites change and yt-dlp breaks | High, ongoing | Downloads fail | Managed auto-update (phase 1); page and stream fallbacks; clear error advice |
| WebView differences across OSes (proxy, init scripts, cookies) | Medium | A feature fails on one OS | Manual checklist per OS; CI smoke tests; per-OS fallbacks |
| Host-only blocking misses first-party ads | Certain | Some ads remain | Cosmetic filtering now; full-URL blocking in phase 4 |
| Hostile pages spamming `report_media` | Low | Junk in "Found media" | Validation, caps, de-duplication; rate limit in phase 1 |
| Legal complaints (copyright, ToS) | Medium | Store removal, takedowns | No DRM circumvention; clear user responsibility notice; no built-in site "presets" that target paid platforms |
| Code-signing and notarization delays | Medium | Release slips | Start the certificate process at the beginning of phase 1 |
| `macos-proxy` needs macOS 14 | Certain | No support for older Macs | Documented minimum; possible fallback without blocking on macOS 13 |
| Filter list licences (Peter Lowe's terms, GPL lists) | Medium for commercial builds | Must change lists | Make lists configurable; review licences before a paid release |

## Open questions for the owner

1. **Name**: the brief says "the-downloadeder"; the folder and prototype use "The Downloader" (`dev.thedownloader.desktop`). Pick one before signing certificates are requested, because the bundle id is hard to change later.
2. **Distribution**: direct download only, or also stores (Mac App Store, Microsoft Store)? Stores restrict downloader apps and the bundled tools.
3. **Licence** for the app's own code (MIT, GPL…)? This affects which ffmpeg build and filter lists can be bundled.
4. **Bundling**: ship yt-dlp/ffmpeg/deno inside the installer (larger, works offline) or fetch them on first run (smaller, always current)? The roadmap assumes first-run fetch.
