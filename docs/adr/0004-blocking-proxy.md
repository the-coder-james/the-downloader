# ADR-0004: Block ads and malware with a local CONNECT proxy and adblock-rust

- Status: accepted (2026-12-23)

## Context

The owner asked for ad and malware blocking in the built-in browser. Tauri has no request-blocking API common to all platforms, but every platform's webview accepts a proxy (`proxy_url`).

## Decision

Run a small proxy on `127.0.0.1` (random port) inside the app. It never decrypts TLS. It checks each CONNECT host, or each full URL for plain HTTP, against two adblock-rust engines (ads and malware) and refuses blocked ones with `403`. Add navigation, pop-up and download policies in Rust, and cosmetic CSS from the same engine.

## Consequences

- ➕ Works on macOS, Windows and Linux with one implementation, and is easy to test (real-socket tests).
- ➕ Blocks at the connection level, which covers iframes, scripts, images, media and WebSockets.
- ➕ No certificate, so no new attack surface on the user's machine.
- ➖ HTTPS checks see host names only, so first-party ads and path rules are missed. Phase 4 adds full-URL blocking per platform.
- ➖ Requires a separate data folder for the browser on Windows (WebView2 arguments) and macOS 14+.
