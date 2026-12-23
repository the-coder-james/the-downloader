# Development guide

## Prerequisites

| | macOS | Windows | Linux (Debian/Ubuntu) |
|---|---|---|---|
| Rust | [rustup](https://rustup.rs) stable (MSRV 1.85) | rustup + "Desktop development with C++" (MSVC) | rustup |
| Node | 24 via nvm (`nvm use` reads `.nvmrc`); ≥ 22.12 works | same (nvm-windows or fnm) | same |
| Webview | built in (macOS 14+) | WebView2 (built into Windows 11) | `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev` |
| Runtime tools | `brew install yt-dlp ffmpeg deno` | `winget install yt-dlp.yt-dlp Gyan.FFmpeg DenoLand.Deno` | `pipx install yt-dlp`, `apt install ffmpeg`, Deno from deno.land |

Use rustup's toolchain. A Homebrew `rust` formula can shadow it on `PATH`, so put `~/.cargo/bin` first if `rustc --version` fails.

## Commands

```sh
nvm use                 # Node 24
npm install
npm run tauri dev       # run the app (Vite on :1420 + Rust, hot reload for the UI)
npm run dev             # UI only, in a normal browser, with sample data
npm run typecheck       # TypeScript
npm run build           # type-check + production UI build into dist/
npm run test:rust       # cargo test
cd src-tauri && cargo clippy --all-targets
npm run tauri build     # installers for this OS, in src-tauri/target/release/bundle/
```

### UI preview without Tauri

`npm run dev` and open http://localhost:1420. With no Tauri backend, `src/dev/mock.ts` answers the commands with sample data. Jump to a screen with query parameters:

- `?probe=1`: link view with a result
- `?view=browser`: browser panel with found media
- `?view=browser&pick=1`: the "Download this video" dialog
- `?view=queue`: downloads in several states
- `?view=settings`

The mock is only imported when `import.meta.env.DEV` is true and Tauri is absent, so it never ships.

### Debugging

- The main window and the browser window both open Web Inspector in debug builds (right-click → Inspect).
- In the browser window's console, `window.__tdlInstalled === true` confirms the detector ran in that frame.
- Rust panics and `eprintln!` go to the terminal running `npm run tauri dev`.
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
│   ├── components/          Sidebar, ProbeCard, PickDialog, Toasts
│   ├── views/               DownloadView, BrowserView, QueueView, SettingsView
│   ├── dev/mock.ts          browser-only preview data
│   └── styles.css           design tokens, dark + light
├── src-tauri/
│   ├── build.rs             app ACL manifest (every command listed)
│   ├── capabilities/        main.json (UI) and browser.json (remote pages)
│   ├── tauri.conf.json
│   └── src/                 Rust modules (see the architecture doc)
├── assets/app-icon.svg      source for `npx tauri icon`
└── .nvmrc
```

## Adding a command

1. Write it in `src-tauri/src/commands.rs` and register it in `lib.rs` (`generate_handler!`).
2. Add its name to `COMMANDS` in `build.rs`. **If you skip this, the call is rejected** (the app has an ACL manifest).
3. Grant `allow-<name-with-dashes>` in `capabilities/main.json`. Never add it to `browser.json` unless remote pages must call it; if they must, treat every argument as hostile.
4. Add a typed wrapper in `src/lib/api.ts`, and a case in `src/dev/mock.ts` if the preview needs it.

## Tests

| Area | Tests |
|---|---|
| `detect.rs` | URL/MIME classification, segment skipping, non-http rejection, de-duplication |
| `jobs.rs` | Progress line parsing (bytes, estimates, fragments, floats, `NA`) |
| `ytdlp.rs` | Format selectors, probe parsing, DRM filtering, `--` separator, invalid format ids |
| `blocker.rs` | Ad/malware rules, page host exemption, allow-list, counters |
| `proxy.rs` | Authority parsing; real-socket CONNECT tunnel and 403 refusals |
| `browser.rs` | Address bar input, app-origin detection |

## Manual test checklist

Run on each OS before a release. Public test media: `https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8` (HLS) and `https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/360/Big_Buck_Bunny_360_10s_1MB.mp4` (MP4).

**Link mode**
- [ ] Paste the MP4 URL → formats shown → Download → file in the folder, "Open" plays it.
- [ ] Paste the HLS URL → several qualities → 480p → progress shows percent and speed → done.
- [ ] Paste a YouTube or Vimeo page (with Deno installed) → title and thumbnail → "Audio only" gives an MP3.
- [ ] A nonsense URL → readable error and "Open in the browser".
- [ ] Cancel a running download → status Cancelled; Retry works.

**Browser**
- [ ] "Open browser" → home page loads in its own window; back/forward/reload work from the panel.
- [ ] On a page with an hls.js player (for example https://hlsjs.video-dev.org/demo/), play → "Found media" lists the `.m3u8` with an "HLS stream" badge.
- [ ] Hover the video → "Download this video" appears → click → the main window comes forward with the dialog → a source shows formats → Download works.
- [ ] A video inside a cross-origin iframe (an embedded player) → the button appears inside the iframe and the dialog lists the stream.
- [ ] Sign in to a site in the browser, set "Use the built-in browser's sign-ins", download a members-only video.

**Protection**
- [ ] The shield counter rises on an ad-heavy news site; pages still load.
- [ ] "Allow ads on this site" → reload → ad count for that site stops rising.
- [ ] A link that opens a pop-up → "Blocked a pop-up" notice → "Open it" navigates there.
- [ ] Clicking a link to a `.zip`/`.exe` → "Blocked a file download" notice; nothing saved.
- [ ] Settings → Update now → lists show "just now".

**Settings**
- [ ] Change the folder with "Choose…", save, restart → kept.
- [ ] Set a wrong yt-dlp path → Tools shows "Not found" → clear it → found again.
