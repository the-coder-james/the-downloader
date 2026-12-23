# ADR-0001: Tauri v2 as the desktop shell

- Status: accepted (2026-12-23)
- Decided by: project owner

## Context

The app must run on macOS, Windows and Linux, show a GUI, and host a browser in which the user can click a video. The two realistic shells were Electron (Chromium on every OS, with `webRequest` and DevTools Protocol for network capture) and Tauri v2 (a Rust core using each OS's own webview).

## Decision

Tauri v2 (crate 2.13).

## Consequences

- ➕ Installers around 10 MB plus tools, against ~150 MB for Electron. Lower memory use.
- ➕ A Rust core for process control, the proxy and the filter engine, with no Node runtime at run time.
- ➕ A capability system that can let untrusted pages call exactly two commands (ADR-0006).
- ➖ No network-inspection API in system webviews. Detection uses injected scripts (ADR-0003); blocking uses a local proxy (ADR-0004).
- ➖ Three webview engines behave slightly differently, which needs testing on each OS.
- ➖ macOS 14 is the minimum, because the per-webview proxy (`macos-proxy` feature) needs it.
- ➖ An embedded browser inside the main window needs Tauri's `unstable` multi-webview API, so the prototype uses a separate window (ADR-0005).
