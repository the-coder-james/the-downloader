# ADR-0005: The browser is a separate window in the prototype

- Status: superseded by ADR-0008 (2026-12-24). The separate window remains as an option, and the default on Linux.

## Context

Putting a remote webview inside the main window requires `Window::add_child`, which Tauri 2 ships behind the `unstable` feature and which has had resize and focus issues, especially on Linux.

## Decision

Open the browser as its own `WebviewWindow` (label `browser`). The main window's Browser view drives it (address bar, back, forward, reload, close) and shows what it finds. Clicking "Download this video" brings the main window forward with the pick dialog.

## Consequences

- ➕ Stable APIs only; behaves the same on every OS.
- ➕ The page gets a full-size window.
- ➖ Two windows to manage; no tabs.
- Phase 2: try the embedded child webview, keeping this as the fallback.
