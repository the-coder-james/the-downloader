# Architecture

## Overview

```mermaid
flowchart LR
  subgraph App["The Downloader (one Tauri v2 process)"]
    direction TB
    UI["Main window<br/>React UI (local, trusted)"]
    Core["Rust core<br/>commands · jobs · settings"]
    Blocker["Blocker<br/>adblock-rust engines<br/>(ads, malware)"]
    Proxy["Local proxy<br/>127.0.0.1:random<br/>CONNECT, no TLS decryption"]
    BW["Browser tabs<br/>child webviews of the main window<br/>remote pages (untrusted)<br/>+ injected detector.js"]
  end
  YTDLP["yt-dlp<br/>(child process)"]
  FF["ffmpeg"]
  Web(("Websites / CDNs"))
  Lists(("Filter list CDNs"))

  UI -- "invoke (all app commands)" --> Core
  Core -- "events: job-updated, media-detected…" --> UI
  BW -- "invoke: report_media, page_config ONLY" --> Core
  Core -- "open / navigate / eval" --> BW
  BW -- "all traffic" --> Proxy
  Proxy -- "check host" --> Blocker
  Proxy -- "tunnel if allowed" --> Web
  Core -- "spawn, read progress" --> YTDLP
  YTDLP --> FF
  YTDLP --> Web
  Blocker -- "update every 4 days" --> Lists
```

The app is one Tauri process. The main window holds the UI webview and, in the default "embedded" mode, one child webview per browser tab (ADR-0008); in "window" mode the browser is a second window. Plus a Rust core and child processes:

| Part | Where | Trust | Job |
|---|---|---|---|
| Main window | `src/` (React 19, TypeScript, zustand) | Trusted, local assets only | All UI: paste a link, browser controls, found media, downloads, settings |
| Rust core | `src-tauri/src/` | Trusted | Commands, state, yt-dlp jobs, settings, cookies |
| Browser tabs | `src-tauri/src/browser.rs` | **Untrusted** (any website) | Show websites, as `tab-N` child webviews over the Browser view's slot (or one `browser` webview in its own window); the detector script runs in every frame |
| Detector script | `src-tauri/src/detector.js` | Runs inside untrusted pages | Finds media, draws the "Download this video" button, applies cosmetic CSS |
| Local proxy | `src-tauri/src/proxy.rs` | Trusted | All browser traffic goes through it; refuses blocked hosts |
| Blocker | `src-tauri/src/blocker.rs` | Trusted | Two adblock-rust engines, list updates, counters |
| yt-dlp / ffmpeg | External binaries | Trusted tools, untrusted input | Probe (`-J`) and download |

## Main flows

### 1. Paste a link

```mermaid
sequenceDiagram
  actor U as User
  participant UI as Main window
  participant C as Rust core
  participant Y as yt-dlp
  U->>UI: paste URL, "Find video"
  UI->>C: probe({url})
  C->>Y: yt-dlp -J --no-playlist [cookies] -- URL
  Y-->>C: JSON (title, formats, has_drm…)
  C-->>UI: ProbeResult (DRM formats removed)
  U->>UI: pick quality / exact format, "Download"
  UI->>C: start_download({url, formatId | quality, referer})
  C-->>UI: JobInfo (queued)
  C->>Y: yt-dlp -f … --progress-template TDLP|… -- URL
  loop while running
    Y-->>C: TDLP|downloading|bytes|total|…
    C-->>UI: event job-updated (≤ 5/s)
  end
  Y-->>C: TDLPP|…|Merger, TDLFILE:/path
  C-->>UI: job-updated (done, filePath)
```

### 2. Click a video in the built-in browser

