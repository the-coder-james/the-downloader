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

## Quick start

```sh
nvm use                                  # Node 24 (.nvmrc)
npm install
npm run tauri dev                        # first run offers to download yt-dlp, ffmpeg and Deno
```

Requirements: Rust (rustup) 1.85+, Node 22.12+, macOS 14+ / Windows 10–11 with WebView2 / Linux with WebKitGTK 4.1. Details in [docs/06-development.md](docs/06-development.md).

## Docs

Start with [docs/README.md](docs/README.md): research, architecture, tools, roadmap, protection design, development guide and decision records.

## Status

Phase 1 (ship-ready MVP) is in progress: managed tools, saved history, friendlier errors, logs and diagnostics, live concurrency changes and CI workflows are built. It builds and starts on macOS, and its parts are tested: 31 automated tests, plus a network test that downloads, verifies and runs the real tools. Still to do in phase 1: a manual click-through on macOS, Windows and Linux, and code signing. Phase 2 (browser experience) is nearly done: tabs inside the main window, bookmarks and history, and the clipboard watcher are built; checks on Windows and Linux remain. Phase 3 (deeper detection) is built: subtitles and audio languages, playlists, live recording, saving whole-file blobs from the page, recording from the player for streams with no address (never for DRM), and the optional second engine. See the [roadmap](docs/04-roadmap.md).

## Responsible use

Download only videos you have the right to save. The app does not remove DRM or other copy protection.
