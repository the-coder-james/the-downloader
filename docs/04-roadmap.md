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

**Verified since:** the app's flows have been checked in the real app on macOS with scripted scenarios (`TDL_DEV_SCENARIO`, see [06-development.md](06-development.md)), and CI builds and tests it on macOS, Windows and Linux. Still to do: clicking through the app by hand on Windows and Linux, using the [manual checklist](06-development.md#manual-test-checklist).

## Phase 1: ship-ready MVP (≈ 4 weeks), in progress

Status as of 2026-12-23, on branch `phase-1`:

| Work | Status | Done when |
|---|---|---|
| **Managed tools**: download yt-dlp, ffmpeg (+ ffprobe) and Deno from their official releases, check each SHA-256 against the published checksum, install into `<app data>/bin`; first-run "Get the tools" card; Install / Update / Remove in Settings; weekly automatic yt-dlp update | ✅ Built. Real download, verify, extract and run tested on macOS arm64 (`cargo test -- --ignored real_tool_downloads`) | A fresh machine with no tools downloads a video within 2 minutes of first launch |
| Saved download history (JSON, 500 entries) with exact retry (same format and referer) and Remove | ✅ Built | History survives a restart |
| Friendlier errors: 16 yt-dlp error families mapped to advice; the original text stays under "What yt-dlp said" | ✅ Built | Top 10 errors have specific messages |
| Logs (rotating, 3 × 2 MB) and "Copy diagnostics" (versions, settings, recent errors with URLs and paths removed); "Open log folder" | ✅ Built | Support can reproduce from a report |
| Concurrency change without restart (resizable slot limiter) | ✅ Built and tested | Setting applies immediately |
| CI: checks on macOS, Windows and Ubuntu; installers on version tags (`tauri-action` v1, universal macOS, Windows MSI/NSIS, Linux AppImage/deb/rpm) | ✅ Workflows written, **not yet run** (no GitHub remote) | Every tag produces installers |
| Bug fix: "Open" and "Show in folder" were refused by the opener plugin's path scope; now done in Rust from the job's own file path | ✅ Fixed | |
| Manual test pass on macOS 14+, Windows 11, Ubuntu 24.04 using the checklist; fix what breaks | ⏳ To do: needs someone clicking through the app | Checklist green on all three |
| Code signing: Apple Developer ID + notarization (workflow ready for the secrets); Windows Authenticode (Azure Trusted Signing or an OV certificate) | ⏳ Waiting for certificates | No Gatekeeper/SmartScreen block on install |
| Accessibility pass (keyboard-only use, screen reader labels, contrast) | ✅ Automated part done: 10 issues fixed (sidebar names at narrow widths, light-theme contrast, heading order, radio-group keyboard pattern, dialog focus trap and return, toast timing and announcements, zoom, Alt+Shift+D to pick a video). `npm run a11y` (axe + keyboard checks) is clean and runs in CI. ⏳ Still to do: a real screen-reader pass (VoiceOver, NVDA, Orca) and Windows forced-colors | No blocking issue in an audit |

## Phase 2: browser experience (≈ 3 weeks), in progress

Status as of 2026-12-24, on branch `phase-2`:

| Work | Status |
|---|---|
| **Browser inside the main window**: tabs as child webviews placed over a slot in the Browser view, found-media side panel next to the page; the separate window stays as a setting (default on Linux) (ADR-0008) | ✅ Built. Checked on macOS with a scripted scenario in the real app (`TDL_DEV_SCENARIO=tabs`) |
| **Tabs**: new (Ctrl/Cmd+T or +), close (×, Delete, Ctrl/Cmd+W), switch (click, arrow keys); pop-ups open as new tabs when pop-ups are allowed; up to 12 | ✅ Built |
| Address bar focus (Ctrl/Cmd+L), zoom per tab (−, %, +), "Open in your web browser" | ✅ Built |
| Shadow DOM: the button and Alt+Shift+D find videos inside open shadow roots | ✅ Built, tested in headless Chrome (`npm run test:detector`) |
| SPA awareness: `history.pushState` updates the tab, groups found media under the new URL, and refreshes cosmetic CSS | ✅ Built, tested |
| Never ad-block a site open in any tab (not only the active one) | ✅ Built, tested |
| UI errors go to the log file | ✅ Built |
| **Bookmarks and history**: star in the address bar (Ctrl/Cmd+D), address bar suggestions from both, Bookmarks and History in the side panel (search, remove, clear), quick links on the start screen; history can be switched off | ✅ Built. Checked in the real app with a scripted scenario (`TDL_DEV_SCENARIO=places`) |
| **Clipboard watcher** (opt-in, off by default): when you switch to the app, a copied link to a video site or a media file is offered as "Download it". Read in Rust only on focus; the UI has no clipboard access | ✅ Built, link matching unit-tested. Not yet tried in the real app |
| Manual check on Windows and Linux (child webviews, placement, HiDPI) | ⏳ To do |

