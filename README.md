# The Downloader

A cross-platform desktop app (macOS, Windows, Linux) that downloads web videos, including the `blob:` videos most modern players use. Paste a link, or browse to the page in the built-in browser and click the video.

- **Link mode**: paste a page or stream URL (`.m3u8`, `.mpd`, `.mp4`); see title, thumbnail and every format; download at a preset quality, an exact format or audio only, with subtitles and a choice of audio language. Playlists and channels list their videos to pick from; live streams record until you press "Stop and save" (from their beginning on YouTube, Twitch and TVer). When yt-dlp can't read a stream, an optional second engine (N_m3u8DL-RE) can.
- **Built-in browser**: tabs inside the app window, with found streams listed beside the page. Videos a page holds in memory can be saved from the page, and players with no stream address can be recorded while they play (never DRM-protected ones). Bookmarks, history and address suggestions. A "Download this video" button appears on any video you point at (or press Alt+Shift+D). The app finds the stream behind the `blob:` player (HLS, DASH, Smooth Streaming or a plain file) and hands it to yt-dlp.
- **Protection**: ads, trackers, malware and phishing sites, pop-ups and drive-by downloads are blocked in the built-in browser. On macOS ad rules apply to full addresses through WebKit's own content blocker; dangerous sites show a warning page; extra and regional lists can be switched on.
- **Downloads**: a queue with live progress, cancel, retry, open and show in folder, kept across restarts, with plain-language error messages.
- **Browser extension**: send videos from Chrome, Edge, Brave or Firefox to the app; it lists the streams a page loads and opens the app's pick dialog.
- **Copied links** (opt-in): copy a video link anywhere, switch to the app, and it offers to download it.
- **No setup**: on first run the app offers to download yt-dlp, ffmpeg and Deno from their official releases, verifies each checksum, and keeps yt-dlp up to date.

Built with Tauri v2 (Rust) and React. Downloads use [yt-dlp](https://github.com/yt-dlp/yt-dlp) and ffmpeg. DRM-protected video is not supported, by design.

![The pick dialog after clicking a video](docs/images/pick.png)

## Install

Download the file for your system from the [latest release](https://github.com/the-coder-james/the-downloader/releases/latest):

| System | File |
|---|---|
| macOS 14+ (Apple silicon and Intel) | `The.Downloader_<version>_universal.dmg` |
| Windows 10/11 | `The.Downloader_<version>_x64-setup.exe` (or the `.msi`) |
| Linux | `.AppImage` (any distribution), `.deb` (Debian, Ubuntu) or `.rpm` (Fedora, openSUSE) |

Builds are not code-signed yet, so the system warns the first time you open the app:

- **macOS**: open the app once and close the warning, then go to System Settings → Privacy & Security and click "Open Anyway" next to The Downloader.
- **Windows**: on "Windows protected your PC", click "More info", then "Run anyway".
- **Linux**: make the AppImage executable (`chmod +x The.Downloader_*.AppImage`) and run it.

To check a download, compare its SHA-256 with `SHA256SUMS.txt` in the same release: `shasum -a 256 <file>` (macOS), `sha256sum <file>` (Linux), `Get-FileHash <file>` (Windows PowerShell).

On first run the app offers to download yt-dlp, ffmpeg and Deno. It tells you when a new version of the app is out (Settings → App version); install it over the old one.

## Quick start (development)

```sh
nvm use                                  # Node 24 (.nvmrc)
npm install
npm run tauri dev                        # first run offers to download yt-dlp, ffmpeg and Deno
```

Requirements: Rust (rustup) 1.85+, Node 22.12+, macOS 14+ / Windows 10–11 with WebView2 / Linux with WebKitGTK 4.1. Details in [docs/06-development.md](docs/06-development.md).

## Docs

Start with [docs/README.md](docs/README.md): research, architecture, tools, roadmap, protection design, development guide and decision records.

## Status

A prototype, not released yet. Phases 1–6 of the [roadmap](docs/04-roadmap.md) are built and checked on macOS:

- the built-in browser with tabs, bookmarks and history; finding the video behind a page, including `blob:` players;
- subtitles, playlists, live recording, saving whole-file blobs and recording from the player (never for DRM), and an optional second engine;
- ad, tracker, malware and pop-up blocking, private DNS, optional Google Safe Browsing, local-network protection;
- a browser extension for Chrome, Edge, Brave and Firefox;
- download options, scheduled downloads, local crash reports, and English and Japanese.

A security audit and a QA review were done before release, and their findings fixed. There are about 160 Rust tests, 55 UI tests, and tests of the page script, the extension, translations and accessibility.

Still to do: checks by hand on Windows and Linux, code signing, store listings for the extension, a native speaker's review of the Japanese, and signed auto-update (the app already says when a new version is out).

## Responsible use

Download only videos you have the right to save. The app does not remove DRM or other copy protection.

## Licence

[MIT](LICENSE). The tools the app downloads when you ask (yt-dlp, ffmpeg, Deno, N_m3u8DL-RE), the filter lists and the uBlock Origin scriptlets are not part of this repository and keep their own licences.
