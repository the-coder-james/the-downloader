# ADR-0008: Browser tabs as child webviews of the main window

- Status: accepted (2026-12-24). Supersedes ADR-0005 as the default on macOS and Windows.

## Context

The phase 0 browser was a separate window (ADR-0005). Two windows are awkward: the page and the found-media list sit apart, and there are no tabs. Tauri 2 can place several webviews in one window (`Window::add_child`), behind its `unstable` feature.

## Decision

- The main window is created in code as a plain `Window` holding the UI webview (`main`, auto-resized to fill it). Each browser tab is another child webview (`tab-1`, `tab-2`, ...) in the same window, with the same proxy, profile and detector as before.
- The Browser view has an empty slot where the page goes. The UI reports the slot's rectangle (`browser_set_layout`), corrected for UI zoom, and Rust moves the active tab there and hides the others.
- Native webviews always draw above HTML, so the UI hides the active tab whenever something must be on top: another view, or the pick dialog. Notifications move over the side panel while a page is shown.
- Webviews are created off the main thread (`spawn_blocking` from async commands), because `add_child` waits on the main thread and deadlocks there on Windows.
- Capabilities target webview labels: `main.json` applies to the `main` webview only, and `browser.json` to `tab-*` and `browser`, so tabs never inherit the UI's permissions.
- The separate window stays as a setting ("Show pages: in a separate window"), and is the default on Linux, where child webviews have had the most problems and haven't been tested here.

## Consequences

- ➕ One window: tabs, page and found media side by side; Ctrl/Cmd+T, W, L; zoom per tab; "Open in your browser".
- ➕ Verified on macOS with a scripted scenario in the real app (open, new tab, switch, dialog, view change, zoom, close).
- ➖ Depends on an `unstable` Tauri API that may change in minor releases; pin Tauri and re-run the scenario on upgrades.
- ➖ Anything HTML that must cover the page (new dialogs, menus) has to hide the tab first.
- ➖ Windows and Linux behaviour is untested by hand.