## Phase 3: deeper detection (≈ 4 weeks), built

Status as of 2026-12-24, on branch `phase-3`:

| Case | Approach | Status |
|---|---|---|
| `Blob` objects that hold a whole file | Read the blob in the page (`blob.stream()`) and send it in chunks over a dedicated, size-limited IPC channel to a file | ✅ Built (ADR-0009): "Save it from the page" in the pick dialog; one-time token per transfer, sent only to frames of the blob's origin; raw chunks checked for order, size and a media container. Unit tests, headless-Chrome tests, real-app check. Fixed on the way: pages on a non-default port (`http://host:8080/`) had no detection at all, because the remote-IPC patterns `http://*`/`https://*` only match default ports; `:*` patterns were added |
| Segments that never appear as media URLs (WebSocket, custom fetch wrappers) | **MSE recording**: wrap `SourceBuffer.appendBuffer` and copy the appended bytes per track to disk, then mux with ffmpeg. Disabled automatically when the media element has `MediaKeys` (EME): encrypted data is never recorded | ✅ Built (ADR-0010): "Record from the player" in the pick dialog; init segments kept so recording can start mid-stream; quality switches become parts joined by ffmpeg; EME refused in the page and encrypted init segments refused in Rust. Real-app check on macOS (WebKit, `ManagedMediaSource`/`MediaSource`): H.264 + AAC tracks recorded to a complete 6 s MP4 |
| Manifests yt-dlp refuses | Optional N_m3u8DL-RE engine, with only non-DRM features enabled | ✅ Built (ADR-0011): "Try the other engine" where yt-dlp fails on a stream address; installed on request from GitHub with its published digest; no decryption options ever passed, and protected manifests refused by the app before it runs. Real install test, and a real-app run with local clear and FairPlay-marked HLS streams. Found on the way: version 0.6.0 crashes after downloading if `TERM=dumb` or `COLUMNS` is set |
| Subtitles and audio languages | Show `subtitles` / `automatic_captions` and audio tracks from the probe; `--sub-langs`, `--embed-subs` | ✅ Built: subtitle chips (normal first, automatic captions from a list), embedded or .srt (setting), audio language select (`ba[language=…]` with a fallback). Arguments checked against yt-dlp 2026.03.17 on a public HLS stream |
| Live streams | Record button, elapsed time, stop; `--live-from-start` where supported | ✅ Built: "Recording live" with time and size, "Stop and save" (stop the process tree, remux the MPEG-TS part). Checked in the real app on macOS (`TDL_DEV_SCENARIO=live`): recognised as live, size rising, saved a playable 17 s MP4, nothing left running. Fixed on the way: Cancel left ffmpeg recording; a bare `.m3u8` link gave a hidden file name (".m3u8 …"). "Record from the beginning of the stream" for YouTube, Twitch and TVer lives (`--live-from-start`); Stop and save then joins the separate video and audio parts yt-dlp leaves (`.f<id>.<ext>.part`) and removes its temporary files (unit-tested with real fMP4 parts). Not yet tried on a real live stream |
| Playlists and channels | Show the entries, select several, queue them | ✅ Built: flat listing (first 500), checkboxes, one quality for all, optional folder named after the playlist, one batch command |

## Phase 4: stronger protection (≈ 4 weeks), in progress

Status as of 2026-12-24, on branch `phase-4`:

