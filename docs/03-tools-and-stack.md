# Tools and tech stack

Versions are the ones the prototype is built and tested with (December 2026).

## App

| Layer | Choice | Version | Why |
|---|---|---|---|
| Desktop shell | **Tauri** | 2.13 (crate), CLI 2.13.1 | Chosen by the project owner. Small installers (about 10 MB before tools), Rust core, a capability-based IPC permission system that can fence off untrusted pages (ADR-0001) |
| Core language | Rust | 2021 edition, MSRV 1.85, built with 1.100 | Tauri's language; safe concurrency for jobs and the proxy |
| Async runtime | tokio | 1.x | Process spawning, proxy sockets, timers (already inside Tauri) |
| Ad and malware engine | **adblock-rust** (`adblock` crate) | 0.14, without `single-thread`, so the engine is `Send + Sync` | Brave's engine: reads EasyList/uBO syntax, network and cosmetic rules, and can later export Apple content-blocking rules |
| HTTP client (filter lists) | reqwest | 0.12, rustls | Pure-Rust TLS, no OpenSSL to ship |
| Binary discovery | which | 8 | Finds tools on `PATH` |
| UI framework | React | 19.3 | Mature, widely known; enough for four screens and a dialog |
| UI state | zustand | 5.1 | Tiny store that also works outside React (event listeners) |
| Icons | lucide-react | 1.96 | Consistent, tree-shaken SVG icons |
| Build | Vite | 8.4 (Rolldown/Oxc) | Fast dev server; Tauri's documented setup |
| Types | TypeScript | 7.1 (native compiler) | Strict mode, catches API drift between Rust and TS |
| Tauri plugins | dialog 2.9, opener 2.7 | | Folder picker; "Show in folder" and "Open" |
| Node | 24 LTS (`.nvmrc`) | Needs ≥ 22.12 for Vite 8 | Only used to build the UI |

## External tools (runtime)

| Tool | Required? | Install today | Plan |
|---|---|---|---|
| **yt-dlp** | Yes | `brew install yt-dlp` · `winget install yt-dlp.yt-dlp` · `pipx install yt-dlp` | Phase 1: download the official standalone binary on first run into the app data folder, verify its checksum, and keep it updated with `yt-dlp -U` (no app release needed) |
| **ffmpeg** | Yes (merging, audio conversion) | `brew install ffmpeg` · `winget install Gyan.FFmpeg` · distro package | Phase 1: ship an LGPL build as a Tauri sidecar, or download on first run |
| **Deno** | Recommended (YouTube) | `brew install deno` · `winget install DenoLand.Deno` | Phase 1: same managed download as yt-dlp |
| N_m3u8DL-RE | Optional | | Phase 3: second engine for difficult manifests |
| aria2c | Optional | | Phase 3: faster large single files |

The app finds them in this order: path set in Settings → `PATH` → known folders (`/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, `~/.deno/bin`, scoop shims, WinGet links). Child processes get the same extended `PATH`, so yt-dlp finds ffmpeg and deno even when the app starts from Finder.

## Filter lists

| List | Category | Size | Licence / terms |
|---|---|---|---|
| [EasyList](https://easylist.to/easylist/easylist.txt) | Ads | ~2.1 MB | GPLv3 or CC BY-SA 3.0 |
| [EasyPrivacy](https://easylist.to/easylist/easyprivacy.txt) | Trackers | ~1.5 MB | GPLv3 or CC BY-SA 3.0 |
| [Peter Lowe's ad servers](https://pgl.yoyo.org/adservers/) | Ads | ~70 KB | Free for personal use; **check its terms before a commercial release** |
| [URLhaus domains (malware-filter)](https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-agh-online.txt) | Malware | ~50 KB | CC0 (data from abuse.ch URLhaus) |
| [Phishing filter (malware-filter)](https://malware-filter.gitlab.io/malware-filter/phishing-filter-agh.txt) | Phishing | ~450 KB | CC0 / MIT per project |
| [HaGeZi Threat Intelligence, mini](https://cdn.jsdelivr.net/gh/hagezi/dns-blocklists@latest/adblock/tif.mini.txt) | Malware, scams | ~2.6 MB | GPLv3 |

All six URLs were checked live while writing this. Lists are fetched on first start, refreshed when older than 4 days, and kept if a download fails. A small built-in list of well-known ad networks covers the time before the first download.

## Development tools

| Tool | Use |
|---|---|
| `cargo test` | 22 unit and socket-level tests (classification, progress parsing, probe parsing, argument safety, blocker rules, proxy tunnelling and refusals) |
| `cargo clippy --all-targets` | Lints (currently clean) |
| `npm run typecheck` | TypeScript strict check |
| `npm run dev` in a browser | UI preview with sample data (`src/dev/mock.ts`, never in the app bundle) |
| `npm run tauri dev` | The real app |
| `npm run tauri build` | Installers for the current OS |

## Alternatives considered

| Instead of | Considered | Why not (for now) |
|---|---|---|
| Tauri | Electron | Would give Chromium everywhere and the `webRequest`/CDP network APIs, but at ~150 MB per install. The owner chose Tauri; the in-page detector plus the proxy cover the gap |
| Tauri | Wails, Flutter, Qt WebEngine | Smaller ecosystems for this mix (webview + Rust tooling); Qt WebEngine would add a large Chromium build |
| adblock-rust | A hosts-file-style domain set | Simpler, but no cosmetic rules, no exceptions, and no path to full-URL or content-blocker support |
| Local CONNECT proxy | TLS-intercepting proxy (hudsucker, mitmproxy) | Would need a root certificate installed on the user's machine: too risky |
| yt-dlp as a process | Embedding yt-dlp (PyO3) or porting extractors | Python embedding is heavy and complicates updates; a process can be updated on its own |
| React + zustand | Svelte, Solid, Vue | Any would work; React is the most familiar to contributors |