```mermaid
sequenceDiagram
  actor U as User
  participant P as Page (+ detector.js)
  participant C as Rust core
  participant UI as Main window
  participant Y as yt-dlp
  P->>P: player fetches master.m3u8 (fetch hook sees it)
  P->>C: report_media({kind: stream, url, mime})
  C->>C: validate, classify (hls), de-duplicate
  C-->>UI: media-detected
  U->>P: hover video, click "Download this video"
  P->>C: report_media({kind: picked, isBlob, candidates})
  C-->>UI: media-picked (candidates ranked, manifests first)
  UI->>C: probe(stream 1), probe(stream 2), probe(page URL) in parallel
  C->>Y: yt-dlp -J (x3, with --referer = frame URL)
  UI->>UI: show best answer (site extractor > stream > generic)
  U->>UI: Download
  Note over UI,Y: then as in flow 1
```

### 3. Blocking

```mermaid
sequenceDiagram
  participant W as Browser webview
  participant X as Local proxy
  participant B as Blocker
  participant S as Site
  W->>X: CONNECT ads.example:443
  X->>B: check("https://ads.example/")
  B-->>X: Ads
  X-->>W: 403 (connection refused, counted)
  W->>X: CONNECT cdn.site:443
  X->>B: check
  B-->>X: allow
  X->>S: TCP connect
  X-->>W: 200, then a blind encrypted tunnel
```

Navigation (`on_navigation`), pop-ups (`on_new_window`) and native downloads (`on_download`) are checked in Rust before they happen. See [05-protection.md](05-protection.md).

## Security model

The browser window loads hostile content, so the design limits what a page can reach:

1. **IPC allow-list.** `build.rs` declares an app ACL manifest that lists every command. Because one exists, Tauri refuses any command a capability does not grant. Checked in `tauri` 2.13.1, `webview/mod.rs`: when an app manifest exists, or the caller is remote, an unmatched ACL means rejection.
   - `capabilities/main.json` → the `main` **webview** (not the window, which also holds the tabs) gets the app commands plus `dialog:allow-open`, `log:default` and zoom.
   - `capabilities/browser.json` → webviews `tab-*` and `browser`, remote `https://*` and `http://*`, get **only** `report_media` and `page_config`. No events, no plugins, no file system.
   - Both commands also check the webview label in Rust (defence in depth).
2. **Everything from a page is data.** Reports are size-limited, URLs must parse as http(s), kinds are allow-listed, and the list is capped at 300 entries. A hostile page can at worst add junk entries to "Found media". Nothing is downloaded without a user click.
   - **Picks without a click are contained.** A page can send a "picked" report itself, which opens the pick dialog, and the dialog probes the addresses in it with yt-dlp. So:
     - the shortcut and the button react only to real input (`isTrusted`);
     - Rust accepts a pick only from the page on screen, at most one per tab every 2 s (`detect::PickLimiter`);
     - the app window comes forward only when the user is in that page's window;
     - at most 3 yt-dlp probes run at once (`ytdlp::MAX_PROBES`);
     - answers to an earlier pick's probes are dropped.
3. **No argument injection.** yt-dlp gets the URL after `--`; format ids must match `[A-Za-z0-9._-]{1,64}` or the preset is used; referer URLs are re-parsed. Names passed to N_m3u8DL-RE never start with `-` or `@`. yt-dlp's output lines that the app reads start with a random marker per run, and titles and paths are printed as JSON, so a title can't add lines of its own. A saved path is accepted only inside that run's download folder, and "Open" never touches a network share.
   - **yt-dlp below a minimum version is refused** (`tools::YTDLP_MIN`, now 2026.06.09 for CVE-2026-50023), whichever copy it is. Settings → Tools says why.
4. **No app origin for remote pages.** Navigations to `tauri.localhost`, `ipc.localhost`, `asset.localhost`, `file:` and other non-web schemes are refused.
5. **Separate profile.** The browser has its own data folder (and `profile_identifier` on macOS), so site cookies never mix with the app UI, and the proxy setting never touches the main window.
6. **Cookies stay local.** With "Built-in browser" sign-ins, cookies are written to a temporary `cookies.txt` (`0600` on Unix) for one yt-dlp run and deleted afterwards (`CookieFile` drop guard, also when writing fails). Files left by a crash or a quit during a download are removed at start-up and on quit.
   - **One site's cookies.** Only the cookies of the address's site and its referer's (registrable domain, from the public suffix list) are written for a run.
   - **Private files.** Settings (which can hold a proxy password), download history, bookmarks and history, and the companion token are written through `files::write_private`: a unique temporary file created `0600`, then renamed. Two saves can't mix, and an unreadable file is kept as `.bad` instead of being overwritten.