| Work | Status |
|---|---|
| Full-URL blocking on macOS: ad lists converted to WebKit content-blocker JSON, compiled once and kept by WebKit, added to every tab; none on "Allow ads on" sites (ADR-0012) | ✅ Built. Real-app check: a first-party ad path blocked (never requested), lifted by "Allow ads on"; compiled lists reused on the next start |
| "Dangerous site blocked" page in the tab instead of only a notice | ✅ Built. Real-app check with a URLhaus domain; Back returns |
| List choice in Settings: uBlock filters (+ Privacy, Cookie notices), HaGeZi Multi PRO, eight regional EasyLists | ✅ Built. Real-app check: switching two on downloads only those two and grows the rules; switching off restores them |
| Optional DNS-over-HTTPS for the browser: Cloudflare, Quad9 or Mullvad, reached at fixed addresses, no silent fallback (ADR-0013) | ✅ Built. Real lookups through Cloudflare and Quad9 (Mullvad unreachable from the test network); real-app check loading an HTTPS page |
| uBlock-style scriptlets, opt-in, macOS: uBlock Origin 1.78.2 sources pinned per file by SHA-256, converted by Deno in a read-only sandbox, injected at document start by swapping the tab's user scripts (ADR-0015) | ✅ Built. Real pipeline test (132 resources); real-app check: works on a new tab's first page and on later pages, off when switched off, detector unaffected. Found on the way: scriptlets need a `scriptletGlobals` wrapper or they fail silently |
| Optional Google Safe Browsing with the user's own key, kept in the system's credential store; v5 hash-prefix lookups, so addresses aren't sent (ADR-0014) | ✅ Built. Real checks: a made-up key is refused by Google and not saved, the key never reaches the logs, Keychain round trip. A real match needs a key (`TDL_SAFE_BROWSING_KEY`) |
| Scriptlets and full-URL blocking on Windows and Linux | ⏳ To do (needs those systems) |

Planned approach per platform:

| Platform | Full-URL blocking |
|---|---|
| Windows (WebView2) | `ICoreWebView2::AddWebResourceRequestedFilter` + `WebResourceRequested` through `with_webview`, checking each full URL with adblock-rust |
| macOS (WebKit) | Compile the lists to Safari content-blocker JSON (`adblock` crate `content-blocking` feature) and load them with `WKContentRuleListStore` (respecting WebKit's rule limits) |
| Linux (WebKitGTK) | Same JSON through `WebKitUserContentFilterStore` |

Also: uBlock-style scriptlets (`injected_script` from adblock-rust, with the uBO resources file) behind a setting; a proper "Dangerous site blocked" page instead of a notice; list choice in Settings (regional lists, uBlock filters, HaGeZi Pro); optional DNS-over-HTTPS for the browser; an optional, opt-in Safe Browsing lookup (documented privacy trade-off).

## Phase 5: browser extension companion (≈ 3 weeks), in progress

Status as of 2026-12-24, on branch `phase-5` (ADR-0016):

| Work | Status |
|---|---|
| Manifest V3 extension (Chromium and Firefox from the same files): per-tab stream detection with `webRequest`, popup, context menu, fixed extension ID | ✅ Built. Tested in real Chrome (`npm run test:extension`, also in CI) |
| Native messaging: the app's binary as the connector, loopback + token to the running app, which opens its pick dialog | ✅ Built. End-to-end on macOS: Chrome → connector → running app |
| Settings → Browser extension: connect / disconnect per browser, show the extension folder | ✅ Built (macOS/Linux folders; Windows registry via `reg.exe`, untested) |
| Store listings (Chrome Web Store, Firefox Add-ons, Edge Add-ons) | ⏳ To do (needs publisher accounts; add the store IDs to the registration) |
| Manual checks: Firefox, Edge, Brave; Windows and Linux | ⏳ To do |

Original plan:

- A Manifest V3 extension (Chrome, Edge, Brave, Firefox) that reuses the detector logic, plus `webRequest` (Firefox) and `declarativeNetRequest` / `devtools.network` (Chromium) to see media requests in the user's real browser.
- Native messaging host (installed by the app) to send "download this" with the page URL, stream URL, referer and, if the user allows it, cookies for that site.
- Lets people use their existing sessions and browser without switching to the built-in one.

## Phase 6: polish and growth (≈ 4 weeks), in progress

Status as of 2026-12-24, on branch `phase-6`:

| Work | Status |
|---|---|
| Download options in Settings: speed limit (`--limit-rate`), proxy for downloads (`--proxy`), file-name patterns (fixed presets, no folders) | ✅ Built. Checked with the real yt-dlp on a public stream (all four name patterns) |
| Per download ("More options"): keep only a part (`--download-sections`), "plays on" most devices (prefer H.264/AAC) or old devices (convert to H.264/AAC), start at a set time | ✅ Built. Real-app check: a scheduled, trimmed download ran on time (2 s kept of 1–3 s); a second one survived an app restart and started on time |
| Auto-update (signed) | ⏸ Deferred (decisions 2026-12-24 and 2026-12-30) until builds are code-signed. In its place: a notice when a new version is out (ADR-0018, see "Release preparation") |
| Localisation | ✅ English and Japanese (decision 2026-12-24, ADR-0017): the whole interface, error advice and other Rust messages shown in the UI, the warning page, the button on web pages and the browser extension. Setting: "Same as the system", English or Japanese. Checked by the compiler (every key has a Japanese text), `npm run test:i18n`, the accessibility audit on 8 Japanese screens, and a real-app run (interface, warning page and tab title in Japanese). The Japanese text needs a native speaker's review. Right-to-left waits for a right-to-left language |
| Crash reports | ✅ Built as local reports only (decision 2026-12-24: never sent). A Rust panic (with backtrace) or a UI error that breaks the window writes `crash-<time>-<kind>.txt` to the log folder's `crashes` subfolder, with web addresses and file paths removed (the app's own code locations kept); the newest 20 are kept. The UI shows "Something went wrong" with "Reload window"; Settings → Help shows the count and "Open crash folder"; diagnostics list the count. Real-app check: a forced UI error saved a readable report |

