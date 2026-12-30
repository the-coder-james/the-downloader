# ADR-0016: Browser extension companion over native messaging

- Status: accepted (2026-12-24). Built and checked on macOS with Chrome. Firefox, Edge, Brave, Windows and Linux: not yet tried by hand.

## Context

Many people would rather keep their usual browser, with its sign-ins, than browse in the built-in one. A browser extension can see the media a page loads and hand it to the app. Browsers offer one supported channel from an extension to a desktop app: native messaging. The browser starts a registered program and exchanges length-prefixed JSON with it over stdin/stdout.

## Decision

- **The extension** (`extension/`, Manifest V3, plain JavaScript, no build step):
  - `webRequest` watches each tab's responses, read-only, and keeps the HLS/DASH/MSS manifests and media files. It skips stream segments, using the same rules as the app's `classify()`. The list lives in `storage.session`, so it survives the service worker being stopped. Updates to a tab's list are queued; testing showed that two responses arriving together otherwise overwrote each other.
  - A toolbar popup shows the app's status and the media found, with "Send to The Downloader". A context menu does the same on videos, links and pages.
  - Permissions: `webRequest` with all sites, `nativeMessaging`, `contextMenus`, `storage`, `activeTab`.
  - The same files work in Chromium and Firefox. `npm run build:extension` writes both variants to `dist-extension/` (Firefox gets `manifest.firefox.json`).
  - The Chromium manifest carries a public `key`, so the extension has the fixed ID `ekgokdfonnanalalhlgnfoklljdfcmgk`. The private key isn't needed to load it and isn't in the repository. Firefox uses the ID `companion@thedownloader.dev`.
- **The connector is the app's own binary.** When a browser starts it with an extension origin (Chromium) or a registration path and extension ID (Firefox), `run()` takes the connector path before any window exists. It reads one message, passes it to the running app, writes the answer and exits. If the app isn't running, a "send" starts it, detached from the browser; a "ping" only reports that it isn't running.
- **Connector to app:** loopback TCP on 127.0.0.1, on a random port, with a random 256-bit token. Both are written to `companion.json` in the app's data folder (mode 600) and removed on quit. A request without the token is refused.
- **What a request can do:** open the pick dialog with the page, its streams and the right-clicked address, all checked like the built-in browser's reports (http(s) only, classified, capped). Nothing downloads until the user chooses in the dialog.
- **Registration:** Settings → Browser extension → "Connect" writes `dev.thedownloader.companion.json`, naming only our extension (`allowed_origins` / `allowed_extensions`). It goes into each browser found:
  - macOS and Linux: the browser's `NativeMessagingHosts` folder;
  - Windows: an HKCU registry key pointing at the file, written with `reg.exe`, untested here.

  "Disconnect" removes only that file or key. Other extensions' registrations are never touched.

  The path registered is the app's binary, or on Linux the `.AppImage` file itself (its binary lives in a temporary mount). The app refuses to register from a temporary place, a mounted disk image or a translocated app, where another program could later sit at that path, and asks the user to move the app first. At start-up, release builds point registrations that name another copy of the app at this one (only the app's own registration, only in browsers it is connected to).
- **Getting the extension:** for now "Show the extension folder" (bundled with the app as a resource), then "Load unpacked" or "Load Temporary Add-on". Publishing to the stores gives the extension a store-assigned ID, which must then be added to the registration.

## Consequences

- ➕ Download from the browser people already use. The extension's sign-ins don't need sharing: the app's "Sign-ins for downloads" setting can already read that browser's cookies for yt-dlp.
- ➕ Only our extension can start the connector. The token keeps other local programs from opening dialogs; a same-user program could read the token, but could only do what the extension can, which is open a dialog.
- ➕ Tested:
  - Rust unit tests: framing (size cap), request parsing, browser-launch detection, registrations (only our extension, other hosts untouched), and the listener with the connector (token required, mode 600, stale endpoint = not running);
  - real Chrome (`npm run test:extension`, also in CI on Linux): the fixed ID, detection (stream and file kept, segment skipped, new page resets the list), classification, and native messaging to the real binary in connector mode, registered in a throwaway profile;
  - end to end on macOS: Chrome with the extension → connector → the running app, which received the page with its stream and opened the pick dialog.
- ➖ The extension needs "all sites" access to see network requests, which browsers show as a strong warning. The README explains it reads addresses only.
- ➖ Not in the stores yet: loading it unpacked is a developer-mode step.
- ➖ Firefox, Edge and Brave, and Windows and Linux, are untested by hand. Starting the app from a send was tested only as far as the "not running" path, because a development build has no bundled UI to start.
- ➖ The extension finds what the network shows. `blob:` and MediaSource tricks inside the page (ADR-0009, ADR-0010) remain features of the built-in browser.
