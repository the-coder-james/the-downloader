# Research: downloading "blob" videos from any site

## The short answer

A `blob:` URL is not a file you can download. It is a handle, valid only inside the page that created it, to data the page assembled in memory. To save the video, the app has to find where that data came from (almost always a streaming manifest such as `.m3u8` or `.mpd`) and download that source instead. yt-dlp then downloads the stream and ffmpeg joins it into one file.

The Downloader therefore does two jobs:

1. **Find the source.** It watches what the page loads, in a built-in browser, and links it to the video the user clicks.
2. **Download the source.** yt-dlp fetches the stream and ffmpeg merges and remuxes it.

## How web video reaches the screen

| How the page plays it | What `<video>.src` shows | Where the real data is | Can we save it? |
|---|---|---|---|
| Plain file | `https://cdn/x.mp4` | That URL | Yes, directly |
| HLS through Media Source Extensions (hls.js, Video.js, JW Player, most custom players) | `blob:https://site/…` | `.m3u8` playlist, then `.ts`/`.m4s` segments | Yes: download the `.m3u8` |
| DASH through MSE (Shaka, dash.js, many big sites) | `blob:…` | `.mpd` manifest, then segments | Yes: download the `.mpd` |
| Microsoft Smooth Streaming | `blob:…` | `…/Manifest` (ISM) | Yes: yt-dlp supports ISM |
| Native HLS (Safari/WebKit plays `.m3u8` itself) | `https://…/x.m3u8` | That URL | Yes |
| Site with its own API (YouTube, Vimeo, TikTok…) | `blob:…` | Signed, short-lived URLs from the site's API | Yes, through yt-dlp's extractor for that site, given the page URL |
| Whole file fetched into a `Blob`, then `URL.createObjectURL(blob)` | `blob:…` | The original fetch request | Usually, because the fetch is seen. Otherwise only by reading the blob in the page (roadmap phase 3) |
| Segments delivered in unusual ways (WebSocket, custom encryption in JS) | `blob:…` | Only inside the player | Only by recording what is appended to MSE (roadmap phase 3, research) |
| **DRM through EME** (Widevine, PlayReady, FairPlay): Netflix, Disney+, Prime Video, Spotify, many paid platforms | `blob:…` | Encrypted segments; keys sit in a sealed CDM | **No. Out of scope by design** (see below) |

### Key facts

- **Blob URLs are page-local.** `blob:https://site/uuid` resolves only inside that document, while that document is alive. No outside process (yt-dlp, curl, another browser) can fetch it. This is why "paste the blob URL" can never work.
- **MediaSource is a pipe, not a file.** The player downloads segments with `fetch`/`XHR` and pushes them into a `SourceBuffer`. The `blob:` URL points at the MediaSource object. The pieces still cross the network first, and that is where we catch them.
- **Manifests beat segments.** One `.m3u8`/`.mpd` lists every quality, the audio tracks and the subtitles. Downloading the manifest yields the whole video at the chosen quality, while capturing segments yields only what happened to play.
- **URLs are often signed and short-lived.** CDNs check `Referer`, `Origin` and cookies, and tokens expire. Downloads must start soon after detection and send the same referer and cookies the page used. The app does both.

## How to find the source

| Technique | Sees | Works in Tauri's system webviews? | Verdict |
|---|---|---|---|
| **In-page hooks**: wrap `fetch`, `XMLHttpRequest.open`, read Resource Timing (`PerformanceObserver`), watch `<video>` events and `URL.createObjectURL(MediaSource)` | Every URL the page's scripts or media elements load, plus `Content-Type` on responses | Yes. Tauri injects an init script into all frames on all three platforms | **Chosen** (ADR-0003) |
| Browser network APIs (Chrome DevTools Protocol, `webRequest`) | Everything, with headers | No. Only in Electron/Chromium or an extension | Rejected for the app; reused by the browser-extension phase |
| TLS-intercepting (MITM) proxy | Everything, decrypted | Possible, but only by installing a root certificate | Rejected: a large security risk for users |
| Plain CONNECT proxy (no decryption) | Host names only for HTTPS | Yes | Used for **blocking** only (ADR-0004), not detection |
| Platform request hooks (WebView2 `WebResourceRequested`; WebKit content rules) | Full URLs (Windows); block/allow only (WebKit) | Per platform | Roadmap phase 4, for full-URL ad blocking |

The in-page hooks run at document start, before any page script, in every frame. Subframes (embedded players are usually cross-origin iframes) post what they find to the top frame, which forwards it to the app.

**What it misses:** requests made from Web Workers or Service Workers (some players fetch segments in a worker; the manifest is usually still fetched on the main thread, and Resource Timing in the page still lists worker-initiated media element loads), and data that never crosses the network as a recognisable media URL. For these the fallback is the **page URL**, which yt-dlp handles with a site extractor or its generic extractor, and later MSE recording (phase 3).

## "Clicking a video"

The injected script tracks the pointer and, when it is over a `<video>` (even one covered by a transparent player overlay), shows a **Download this video** button. Clicking it sends the app:

- the element's own source when it is a real URL, or the fact that it is a `blob:`, plus whether that blob is a MediaSource;
- the last media URLs that frame saw (most likely the stream feeding this player);
- page URL, frame URL, title, size and duration.