Original plan:

- Auto-update with `tauri-plugin-updater` (signed updates).
- Localisation (i18n) and right-to-left layout.
- Post-processing presets: trim, convert, extract audio, H.264 for old devices, file name templates.
- Scheduled downloads, bandwidth limit (`--limit-rate`), proxy setting for downloads.
- Optional, opt-in crash reports (no URLs). Built as local-only reports instead.

## Pre-release review (2026-12-24)

A security audit and a QA review, with reports in `docs/reports-audits/` (not in git). Batch 1, on branch `review-fixes`:

| Finding | Status |
|---|---|
| SEC-01 (High): a page could open the pick dialog with no click, bring the app forward and start yt-dlp probes in a loop | ✅ Fixed: real input only, one pick per tab every 2 s from the page on screen, focus only when the user is in that window, at most 3 probes at once, stale probe answers dropped |
| CR-01/02 (High): N_m3u8DL-RE's progress bar crashed the download task (cut inside a 3-byte character); the job then stayed "Downloading" for good | ✅ Fixed, and a supervisor now marks any job whose task panics or ends early as failed (CR-16), so it can be retried or removed |
| SEC-04: yt-dlp used at any version; the Homebrew one here (2026.03.17) has CVE-2026-50023 | ✅ Fixed: yt-dlp below 2026.06.09 is refused with a message; Settings → Tools warns. Checked in the real app with both versions |
| SEC-07: titles could inject lines into the parsing of yt-dlp's output | ✅ Fixed: random marker per run, JSON values, saved paths checked; "Open" refuses network shares. Checked with a real download |
| SEC-09: private files written with default permissions | ✅ Fixed: settings, history, bookmarks and the companion token are written `0600`, atomically |
| SEC-11: a page title starting with `-` or `@` reached N_m3u8DL-RE | ✅ Fixed: stripped from names |
| CR-03: changing the browser mode in a save hid other changes (scriptlets, clipboard) | ✅ Fixed |
| CR-04: "Copy diagnostics" kept quoted paths (with the user name) | ✅ Fixed: one redactor for diagnostics and crash reports |
| CR-05/06: concurrent saves could write an older download list last, or corrupt places.json and lose bookmarks | ✅ Fixed: snapshots under a lock, unique temporary files, unreadable files kept as `.bad`, the history cap keeps scheduled downloads |
| CR-07/08/09/14/24: the UI could overwrite newer job states (stuck "queued"/"receiving"), Clear finished undid updates, start-up lost events, one failed call lost all start-up data | ✅ Fixed: job revisions, merge at start-up, `allSettled` |
| CR-10: a download scheduled for the past or more than 30 days ahead started at once | ✅ Fixed: refused with a message, in the UI and in Rust |
| CR-29: cookie files survived a quit or crash | ✅ Fixed: swept at start-up and on quit |
| Found while checking: a trimmed download came out empty (262 bytes) yet showed "done" | ✅ The cause was the test server, which can't send part of a file (no Range requests), not keyframes: with a server that can, the fast cut keeps the part. A trimmed file that comes out empty is now an error saying so, and "Cut exactly" (`--force-keyframes-at-cuts`, re-encodes around the cuts) is offered for precise cuts |
| Batch 2: UI tests | ✅ Vitest 5.1 with jsdom and Testing Library (dev dependencies only, `npm audit` clean), 43 tests (QA plan T-20 to T-26), in CI. Rust: T-01 to T-04, T-07, T-08, T-09 (in part), T-12. Fixed on the way: "Clear finished" now clears only what was finished at the click (CR-08), `parseTime` refuses minutes or seconds over 59 (CR-22), lookups of Object's own names in translations (CR-21) |
| Rust tests still open from the QA plan | ⏳ T-05/T-06 (history load), T-10/T-11 (the job state machine, needs a small extraction), T-13 (download slots), T-15 (tabs) |
| SEC-02: pages could reach this computer and the local network through the proxy (DNS rebinding) | ✅ Fixed: names are resolved once and local addresses refused unless the user opened that host (typed, bookmark, home page); page reports can't point yt-dlp at local addresses from a non-local page |
| SEC-03: yt-dlp updates trusted a checksum list from the same release | ✅ Fixed: the list must carry a valid signature from yt-dlp's key (fingerprint `AC0CBBE6848D6A873464AF4E57CF65933B5A7581`, kept in the app); checked against the live release |
| SEC-06: every yt-dlp run got every site's cookies from the built-in browser | ✅ Fixed: only the cookies of the address's and the referer's sites (registrable domain) |
| SEC-12: CI actions on tags, broad release permissions, signing secrets visible to later steps, no audit | ✅ Fixed: actions pinned to commits, `persist-credentials: false`, read-only by default, secrets only in the signing step, `npm audit` and `cargo audit` in CI |
| SEC-16: saving or recording from a cross-origin player could not work in the app (iframes have no IPC) | ✅ Fixed: the iframe relays its save and record calls through the top frame (only those four commands; Rust checks each). Real-app check: a blob from a player on another origin was saved, all 95,702 bytes |
| The remaining Lows (SEC-05, SEC-08, SEC-10, SEC-13, SEC-15, SEC-17) | ⏳ Later |
| First CI run (2026-12-30): `cargo audit` found RUSTSEC-2026-0724, -0740 and -0741 (D-Bus messages that cut a program off or use up memory) in Linux-only `zbus`/`zvariant`; three tests failed on Windows only | ✅ Fixed: `zbus` 5.19.2 and `zvariant` 5.15.2; `keyring` 3 (whose Linux store needed `zbus` 4, with no fix) replaced by `keyring-core` and the per-system stores; the tests use paths and file names that hold on Windows, and `.gitattributes` keeps the signed test files byte-exact. The "unmaintained" notices (SEC-14) remain as warnings |

