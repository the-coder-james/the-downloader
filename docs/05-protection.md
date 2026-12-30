# Ad and malware protection

The built-in browser visits sites that host video, and many of those are full of aggressive ads, pop-unders and fake "download" buttons. Protection is on by default and has five layers.

| Layer | What it stops | Where | Setting |
|---|---|---|---|
| 1. Host blocking in the proxy | Connections to ad, tracker, malware and phishing hosts, including from iframes, scripts, images and WebSockets | `proxy.rs` + `blocker.rs` | Ads and trackers / Malware and phishing |
| 1b. Full-address blocking (macOS) | Ad and tracker requests matched by path, resource type and first/third party, over HTTPS too | WebKit content blockers from `cblock.rs` (ADR-0012) | Ads and trackers, and "Allow ads on" |
| 2. Navigation check | The page itself, or an iframe, moving to a known dangerous site; the tab shows a "Dangerous site blocked" page (self-contained, nothing loaded) | `browser.rs` `on_navigation` | Malware and phishing |
| 3. Pop-up blocking | `window.open` and `target=_blank` pop-ups and pop-unders | `browser.rs` `on_new_window` | Pop-ups (the notice has "Open it") |
| 4. Download policy | Drive-by downloads of installers, archives and scripts | `browser.rs` `on_download` | Always on: only media is accepted, and it goes to yt-dlp |
| 5. Cosmetic filtering | Empty ad boxes and "sponsored" blocks left on the page | `detector.js` + `cosmetic_css()` | Ads and trackers |
| 8. The second engine | Downloading DRM-protected streams with N_m3u8DL-RE | `nre.rs` (ADR-0011) | Always on: the app reads the manifest first and refuses protected streams; no decryption options are ever passed |
| 7. Recording from the player | Recording DRM-protected video; a page sending data the user didn't ask for | `mserec.rs` + `detector.js` (ADR-0010) | Always on: only after "Record from the player"; EME players refused in the page, encrypted init segments refused in Rust; nothing encrypted is written |
| 10. Google Safe Browsing (opt-in) | New phishing and malware pages the domain lists miss | `safebrowsing.rs` (ADR-0014) | Your own API key, in the system's credential store; only hash prefixes are sent |
| 11. Scriptlets (opt-in, macOS) | Anti-adblock walls and similar breakage | `scriptlets.rs` + `pagescript.rs` (ADR-0015) | Anti-adblock fixes; pinned uBlock Origin sources; trusted scriptlets never run |
| 9. Private DNS (opt-in) | The local network seeing or changing which sites the browser opens | `doh.rs` in the proxy (ADR-0013) | Private DNS: Cloudflare, Quad9 or Mullvad; no fallback to plain DNS |
| 6. Saving from the page | A page sending data the user didn't ask for, or a non-media file | `blobsave.rs` (ADR-0009) | Always on: only after "Save it from the page", one token per transfer, media containers only, size and order checked |

## How host blocking works

The browser window is created with `proxy_url(http://127.0.0.1:<random port>)`. Every request goes to the local proxy:

- **HTTPS**: the webview sends `CONNECT host:443`. The proxy builds `https://host/` and asks the blocker. If blocked, it answers `403` and the browser shows the resource as failed. If allowed, it opens a TCP connection and copies bytes both ways. **TLS is never decrypted** and no certificate is installed.
- **Plain HTTP**: the request carries the full URL, so the whole URL is checked. The request is rewritten to origin form and sent with `Connection: close`, so a reused client connection can never reach a host that was not checked.

The blocker holds two [adblock-rust](https://github.com/brave/adblock-rust) engines:

- **Malware engine** (URLhaus, phishing, HaGeZi TIF mini). Checked first, always enforced when "Malware and phishing" is on, even on sites where ads are allowed.
- **Ad engine** (EasyList, EasyPrivacy, Peter Lowe). The page currently shown is the "source" for first/third-party rules (`$third-party`). The host of the page you opened is never ad-blocked, so visiting a site always works. Sites in "Allow ads on" skip this engine.

Counters and the last 50 blocked hosts feed the shield in the Browser view and the sidebar.

## Lists and updates

- Downloaded on first start and refreshed when any is older than 4 days ("Update now" in Settings forces it).
- A list that fails to download keeps its previous copy. A response with almost no rules counts as a failure (protects against captive portals and error pages).
- Engines are rebuilt on a worker thread and swapped in at once. Browsing never waits.
- Before the first download, a small built-in list of well-known ad and pop-under networks is used.
- No browsing data leaves the machine: lookups happen locally against the downloaded lists.

## This computer and the local network

A page in the built-in browser can't reach this computer or the local network (a router's admin page, a printer, a local server), even with a name that resolves to a local address (DNS rebinding):

- The proxy resolves each name once, refuses local addresses (loopback, private, link-local, carrier-grade NAT, also written as IPv4 inside IPv6), and connects to the address it checked.
- A local host the user opens themselves (typed, a bookmark, the home page) is allowed for the rest of the session, and pages can then reach that host only.
- Page reports can't point yt-dlp at a local address either, unless the page itself is local (a media server on the local network).
- The page shows, in English and Japanese, that pages can't reach this computer or the local network and that typing the address opens it.

## Honest limits

| Limit | Why | Plan |
|---|---|---|
| Ads from the site's own host over HTTPS (first-party ad paths) | The proxy only sees host names for HTTPS | **Fixed on all three** (not yet checked by hand on Windows and Linux): WebKit content blockers on macOS, the same rules as WebKitGTK content filters on Linux, and a request hook on Windows that checks every request with the ad engine. Was, macOS: fixed with WebKit content blockers (ADR-0012). Windows and Linux: still host-level; WebView2 `WebResourceRequested` and WebKitGTK filters planned |
| Rules that depend on the path or the resource type (`/ads/*.js`, `$script`) | Same reason | Applied by the web engine on all three (Windows and Linux not yet checked by hand) |
| uBlock-style scriptlets: Windows and Linux not yet checked by hand | Built for all three (ADR-0015): user-script swap on macOS and Linux, added and removed scripts on Windows | Check on those systems |
| One huge message from a page is read in full by Tauri before the app can refuse it | Tauri parses the IPC body first | Page reports are limited per tab; a size limit needs Tauri |
| Malware lists are domain lists | Misses brand-new or compromised legitimate sites | Optional Google Safe Browsing with your own key (ADR-0014) |
| Pop-up blocking blocks every `window.open`, including wanted ones | Simple, safe default | The notice offers "Open it"; Settings → Protection → "Allow pop-ups on" lets a site open them (as new tabs) |

## Testing it

Automated (`cargo test`):

- `blocker::tests`: ad host blocked, page host never blocked, malware blocked with ads off, allow-list, counters.
- `proxy::tests::tunnels_allowed_hosts_and_refuses_blocked_ones`: real sockets. An allowed CONNECT tunnels bytes to a local echo server; ad and malware CONNECTs get `403`; a plain-HTTP ad URL gets `403`.

Manual check against the running app's proxy (the port is in `lsof -iTCP -sTCP:LISTEN | grep the-down`):

```sh
curl -x http://127.0.0.1:<port> -I https://securepubads.g.doubleclick.net/   # 403 from the proxy
curl -x http://127.0.0.1:<port> -I https://example.com/                      # 200
```

Done on 2026-12-23 with the real lists: the ad host and a URLhaus malware domain got 403, and example.com passed.