The app then probes the candidates in parallel with `yt-dlp -J`: the top two streams, the page URL and the embedded player's URL. It shows the best answer, ranking a site-specific extractor (proper title, all qualities) above a raw stream, and a raw stream above the generic page answer. The user can still switch source.

Links work without the browser: paste a page or stream URL and the same probe runs.

## Download engines compared

| Tool | Licence | Strengths | Weaknesses | Role |
|---|---|---|---|---|
| **yt-dlp** | Unlicense | 1,800+ site extractors, generic extractor, HLS/DASH/ISM, live streams, cookies (`--cookies`, `--cookies-from-browser`), format selection, very active maintenance | Python; sites break it often, so it must be kept updated; YouTube now needs an external JS runtime (Deno) | **Primary engine** |
| **ffmpeg** | LGPL/GPL | Merges video + audio, remuxes, converts audio, fixes HLS timestamps | Not a downloader on its own (it can read HLS, but slower and less robust) | **Required** companion |
| **Deno** | MIT | JavaScript runtime yt-dlp uses for YouTube's player challenges | Extra ~100 MB | Recommended (YouTube) |
| N_m3u8DL-RE | MIT | Excellent at difficult HLS/DASH/MSS, multi-track selection, live recording | .NET binary, smaller feature set, no site extractors | Optional second engine for stubborn manifests (phase 3). **Its decryption features are not used** |
| aria2c | GPL | Multi-connection downloads of large single files | Little benefit for segmented streams | Optional `--downloader` for big MP4s |
| streamlink | BSD | Live streams from many platforms | Live only | Not needed: yt-dlp covers live HLS |
| gallery-dl | GPL | Images and galleries | Not for video streams | Out of scope |
| Lux / you-get | MIT | Simpler extractors | Far fewer sites, slower fixes | Rejected |

**Decision:** yt-dlp + ffmpeg, called as external processes (ADR-0002). Nothing found during this research beats yt-dlp as a general engine. The gaps are in **finding** the stream, which is what the built-in browser adds.

## DRM and the legal line

- The app **does not** circumvent DRM. EME-protected streams are encrypted and their keys stay inside the browser's Content Decryption Module. Getting around that is technically out of reach for a webview app, and it is illegal in many places (DMCA §1201, EU Copyright Directive Art. 6). yt-dlp itself refuses DRM formats and marks them `has_drm`.
- What the app does: it drops DRM formats from probe results and says so; it shows an error when *only* DRM formats exist; and it warns when a page calls `requestMediaKeySystemAccess` (EME), because protected video there will fail.
- Downloading unprotected streams can still breach a site's terms or copyright. The UI says "Download only videos you have the right to save", and the docs and any store listing should say the same.

## Constraints found during research

| Constraint | Impact | Mitigation |
|---|---|---|
| Tauri uses each OS's webview (WebKit on macOS, WebView2 on Windows, WebKitGTK on Linux) | No `webRequest`/CDP; behaviour differs per OS | In-page hooks work on all three; platform-specific blocking later |
| `proxy_url` on macOS needs macOS 14+ | Minimum macOS version | `minimumSystemVersion: 14.0` |
| WebView2 proxy is a launch argument | Webviews with different arguments need different data folders | The browser has its own `data_directory` |
| Apps started from Finder don't get the shell `PATH` | yt-dlp/ffmpeg "not found" | Search Homebrew, `~/.local/bin`, scoop, winget folders; custom path setting; bundling in phase 1 |
| yt-dlp goes stale quickly (sites change weekly) | Downloads start failing | Version-age warning in Settings now; managed auto-update in phase 1 |
| Signed URLs expire, and CDNs check `Referer`/`Origin`/cookies | 403 errors | Probe soon after detection; pass `--referer`, `Origin`, and cookies from the built-in browser |

## Sources

- MDN: [Media Source Extensions API](https://developer.mozilla.org/docs/Web/API/Media_Source_Extensions_API), [URL.createObjectURL](https://developer.mozilla.org/docs/Web/API/URL/createObjectURL_static), [Encrypted Media Extensions](https://developer.mozilla.org/docs/Web/API/Encrypted_Media_Extensions_API), [PerformanceResourceTiming](https://developer.mozilla.org/docs/Web/API/PerformanceResourceTiming)
- [yt-dlp README](https://github.com/yt-dlp/yt-dlp#readme): output templates, `--progress-template`, `--print`, format selection, cookies, supported sites
- [Tauri v2 docs](https://v2.tauri.app/): capabilities and remote access, webview window builder (`proxy_url`, `initialization_script_for_all_frames`, `on_navigation`, `on_new_window`, `on_download`, `cookies`), checked against the `tauri` 2.13.1 crate source
- [adblock-rust](https://github.com/brave/adblock-rust) 0.14 (Brave's filter engine)
- Filter lists: [EasyList/EasyPrivacy](https://easylist.to/), [malware-filter](https://gitlab.com/malware-filter) (URLhaus and phishing), [HaGeZi DNS blocklists](https://github.com/hagezi/dns-blocklists), [Peter Lowe's list](https://pgl.yoyo.org/adservers/)