## Hardening (2026-12-30, branch `hardening`)

The rest of the review, and small improvements:

| Item | Status |
|---|---|
| Downloads start in the order they were asked for; a cancelled wait keeps no slot (CR-13); the weekly yt-dlp update holds new downloads while it replaces the file (CR-27) | ✅ Slots rebuilt as a fair queue, tested |
| One panic no longer breaks every later command through a poisoned lock (CR-17) | ✅ All locks recover |
| Receiving files from pages no longer blocks the UI's main thread (CR-15); duplicate history writes removed (CR-19); duplicated request code (CR-18) | ✅ |
| Cancel during the second engine's DRM check acts at once (CR-28); a tab closed while it opens leaves no stray view (CR-12) | ✅ |
| yt-dlp's output handling extracted and tested with scripted output (T-10); progress resumes after a step yt-dlp runs before downloading, and more steps have plain names (CR-11) | ✅ |
| Scheduled downloads count down (CR-23); the UI registers its listeners in one go (CR-25) | ✅ |
| Tests: history loading (T-05), tabs (T-15), download slots (T-13), a flaky process-tree test fixed | ✅ T-06 (forced save race) not done: the snapshot-under-lock design already rules out its race |
| T-11: a whole download with a fake yt-dlp (macOS and Linux): success with its file, a 403 turned into advice with the raw text kept, Cancel stopping the whole process tree | ✅ The process loop now runs behind a small `JobHost` interface (the app, or a test). A real download with the real yt-dlp was checked in the app afterwards |
| SEC-05: extension registrations never name a temporary place (AppImage mount, disk image, translocated app); registrations naming another copy are pointed at this one at start-up | ✅ |
| SEC-08: page reports limited per tab (burst, then a rate) | ✅ The app can't limit the size of one message Tauri reads before the app sees it: that needs Tauri |
| SEC-10: the second engine's DRM pre-check matches prefixed DASH markers, checks all variant playlists (up to 32, fails closed), and an encrypted result is detected from the MP4 structure and removed | ✅ |
| SEC-13: only the app's own warning page keeps the blocked address shown; every Windows device name is refused as a folder name | ✅ |
| SEC-15: thumbnails are fetched by Rust through the app's proxy and shown as `data:`; the window's policy no longer allows images from the internet | ✅ |
| SEC-17: the opener plugin's link script no longer runs in web tabs | ✅ |
| Element-hiding rules in embedded frames (through the top frame) | ✅ |
| Pop-ups allowed per site (Settings → Protection → "Allow pop-ups on") | ✅ |
| Full-address blocking and scriptlets on Windows and Linux | 🚧 Built, compiled and unit-tested in CI; needs a check by hand on those systems. Linux: the same content-blocker JSON as macOS, compiled into WebKitGTK's filter store and added per tab; scriptlets as a user script swapped before each page. Windows: a `WebResourceRequested` hook checks every request (address, page, type) with the ad engine and answers 403, and counts what it blocks; scriptlets added and removed by id (top frame only). On both, a new tab whose first page has scriptlets starts blank, gets them, then loads |