7. **Proxy bound to loopback.** `127.0.0.1` on a random port. It never decrypts TLS and installs no certificate. Pages can't use it to reach this computer or the local network: a name is resolved once, local addresses (loopback, private, link-local, CGNAT, IPv4-in-IPv6) are refused unless the user opened that host themselves (`proxy::LocalAccess`), and the connection goes to the address that was checked, so DNS rebinding gets nothing. Page reports can't name local addresses either, unless the page is local itself.
8. **Main window CSP.** `default-src 'self'`; images only from the app or `data:`/`blob:`; connections only to the IPC. Thumbnails are fetched by Rust through the app's own proxy (blocker, private DNS, local-network rule; images only, up to 2 MB) and handed over as `data:` (`thumbs.rs`), so the window loads nothing from the internet.
9. **Non-video downloads are refused** in the browser window (installers and archives are a classic malware route); media downloads are handed to yt-dlp instead.
10. **No file-system permissions for the UI.** The main window has no opener or file-system plugin permission. "Open" and "Show in folder" are Rust commands that take a job id and use the path the job recorded.
11. **Tools are verified before use.** Downloaded tools must match their published SHA-256, and archive entries are reduced to plain file names before writing (ADR-0007). yt-dlp's checksum list must also carry a valid signature from yt-dlp's release key, which the app carries (fingerprint `AC0CBBE6848D6A873464AF4E57CF65933B5A7581`).
12. **Iframes have no IPC.** Tauri gives IPC to the top frame only. A video saved or recorded from a cross-origin player is sent by its iframe through the top frame over a private `MessageChannel`, for the four transfer commands only (`blob_chunk`, `blob_done`, `mse_chunk`, `mse_end`); Rust checks each transfer's token, tab, order and size as before.

