# Development guide

## Prerequisites

| | macOS | Windows | Linux (Debian/Ubuntu) |
|---|---|---|---|
| Rust | [rustup](https://rustup.rs) stable (MSRV 1.85) | rustup + "Desktop development with C++" (MSVC) | rustup |
| Node | 24 via nvm (`nvm use` reads `.nvmrc`); ≥ 22.12 works | same (nvm-windows or fnm) | same |
| Webview | built in (macOS 14+) | WebView2 (built into Windows 11) | `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev` |
| Runtime tools | None needed: the app offers to download them on first run. Own installs also work (`brew install yt-dlp ffmpeg deno`) | same (`winget install yt-dlp.yt-dlp Gyan.FFmpeg DenoLand.Deno`) | same (`pipx install yt-dlp`, distro ffmpeg) |

Use rustup's toolchain. A Homebrew `rust` formula can shadow it on `PATH`, so put `~/.cargo/bin` first if `rustc --version` fails.

## Commands

```sh
nvm use                 # Node 24
npm install
npm run tauri dev       # run the app (Vite on :1420 + Rust, hot reload for the UI)
npm run dev             # UI only, in a normal browser, with sample data
npm run typecheck       # TypeScript
npm run build           # type-check + production UI build into dist/
npm test                # UI unit and component tests (Vitest, jsdom, a fake Rust side); npm run test:watch to keep it running
npm run test:rust       # cargo test
npm run a11y            # accessibility: axe-core on every screen + keyboard checks (needs Chrome/Edge; CHROME_PATH to override)
npm run test:detector   # the injected media detector, in headless Chrome against a local test site
npm run test:i18n       # translations: placeholders, unused keys, Rust messages still in the source, the extension's _locales
cd src-tauri && cargo clippy --all-targets -- -D warnings
cd src-tauri && cargo test -- --ignored real_tool_downloads --nocapture   # real tool downloads (network)
npm run tauri build     # installers for this OS, in src-tauri/target/release/bundle/
```

### UI preview without Tauri

`npm run dev` and open http://localhost:1420. With no Tauri backend, `src/dev/mock.ts` answers the commands with sample data. Jump to a screen with query parameters:

- `?probe=1`: link view with a result
- `?view=browser`: browser panel with found media
- `?view=browser&pick=1`: the "Download this video" dialog
- `?view=queue`: downloads in several states
- `?view=settings`
- `?setup=1`: first run, with yt-dlp and ffmpeg missing
- `?view=browser&empty=1`: Browser view with no tab open
- `?crash=1`: the error screen ("Something went wrong")
- `?view=settings&crashes=1`: Settings with two saved crash reports
- `?view=settings&oldytdlp=1`: Settings with a system yt-dlp too old to be used
- `&lang=ja` on any of these: the screen in Japanese

The mock is only imported when `import.meta.env.DEV` is true and Tauri is absent, so it never ships.

### Testing the real app without clicking (debug builds only)

```sh
TDL_DEV_OPEN="https://hlsjs.video-dev.org/demo/" npm run tauri dev                         # start on the Browser view with this page
TDL_DEV_OPEN="https://hlsjs.video-dev.org/demo/" TDL_DEV_SCENARIO=tabs npm run tauri dev   # scripted tab test (src/dev/scenario.ts)
TDL_DEV_OPEN="https://example.org/" TDL_DEV_SCENARIO=places npm run tauri dev                # history, bookmarks, suggestions
TDL_DEV_OPEN="https://demo.unified-streaming.com/k8s/live/stable/scte35.isml/.m3u8" \
  TDL_DEV_SCENARIO=live TDL_DEV_DIR=/tmp/tdl-live npm run tauri dev                         # record 15 s of a live stream, then "Stop and save"
TDL_DEV_OPEN="http://127.0.0.1:8765/" TDL_DEV_SCENARIO=blob TDL_DEV_DIR=/tmp/tdl-blob npm run tauri dev
  # with a local page that plays a video from a Blob and presses Alt+Shift+D itself: saves it from the page
TDL_DEV_OPEN="http://127.0.0.1:8766/" TDL_DEV_SCENARIO=mse TDL_DEV_DIR=/tmp/tdl-mse npm run tauri dev
  # with a local MediaSource player (separate fMP4 video and audio): records it until the player ends the stream
TDL_DEV_OPEN="http://127.0.0.1:8768/" TDL_DEV_SCENARIO=cblock npm run tauri dev
  # with a local page that loads /js/flyad.js and /js/normal.js and writes the result in its title (macOS)
TDL_DEV_OPEN="http://127.0.0.1:8768/" TDL_DEV_SCENARIO=danger TDL_DEV_ARG="http://<a domain on the URLhaus list>/" npm run tauri dev
TDL_DEV_OPEN="http://127.0.0.1:1/" TDL_DEV_SCENARIO=lists npm run tauri dev               # switch two optional lists on and off
TDL_DEV_OPEN="http://127.0.0.1:8768/" TDL_DEV_SCENARIO=lang TDL_DEV_ARG="http://<a domain on the URLhaus list>/" npm run tauri dev
  # switches to Japanese, checks the interface and the warning page's tab title, then sets the language back
TDL_DEV_OPEN="http://127.0.0.1:8765/clip.mp4" TDL_DEV_SCENARIO=download TDL_DEV_DIR=/tmp/tdl-dl npm run tauri dev
  # one plain download with yt-dlp, to the end (back up settings.json first)
TDL_DEV_OPEN="http://127.0.0.1:8765/" TDL_DEV_SCENARIO=thumbs npm run tauri dev
  # thumbnails through the proxy: an image on the opened host, a page (refused), a host not opened (refused)
TDL_DEV_OPEN="about:blank" TDL_DEV_SCENARIO=crash npm run tauri dev                         # the error screen; saves a real UI crash report
TDL_DEV_OPEN="about:blank" TDL_DEV_SCENARIO=update npm run tauri dev
  # the new-version notice: start-up status, the background check (20 s), "Check now" on Settings → App version
TDL_DEV_OPEN="http://127.0.0.1:8765/clip.mp4" TDL_DEV_SCENARIO=schedule TDL_DEV_DIR=/tmp/tdl-sched npm run tauri dev
  # schedules a trimmed download in 8 s and another in 75 s; restart the app to check the second still starts
  # (it leaves the download folder on TDL_DEV_DIR: back up settings.json first)
TDL_DEV_OPEN="https://example.com/" TDL_DEV_SCENARIO=doh npm run tauri dev                 # load a page with DNS-over-HTTPS (Cloudflare)
TDL_DEV_OPEN="http://127.0.0.1:8769/" TDL_DEV_SCENARIO=scriptlets \
  TDL_DEV_RULES='127.0.0.1##+js(set-constant, tdlFlag, true)' npm run tauri dev
  # with a local page whose head script writes "flag:<window.tdlFlag>" in its title (TDL_DEV_RULES: debug builds only)
TDL_DEV_OPEN="http://127.0.0.1:1/" TDL_DEV_SCENARIO=safebrowsing npm run tauri dev        # a made-up key is refused, nothing saved
TDL_DEV_OPEN="http://127.0.0.1:8767/" TDL_DEV_SCENARIO=nre TDL_DEV_DIR=/tmp/tdl-nre npm run tauri dev
  # with a local site holding clear/master.m3u8 and drm/master.m3u8 (a FairPlay key tag in its media playlist),
  # and N_m3u8DL-RE installed or on PATH: the clear one is saved with the other engine, the other refused
```

The app log then shows each scenario step, each layout change and where each tab was placed ("tab-1 shown at 224,110 612x606"). Expected: the tab hides when the dialog opens or another view is shown, and comes back afterwards. These hooks are ignored in release builds.

### Debugging

- The main window and the browser window both open Web Inspector in debug builds (right-click → Inspect).
- In the browser window's console, `window.__tdlInstalled === true` confirms the detector ran in that frame.
- Logs go to the terminal running `npm run tauri dev` and to the log file (Settings → Help → Open log folder).
- Settings and filter lists: see "Data on disk" in [02-architecture.md](02-architecture.md#data-on-disk).

## Project layout

```
.
├── docs/                    research, architecture, roadmap, ADRs
├── src/                     React UI
│   ├── App.tsx              layout and view switch
│   ├── store.ts             zustand store + Tauri event listeners
│   ├── lib/api.ts           typed command wrappers (mirror of Rust types)
│   ├── lib/format.ts        bytes, durations, format labels
│   ├── i18n/                t(), tx(), tr(); Japanese text in ja/ (ADR-0017)
│   ├── components/          Sidebar, ProbeCard, PickDialog, Toasts
│   ├── views/               DownloadView, BrowserView, QueueView, SettingsView
│   ├── dev/mock.ts          browser-only preview data
│   ├── test/                Vitest set-up and the fake Rust side for UI tests
│   └── styles.css           design tokens, dark + light
├── src-tauri/
│   ├── build.rs             app ACL manifest (every command listed)
│   ├── capabilities/        main.json (UI) and browser.json (remote pages)
│   ├── tauri.conf.json
│   └── src/                 Rust modules (see the architecture doc)
├── assets/app-icon.svg      source for `npx tauri icon`
└── .nvmrc
```

## Adding text to the interface

Write the English text in the code through `t()` from `src/i18n` (or `tx()` from `src/i18n/react` when it has an element inside), and add the same key with its Japanese text to the right file in `src/i18n/ja/`. `npm run typecheck` fails until you do. Use `{name}` placeholders rather than joining pieces, so Japanese can order them; `plural()` for counts.

A new message from the Rust side that people will see: add it to `src/i18n/backend.ts` (exact text, or a pattern when part of it varies). Extension text goes into both `extension/_locales/*/messages.json`.

The Japanese text was not written by a native speaker. Before a release, have one review `src/i18n/ja/`, `backend.ts`, the Japanese parts of `browser.rs` (warning page), `safebrowsing.rs` (`describe_ja`), `detector.js` (button) and `extension/_locales/ja`.

## Adding a command

1. Write it in `src-tauri/src/commands.rs` and register it in `lib.rs` (`generate_handler!`).
2. Add its name to `COMMANDS` in `build.rs`. **If you skip this, the call is rejected** (the app has an ACL manifest).
3. Grant `allow-<name-with-dashes>` in `capabilities/main.json`. Never add it to `browser.json` unless remote pages must call it; if they must, treat every argument as hostile.
4. Add a typed wrapper in `src/lib/api.ts`, and a case in `src/dev/mock.ts` if the preview needs it.

## Tests

| Area | Tests |
|---|---|
| Media detector (`scripts/detector.test.mjs`) | An embedded cross-origin frame gets the element-hiding rules for its own address, through the top frame. Like the app, only the top frame has IPC: saves and recordings from the cross-origin iframe arrive through the top frame, and frames that didn't make the video relay nothing. A shortcut faked by the page picks nothing. Manifests via fetch and XHR (by Content-Type), segments skipped, de-duplication, cross-origin iframe relay, cosmetic CSS, Alt+Shift+D in a shadow root, hover button, pushState navigation; a whole-file Blob in a cross-origin iframe: picked with its URL, sent in order with its size, only by the frame that made it, and the save request never reaches a frame of another origin; a real VP9 MediaSource in a cross-origin iframe: picked with its URL, recording sends the stored init segment first, then appends in order, ends at end of stream or on stop, an EME player is refused with no data, other origins never see the request |
| Browser extension (`scripts/extension.test.mjs`) | In real Chrome: fixed ID, per-tab detection (stream and file kept, segment skipped, new page resets), classification, native messaging to the app's binary in connector mode (registered in a throwaway profile). Needs `cargo build` first |
| UI, with Vitest (`src/**/*.test.ts(x)`) | Formatting helpers; languages, `t()`, plurals, `tx()` and Rust messages (also Object's own names); the store against a fake Rust side (`src/test/backend.ts`): toasts, caps, late or stale job updates, updates during start-up, one failed start-up call, listeners registered once, pop-up and copied-link actions, a late probe answer; Downloads (Clear finished and Retry racing with updates, status lines, buttons per job, a scheduled download counting down); thumbnails through Rust; job starts from the pick dialog and the other engine; the video card's checks and the request it sends; Settings (allow-list cleaning, language switch) |
| Translations (`scripts/i18n.test.mjs`) | Japanese texts keep the placeholders of their keys, nothing empty, no key unused or defined twice differently, every translated Rust message still in the Rust source, `tr()` on real advice and on unknown text, the extension's `_locales` match and are all used |
| UI accessibility (`scripts/a11y.mjs`) | axe-core on 28 screens (8 of them in Japanese, plus the error screen and a too-old yt-dlp) × dark/light × wide/narrow; keyboard checks for the radio groups, dialog focus, tab list, address suggestions (combobox), toasts and live regions |
| `detect.rs` | Page reports limited per tab. Local addresses only from local pages. URL/MIME classification, segment skipping, non-http rejection, de-duplication; picks limited to one per tab every 2 s |
| `jobs.rs` | Whole downloads with a fake yt-dlp script (Unix): finished with its file, a 403 with advice and the raw text, Cancel stopping the script's own children. yt-dlp output read line by line from scripted output: parts, subtitles, steps before and after the download, titles, live, paths, errors. Retry repeats every choice but the start time. Start times and trims that can't be honoured are refused (not ignored); only this run's marker counts in yt-dlp's output, JSON values, saved paths must be inside the download folder; job revisions go up and aren't read back. Progress line parsing (bytes, estimates, fragments, floats, `NA`), subtitle lines, playlist folder names, free file names; with ffmpeg installed, saving a cut-off MPEG-TS recording as MP4; on Unix, stopping a process also stops its children |
| `ytdlp.rs` | Exact cuts only with a part to keep.  Download options become arguments (and bad values never do), sections and name presets (no folders). Format selectors (also with an audio language), probe parsing, DRM filtering, subtitles and audio languages, flat playlists, `--` separator, invalid format ids and language codes, subtitle and subfolder arguments |
| `blocker.rs` | Ad/malware rules, page host exemption, allow-list, counters |
| `proxy.rs` | Authority parsing; real-socket CONNECT tunnel and 403 refusals; which addresses are local; a name resolving to this computer and a literal local address are refused until the user opens that host, and then only that host |
| `browser.rs` | Closing a tab activates its neighbour. Address bar input, app-origin detection, the "Dangerous site blocked" page (escaped, self-contained) |
| `mserec.rs` | Init segment and encryption detection (MP4 boxes, WebM ContentEncryption), tracks and parts, every refusal (other tab, wrong token, media before init, encrypted, not a stream, skipped track, too many tracks, oversize), discard and closed tabs, start-up cleanup touches only its own leftovers; with ffmpeg, a real H.264 + AAC recording with a quality switch becomes one MP4 with both parts |
| `nre.rs` | Encrypted results found from the MP4 structure, never from media data (real clear files in three layouts are kept); prefixed DASH protection. Progress parsing never cuts inside a character (every cut length of real output), page titles never become options. DRM detection in manifests (DASH, Smooth, HLS FairPlay/Widevine/PlayReady/SAMPLE-AES, AES-128 allowed), media playlists of a master, a command line with no decryption options, progress from redraws, error and crash text, free names |
| `companion.rs` | Registrations refuse temporary places and disk images; the path a registration names is read back. Framing and its size cap, requests, browser-launch detection, registrations name only our extension and leave others alone, listener + connector (token, mode 600, stale endpoint) |
| `safebrowsing.rs` | Expressions for Google's documented examples, canonicalization, response handling (canary, frame-only, unknown, other hashes), key shape; ignored: a made-up key refused, Keychain round trip, a real match with `TDL_SAFE_BROWSING_KEY` |
| `scriptlets.rs` | Pinned files, the trust rule (trusted scriptlets never injected), IP-address hosts; ignored: the real pipeline (download, verify, Deno) and dumping the real script |
| `pagescript.rs` | The wrapper (marker, `scriptletGlobals`) |
| `doh.rs` | DNS query bytes, answer parsing (compression, CNAMEs, NXDOMAIN, wrong id, truncation), literals, switching providers; `real_doh_lookups` (ignored) asks each provider |
| `cblock.rs` | Conversion keeps network rules only with exceptions after blocks, nothing to convert, identifiers follow the list text; `real_lists_convert` (ignored) converts the downloaded lists within WebKit's limit |
| `blobsave.rs` | Container sniffing (and refusing programs, HTML, zips), safe names, a complete transfer, every refusal (other tab, wrong token, out of order, over the announced size, oversize chunk, early finish, page error), cancel and idle sweep, nothing left on disk |
| `places.rs` | Saves from four threads at once keep every visit; an unreadable file is kept aside. Visit de-duplication and cap, late titles, bookmarks, word filtering, suggestion ranking, save and reload, unreadable file |
| `crashlog.rs` | Web addresses and paths removed from reports (also quoted paths with spaces, Windows and network paths) while the app's own code locations and Rust source files stay; only the newest 20 kept. The same redaction is used for "Copy diagnostics" |
| `settings.rs` | Pop-ups only from allowed sites (and their subdomains, not lookalikes). Bad values dropped; every change in one save is seen (browser mode, clipboard watcher, scriptlets) |
| `thumbs.rs` | Thumbnails only as images (not SVG), through the proxy; what the proxy refuses is refused |
| `files.rs` | Private (`0600`) atomic writes, eight writers at once leave one whole file and no temporary files, unreadable files kept as `.bad` |
| `history.rs` | Loading marks interrupted downloads and keeps future scheduled ones; unreadable files kept aside. The 500-entry cap never drops an unfinished (scheduled) download |
| `cookies.rs` | Only the sites of the address and referer get cookies (registrable domains, IP addresses exactly). Leftover cookie files are swept (only the app's own `<uuid>.txt`); the guard removes its file |
| `tools.rs` | Version lines of every tool; yt-dlp versions below the minimum are refused (nightlies too); unknown versions are not |
| `clipboard.rs` | Which copied texts are offered (video pages, media files) and which are not (home pages, other sites, text, other schemes) |
| `errors.rs` | Advice for 11 real yt-dlp error lines; unknown errors pass through |
| `state.rs` | Download slots: first come first served, a cancelled wait keeps nothing, an update hold. Slot limiter: raising and lowering the limit while jobs wait |
| `managed.rs` | yt-dlp's checksum list is accepted only with a valid signature from its key (a real release's files; one changed byte or a bad signature is refused); `real_ytdlp_release_is_signed` (ignored) checks the latest release.  N_m3u8DL-RE release pick (platform, digest, host), `.tar.gz` unpacking; `real_nre_install` (ignored) installs it for real. Checksum parsing, checksum location, asset table for every OS/CPU, zip and tar.xz extraction (incl. path traversal); `real_tool_downloads` (ignored) runs the live sources |

## CI and releases

- `.github/workflows/ci.yml`: on pushes to `main` and on pull requests, runs `npm run build`, `npm test`, `cargo clippy -D warnings` and `cargo test` on Ubuntu 24.04, macOS and Windows, plus `npm audit` and `cargo audit`, `npm run a11y`, `npm run test:i18n`, `npm run test:detector` and `npm run test:extension` on Ubuntu.
- Every action is pinned to a commit (the version is in a comment): update them deliberately. Checkouts keep no credentials, workflows are read-only unless a job needs more, and the Apple signing secrets reach only the step that signs.
- `.github/workflows/release.yml`: on a `v*` tag, checks that the tag is a plain version equal to the version fields, builds a universal macOS app, Windows MSI and NSIS installers, and Linux AppImage/deb/rpm (on Ubuntu 22.04 for older glibc), attaches them to a **draft** GitHub release, then adds `SHA256SUMS.txt`.

To release (GitHub Releases is the only channel, ADR-0018):

1. Bump `version` to the same `X.Y.Z` in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`. Run `cargo check` so `Cargo.lock` follows, and commit.
2. `git tag vX.Y.Z && git push origin vX.Y.Z`. Tags such as `v1.0.0-rc.1` are refused: the app never offers pre-releases.
3. Check the draft: every installer is there, plus `SHA256SUMS.txt`. Add notes on what changed, then publish it.
4. Within a day, running copies with "Tell me when a new version of The Downloader is out" switched on show a notification. Settings → App version → "Check now" shows it at once.

### Signing

- **macOS**: add the repository secrets `APPLE_CERTIFICATE` (base64 of the Developer ID Application `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID`. The workflow signs and notarizes when they exist, and builds unsigned otherwise.
- **Windows**: not wired yet. Options: Azure Trusted Signing (add `bundle.windows.signCommand` using `trusted-signing-cli`), or an OV/EV certificate (`bundle.windows.certificateThumbprint` on a runner holding the certificate). See the Tauri "Windows code signing" guide.

## Manual test checklist

Run on each OS before a release. Public test media: `https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8` (HLS) and `https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/360/Big_Buck_Bunny_360_10s_1MB.mp4` (MP4).

**First run and tools**
- [ ] With no yt-dlp/ffmpeg on the machine (or a fresh user account): the "Get the download tools" card shows → Download tools → progress for each → the card disappears → a link download works.
- [ ] Settings → Tools shows "Installed by the app" and versions; "Check for updates" says up to date; "Remove app copy" then "Install" works.
- [ ] Settings → Help → Copy diagnostics → paste: versions present, no URLs or paths. "Open log folder" opens it.
- [ ] Settings → App version shows the version; "Check now" says "You have the latest version." With a newer release published: a notification once, "Open the release page" opens it in the system browser, and it isn't shown again after a restart.
- [ ] Settings → Language → 日本語 → Save: the whole interface turns Japanese, with no English left on the main screens. A blocked site shows the Japanese warning page, and pages loaded afterwards show the Japanese "Download this video" button. "Same as the system" follows the OS's language order.
- [ ] Debug build with `TDL_DEV_OPEN=about:blank TDL_DEV_SCENARIO=crash`: "Something went wrong" shows, a `crash-…-ui.txt` appears in the crash folder with a readable stack, and Settings → Help counts it. Delete it afterwards.

**Link mode**
- [ ] Paste the MP4 URL → formats shown → Download → file in the folder, "Open" plays it.
- [ ] Paste the HLS URL → several qualities → 480p → progress shows percent and speed → done.
- [ ] Paste a YouTube or Vimeo page (with Deno installed) → title and thumbnail → "Audio only" gives an MP3.
- [ ] A video with subtitles → choose two languages → the file has two subtitle tracks (or two .srt files with "Save them as .srt files"). A video with several audio tracks → "Audio language" → that track plays.
- [ ] A playlist link → the list appears within seconds → untick some → "Download N videos" → they queue into a folder named after the playlist.
- [ ] A page that plays a video from a Blob (see the blob scenario's test page) → pick it → "Save it from the page" → the file appears as "<title> [blob].mp4" and plays.
- [ ] On a site whose stream can't be found (or with every source failing), "Record from the player" → play the video to the end → "<title> [recorded].mp4" with video and audio. On a DRM site (e.g. a paid streaming service), the option is not offered, or the recording ends at once with the DRM message.
- [ ] A YouTube or Twitch live → tick "Record from the beginning of the stream" → it catches up from the start → "Stop and save" gives one file with video and audio.
- [ ] A `.m3u8` link yt-dlp can't read → "Try the other engine" → "Install N_m3u8DL-RE" → "Download with N_m3u8DL-RE" → an MP4. A DRM-protected stream → refused with the DRM message.
- [ ] A live stream → "Recording live" with time and size rising → "Stop and save" → a playable file. Cancel on another live stream → no `ffmpeg` left running (Activity Monitor / Task Manager).
- [ ] A nonsense URL → readable error and "Open in the browser".
- [ ] Cancel a running download → status Cancelled; Retry restarts it with the same quality.
- [ ] Quit and reopen the app → finished downloads are still listed; one that was running shows "Stopped when the app closed" with Retry.
- [ ] A finished download → Open plays it; Show in folder selects it; the bin icon removes it from the list (the file stays).
- [ ] Change "Downloads at the same time" from 1 to 3 with jobs queued → waiting jobs start at once.

**Browser**
- [ ] Browser → "Open the home page" → the page appears inside the window, beside "Found media"; back/forward/reload work.
- [ ] Ctrl/Cmd+T opens a tab; clicking tabs and arrow keys switch; Delete or Ctrl/Cmd+W closes one; resizing the window keeps the page in its slot (also on a HiDPI screen and with the UI zoomed).
- [ ] Opening the pick dialog, or switching to another view, hides the page; returning shows it.
- [ ] Settings → Browser → "In a separate window" closes the tabs; pages then open in their own window.
- [ ] Visit a few pages → History lists them newest first; typing part of a title in the address bar suggests it (the page hides while the list is open); arrows and Enter open it.
- [ ] The star (or Ctrl/Cmd+D) bookmarks the page; it appears under Bookmarks and on the start screen; quit and reopen → still there.
- [ ] Settings → Browser → History off → new pages are not recorded; "Clear history…" → Clear empties the list, bookmarks stay.
- [ ] Settings → Downloads → "Copied links" on → copy a YouTube or Vimeo video link in another app → switch back → "You copied a video link" → "Download it" shows its formats. Copying an article link offers nothing. On macOS, note whether the system asks for permission to read the clipboard.
- [ ] On a page with an hls.js player (for example https://hlsjs.video-dev.org/demo/), play → "Found media" lists the `.m3u8` with an "HLS stream" badge.
- [ ] Hover the video → "Download this video" appears → click → the main window comes forward with the dialog → a source shows formats → Download works.
- [ ] A video inside a cross-origin iframe (an embedded player) → the button appears inside the iframe and the dialog lists the stream.
- [ ] Sign in to a site in the browser, set "Use the built-in browser's sign-ins", download a members-only video.

**Protection**
- [ ] The shield counter rises on an ad-heavy news site; pages still load.
- [ ] macOS: Settings → Protection says "Full addresses are checked too: N rules". A site that serves ads from its own host shows fewer of them than before. "Allow ads on" brings them back after the reload.
- [ ] Settings → Protection → Private DNS → Cloudflare → pages still load. On a network that blocks it, pages fail until it is switched off.
- [ ] Settings → Protection → Google Safe Browsing → paste a real key → Save key → "A key is saved…". Visit https://testsafebrowsing.appspot.com/s/phishing.html → "Dangerous site blocked … Advisory provided by Google". Remove key → the switch turns off.
- [ ] macOS: Anti-adblock fixes on (with "uBlock filters") → status "ready (N scriptlets)"; a site with an anti-adblock wall no longer shows it.
- [ ] Settings → Browser extension → Connect (Chrome) → load `extension/` unpacked → on a video page, the badge counts streams → popup "Connected to The Downloader" → Send → the pick dialog opens in the app. Repeat with Firefox (`npm run build:extension`, Load Temporary Add-on), Edge and Brave. Quit the app, Send again → it starts.
- [ ] Link → a video → More options → keep 1:00–1:30, "Most devices", Start at in 2 minutes → "Schedule" → Downloads shows "Starts at …" → quit and reopen → it still starts on time → a 30-second H.264 file.
- [ ] Settings → Speed limit 500K → a download stays near 500 KB/s. File names → "Channel - title" → the next file is named so.
- [ ] A known malware address → the tab shows "Dangerous site blocked" with the address; Back returns.
- [ ] Settings → Protection → tick "uBlock filters" and a regional list → Save → they show as downloaded a moment later.
- [ ] "Allow ads on this site" → reload → ad count for that site stops rising.
- [ ] A link that opens a pop-up → "Blocked a pop-up" notice → "Open it" navigates there.
- [ ] Clicking a link to a `.zip`/`.exe` → "Blocked a file download" notice; nothing saved.
- [ ] Settings → Update now → lists show "just now".

**Accessibility**
- [ ] Keyboard only: reach every control with Tab; the quality picker moves with arrow keys; the dialog keeps focus and Escape closes it.
- [ ] In the browser, Alt+Shift+D on a page with a video opens the dialog.
- [ ] Cmd/Ctrl + and − zoom the main window.
- [ ] Screen reader (VoiceOver / NVDA / Orca): sidebar items, found media, download progress and notifications are announced sensibly.

**Settings**
- [ ] Change the folder with "Choose…", save, restart → kept.
- [ ] Set a wrong yt-dlp path → Tools shows "Not found" → clear it → found again.