## Release preparation (2026-12-30, branch `release-prep`)

Decisions (2026-12-30): the name stays "The Downloader"; releases on GitHub only, no app stores; tools still downloaded on first run; a new-version notice now, signed auto-update later (ADR-0018).

| Work | Status |
|---|---|
| New-version notice: checks where GitHub's `releases/latest` redirects (no API limit) 20 s after start-up and daily; a notification once per version and Settings → App version ("Check now", "Open the release page"); setting to switch it off | ✅ Built. 4 Rust tests (one uses the network: no release published reads as nothing newer), 7 UI tests, accessibility audit (29 screens, English and Japanese) |
| Releases: the tag must match the version in all three files; `SHA256SUMS.txt` attached to the draft | ✅ Built; `actionlint` clean; the version check tried on matching, mismatched and `-rc` tags. Runs for real with the first tag |
| README: how to install, how to open an unsigned build the first time, how to check the checksums | ✅ |
| Code signing | ⏳ Owner's decision (Apple Developer Program; for Windows: SignPath's free signing for open-source projects, Azure Artifact Signing, or an OV certificate). Until then builds are unsigned and the README explains the first launch |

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

1. ✅ **Name: The Downloader** (decided 2026-12-30), bundle id `dev.thedownloader.desktop`, now fixed. Was: the brief said "the-downloadeder".
2. ✅ **Distribution: GitHub Releases only** (decided 2026-12-30), no app stores (ADR-0018). Was: direct download only, or also stores?
3. ✅ **Licence: MIT** (decided 2026-12-30). Was: licence for the app's own code (MIT, GPL…)? This affects which ffmpeg build and filter lists can be bundled.
4. ✅ **Bundling: download on first run** (decided 2026-12-30, ADR-0007), no offline installer. Was: ship yt-dlp/ffmpeg/deno inside the installer, or fetch them on first run?
