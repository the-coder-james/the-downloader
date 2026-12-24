# The Downloader browser extension

Finds videos on the page you're on (by watching the page's network requests, read-only) and sends them to The Downloader app, which opens its pick dialog. Works in Chrome, Edge, Brave and other Chromium browsers, and Firefox.

## Install (development)

1. In The Downloader: Settings → Browser extension → **Connect all browsers**. This registers the app with each browser it finds (ADR-0016).
2. Chromium browsers: open `chrome://extensions`, turn on Developer mode, **Load unpacked**, and choose this `extension` folder. The manifest's `key` gives it the fixed ID `ekgokdfonnanalalhlgnfoklljdfcmgk`, which the registration names.
3. Firefox: run `npm run build:extension`, then open `about:debugging` → This Firefox → **Load Temporary Add-on** and choose `dist-extension/firefox/manifest.json`. Its ID is `companion@thedownloader.dev`.

## Languages

English and Japanese, from `_locales/` (the browser's language decides). Add a message to both `messages.json` files; `npm run test:i18n` checks they match and are all used.

## Permissions

- `webRequest` + all sites: to see the streams a page loads (it only reads request addresses and their content type; it never blocks or changes anything).
- `nativeMessaging`: to talk to the app.
- `contextMenus`, `activeTab`, `storage`: the right-click menu, the current tab's address and title when you send, and the per-tab list.

## Publishing

The Chrome Web Store gives an extension its own ID. When publishing, add that ID to `allowed_origins` in `companion.rs` (`manifest_json`) so the app accepts it too.