Residual risks are listed in [04-roadmap.md](04-roadmap.md#risks).

## Rust modules

| File | Responsibility |
|---|---|
| `lib.rs` | Builder, plugin setup, state, background tasks (filter load/update, status ticker), command registration |
| `commands.rs` | Every `#[tauri::command]`: input cleaning, which window may call what |
| `state.rs` | `AppState`: settings, jobs, download slots (`Slots`, a limiter whose size can change at run time), found media, blocker, proxy port, page info |
| `settings.rs` | `Settings` (camelCase JSON in the app config folder), `sanitize()` |
| `tools.rs` | Finding yt-dlp, ffmpeg and deno (custom path → app's copy → `PATH` → known folders), versions, child `PATH`, process groups and stopping a whole process tree |
| `ytdlp.rs` | Download options: file-name presets (`output_template`), `--download-sections`, H.264 preference/conversion, `--limit-rate`, `--proxy`. Probe (`-J --flat-playlist` → `ProbeResult`: formats, subtitles, audio languages, or a playlist's entries; DRM filtering), format selectors (with an audio language), download arguments, templates |
| `jobs.rs` | Job lifecycle, progress parsing (`TDLP|…`), cancel or stop-and-save (live), part 1/2 tracking, saving recordings, error capture, playlist batches and their folder names |
| `browser.rs` | Tabs and the browser window: webview builder (proxy, profile, init script, navigation/pop-up/download policies), tab state, placement over the UI slot, zoom, SPA navigation |
| `detect.rs` | `MediaReport` validation, `classify()` (hls/dash/mss/video/audio, segments skipped), ranking, "picked" payloads |
| `detector.js` | The injected script (see research doc) |
| `proxy.rs` | Minimal HTTP/CONNECT proxy using tokio |
| `blocker.rs` | Filter lists, two engines, host and URL checks, cosmetic CSS, counters, updates |
| `cookies.rs` | Netscape `cookies.txt` export from the browser webview, or `--cookies-from-browser` |
| `managed.rs` | Downloads, verifies (SHA-256), installs, updates and removes the app's own yt-dlp, ffmpeg/ffprobe, Deno and (on request) N_m3u8DL-RE (ADR-0007, ADR-0011) |
| `nre.rs` | The optional second engine (ADR-0011): manifest DRM check (DASH, Smooth, HLS key formats, first media playlists), command line without any decryption options, progress from its redrawn console line, result and error text |
| `history.rs` | Saves and loads the download list (`history.json`); marks interrupted jobs |
| `mserec.rs` | Recording from the player (ADR-0010): per-track parts from init segments, encryption refusal, limits, ffmpeg join and mux, closed-tab save, start-up cleanup of leftovers |
| `companion.rs` | Browser extension companion (ADR-0016): native-messaging framing, the connector mode of the binary, the loopback listener with its token, browser registrations |
| `safebrowsing.rs` | Optional Google Safe Browsing (ADR-0014): canonicalization and expressions, hash-prefix lookups, verdict cache, the key in the system's credential store |
| `scriptlets.rs` | Optional scriptlets (ADR-0015): pinned uBlock Origin sources, sandboxed Deno conversion, cache |
| `pagescript.rs` | Puts a page's scriptlets into its tab before it loads (macOS): user-script swap, first-page script, wrapper |
| `doh.rs` | Optional DNS-over-HTTPS for the proxy (ADR-0013): DNS message building and parsing, providers at fixed addresses, TTL cache |
| `cblock.rs` | Full-address ad blocking on macOS (ADR-0012): list conversion to WebKit content-blocker JSON, compile-or-reuse in `WKContentRuleListStore`, per-tab add/remove before each navigation |
| `blobsave.rs` | Whole-file blob transfers (ADR-0009): token per transfer, tab check, order and size limits, container sniffing, temporary file and final name, idle sweep |
| `places.rs` | Bookmarks and browsing history (`places.json`): visits, titles, filtered lists, address bar suggestions. Written by a background task a few seconds after a change, and on quit |
| `clipboard.rs` | Opt-in clipboard watcher: when the main window gets focus, reads the copied text once and offers it if it is a link to a known video site or a media file |
| `files.rs` | Writing the app's own files: atomic, private (`0600`), unique temporary names; keeps unreadable files as `.bad` |
| `errors.rs` | Maps yt-dlp error lines to plain advice, keeping the original text (always English; the UI translates it, ADR-0017) |
| `thumbs.rs` | Thumbnails for the main window, through the app's proxy, as `data:` URLs; small cache |
| `crashlog.rs` | Local crash reports: panic hook with backtrace, reports from the UI's error screen, redaction, keeps the newest 20 |
| `appupdate.rs` | The new-version notice (ADR-0018): reads where GitHub's `releases/latest` redirects, compares versions, keeps the result in memory; never downloads anything |

## Commands and events

| Command | Caller | Purpose |
|---|---|---|
| `get_settings`, `save_settings` | main | Read and write settings (also reconfigures the blocker) |
| `tool_status` | main | yt-dlp/ffmpeg/deno paths and versions |
| `probe` | main | `yt-dlp -J` on a URL with optional referer |
| `start_downloads` | main | Queue the videos chosen from a playlist (at most 500), optionally into a folder named after it |
| `stop_recording` | main | End a live recording and keep it |
| `start_download`, `retry_download`, `cancel_download`, `remove_job`, `list_jobs`, `clear_finished` | main | Job control (retry repeats the same format and referer) |
| `open_file`, `reveal_file` | main | Open a finished download, or show it in its folder. They take a job id, never a path |
| `install_tool`, `check_tool_updates`, `remove_tool` | main | Managed tools |
| `diagnostics`, `open_logs` | main | Support: redacted report, log folder |
| `set_ui_language` | main | The UI's resolved language ("en"/"ja"), for the pages Rust draws (ADR-0017) |
| `app_update_status`, `check_app_update`, `open_app_update` | main | The app's version and whether a newer one is published; check now; open its release page (the address is the one Rust built, ADR-0018) |
| `crash_reports`, `report_ui_crash`, `open_crash_folder` | main | Local crash reports: count, save one from the UI's error screen (message ≤ 2,000 and stack ≤ 20,000 characters), open the folder |
| `browser_state`, `browser_open`, `browser_navigate`, `browser_history`, `browser_reload`, `browser_close` | main | Drive the active tab (or the browser window) |
| `browser_new_tab`, `browser_select_tab`, `browser_close_tab` | main | Tabs (embedded mode) |
| `browser_set_layout` | main | Where the page slot is and whether the tab may show (UI → Rust, CSS px corrected for UI zoom) |
| `browser_zoom`, `browser_open_external` | main | Per-tab zoom; open the page in the system browser |
| `places_list`, `places_suggest` | main | Bookmarks and history (filtered by words), address bar suggestions |
| `bookmark_add`, `bookmark_remove`, `history_remove`, `history_clear` | main | Edit bookmarks and history |
| `list_detected`, `clear_detected` | main | Found media |
| `blocker_status`, `update_filter_lists` | main | Shield status, list refresh |
| `report_media` | **browser** | Detector reports: `stream`, `element`, `picked`, `drm`, `navigated` (pushState, same origin only) |
| `blob_save` | main | The user chose "Save it from the page": starts a transfer tied to the tab, adds the job, asks the page for the blob (ADR-0009) |
| `mse_record_start` | main | The user chose "Record from the player": starts a recording tied to the tab, adds the job, asks the page to record (ADR-0010) |
| `mse_chunk`, `mse_end` | **browser** | The page sends what the player appends (track, init or media, in headers), then ends: `ended`, `stopped` or `drm`. Useless without the recording's one-time token |
| `blob_chunk`, `blob_done` | **browser** | The page sends the blob as raw chunks (token and offset in headers), then says it is done. Useless without the transfer's one-time token |
| `page_config` | **browser** | Cosmetic CSS for the page, whether to show the button |

| Event (to `main` only) | Payload |
|---|---|
| `job-updated` | `JobInfo` |
| `media-detected` | `DetectedMedia` |
| `media-picked` | `PickedVideo` |
| `browser-state` | Mode, tabs (URL, title, loading, zoom), active tab |
| `places-changed` | none: the UI re-reads what it shows |
| `clipboard-link` | URL of a copied video link (only with the clipboard watcher on) |
| `navigation-blocked` | URL, reason: `malware`, `popup`, `download` or `scheme` |
| `blocker-status` | `BlockerStatus` (sent at most once a second, only on change) |
| `drm-detected` | page URL, key system |
| `tool-progress` | Tool install stage and bytes |
| `tool-updated` | Name and version after an automatic update |

## yt-dlp contract

The core never scrapes human-readable output. It asks yt-dlp for machine-readable lines:

```
--progress-template "download:TDLP|%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress.fragment_index)s|%(progress.fragment_count)s|%(info.format_id)s|%(info.ext)s"
--progress-template "postprocess:TDLPP|%(progress.status)s|%(progress.postprocessor)s"
--print "video:TDLTITLE:%(title)s"
--print "after_move:TDLFILE:%(filepath)s"
--print "video:TDLLIVE:%(is_live)s"      # True for a live stream (also when the probe could not tell)
--print "video:TDLDEST:%(filename)s"     # the output path; live recordings are kept from <path>.part
--ignore-config --no-update --newline --progress --no-simulate
```

Missing values print as `NA`; byte counts can be floats. Both cases are handled and unit-tested. Subtitle files report progress too: their `ext` (`vtt`, `srt`…) tells them apart, so they don't count as a download part.

Probes add `--flat-playlist --playlist-end 500`: a playlist or channel is listed in about a second instead of being resolved video by video. `--no-playlist` stays, so a `watch?v=…&list=…` link means that one video.

**Live recordings.** For live HLS, yt-dlp hands the download to ffmpeg, which writes MPEG-TS into `<path>.part` and reports no progress (the app shows the size of that file instead). "Stop and save" stops the process tree and copies the `.part` into the chosen container with `ffmpeg -c copy` (kept as `.ts` if that fails). Every child process runs in its own process group on Unix (`killpg`) or is stopped with `taskkill /T` on Windows, so stopping or quitting never leaves ffmpeg recording in the background. This was a real bug before: Cancel on a live stream killed yt-dlp but not its ffmpeg. The format was checked against yt-dlp 2026.03.17 with a progressive MP4 and a public HLS test stream. `--ignore-config` keeps a user's own yt-dlp config from breaking the parsing.

## Data on disk

| What | Where (macOS shown; Tauri picks the right folder per OS) |
|---|---|
| Settings | `~/Library/Application Support/dev.thedownloader.desktop/settings.json` (config dir) |
| Filter lists | `…/dev.thedownloader.desktop/filters/*.txt` (data dir) |
| Browser profile | `…/dev.thedownloader.desktop/browser-profile/` (Windows/Linux); a WebKit profile on macOS |
| Temporary cookies | `~/Library/Caches/dev.thedownloader.desktop/cookies/<uuid>.txt`, deleted after each run |
| App's own tools | `…/dev.thedownloader.desktop/bin/` (`yt-dlp`, `ffmpeg`, `ffprobe`, `deno`, `manifest.json`) |
| Download history | `…/dev.thedownloader.desktop/history.json` (last 500) |
| Bookmarks and browsing history | `…/dev.thedownloader.desktop/places.json` (up to 1,000 bookmarks and the last 2,000 pages) |
| Logs | `~/Library/Logs/dev.thedownloader.desktop/The Downloader.log` (2 MB, 3 kept) |
| Crash reports | `crashes/` in the log folder (Windows: `%LOCALAPPDATA%\dev.thedownloader.desktop\logs\crashes`; Linux: `~/.local/share/dev.thedownloader.desktop/logs/crashes`). Newest 20 kept; never sent |
| Downloads | The folder chosen in Settings (defaults to the OS Downloads folder) |



## Platform matrix

| | macOS | Windows | Linux |
|---|---|---|---|
| Webview | WKWebView (WebKit) | WebView2 (Chromium) | WebKitGTK 4.1 |
| Minimum | macOS 14 (for the per-webview proxy) | Windows 10/11 with WebView2 (preinstalled on 11) | webkit2gtk-4.1 (Ubuntu 22.04+, Fedora 36+) |
| Proxy mechanism | `WKWebsiteDataStore.proxyConfigurations` | `--proxy-server` browser argument (separate data folder) | `NetworkProxySettings` on the browser's own web context |
| Init script in iframes | Yes | Yes | Yes |
| Cookie export | `cookies()` | `cookies()` on a worker thread (main-thread call deadlocks) | `cookies()` |
| Packages | `.app`, `.dmg` | `.msi`, NSIS `.exe` | `.deb`, `.rpm`, AppImage |

## Known limits of the prototype

- Browser tabs use Tauri's `unstable` multi-webview API (ADR-0008). Checked on macOS only; Linux defaults to the separate window.
- Native webviews draw above the HTML UI: anything that must cover the page hides the tab first.
- HTTPS ad blocking works on host names only. Ads served from the site's own host (YouTube ads, for example) are not blocked. Cosmetic filtering hides many leftover ad boxes. Full-URL blocking is phase 4.
- The "Download this video" button misses `<video>` elements inside *closed* shadow roots and canvas-based players (open shadow roots are handled). "Get video from this page" and the "Found media" list still work there.
- Installing the tools needs internet on first run (no offline installer yet).
