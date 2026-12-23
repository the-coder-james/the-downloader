# ADR-0003: Detect media with a script injected into every frame

- Status: accepted (2026-12-23)

## Context

`blob:` videos are fed by network requests the page makes. Tauri's system webviews expose no request-inspection API, and a TLS-intercepting proxy would need a root certificate on the user's machine.

## Decision

Inject `detector.js` with `initialization_script_for_all_frames`. It runs before page scripts and:

- wraps `fetch` and `XMLHttpRequest.open`, and reads Resource Timing entries;
- classifies media by extension and `Content-Type` (HLS, DASH, ISM, files) and skips segments;
- watches media element events, `URL.createObjectURL(MediaSource)` and EME calls;
- shows a "Download this video" button over the hovered `<video>`;
- reports to Rust through `report_media`; subframes relay through `postMessage` to the top frame.

## Consequences

- ➕ The same code on all three OSes, no certificates, no page changes.
- ➕ Knows which frame and player a stream belongs to, which plain network capture does not.
- ➖ Misses requests from workers and data that never appears as a media URL. Fallbacks: probe the page URL with yt-dlp; MSE recording in phase 3.
- ➖ Pages can detect or undo the hooks. Acceptable: this only affects that page's detection.
- ➖ Reports come from untrusted code and must be validated (they are; see ADR-0006).
