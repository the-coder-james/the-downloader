# ADR-0006: Lock down IPC with an app ACL manifest

- Status: accepted (2026-12-23)

## Context

The detector needs IPC from remote pages, but any script on those pages can also reach `window.__TAURI_INTERNALS__`. Tauri 2 allows every app command to local windows unless the app declares an ACL manifest.

## Decision

- `build.rs` declares every command in `AppManifest::commands`. With a manifest present, Tauri rejects any command not granted by a capability; verified in the `tauri` 2.13.1 source.
- `capabilities/main.json`: window `main` (local) gets the UI commands and the needed plugin permissions.
- `capabilities/browser.json`: window `browser`, remote `https://*` and `http://*`, gets only `report_media` and `page_config`.
- Both of those also check the webview label, and treat every field as hostile: size limits, URL parsing, allow-listed kinds, de-duplication, capped lists.
- The browser may not navigate to the app's own origins or to non-web schemes.

## Consequences

- ➕ A compromised or hostile page cannot start downloads, read settings, open files or drive the app.
- ➖ Every new command must be added to `build.rs` and a capability, or it will be refused (documented in the development guide).
