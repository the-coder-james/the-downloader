# ADR-0009: Saving whole-file blobs from the page

- Status: accepted (2026-12-24).

## Context

Some players hold the whole video in memory as one `Blob` and play it from a `blob:` URL: small sites, editors, or players that decrypt nothing but fetch the file with custom code. There is no stream address for yt-dlp, and a `blob:` URL can only be read inside the page that made it. The only way to save the video is for the page to hand over the bytes.

This is the first time a remote page writes data into the app, so the design is about limiting what a hostile page can do with it.

## Decision

- **The user starts it.** When a picked video plays a whole-file Blob (`URL.createObjectURL` on a `video/*` or `audio/*` Blob, as opposed to a MediaSource), the pick dialog offers "Save it from the page". Only the app's own window can call `blob_save`.
- **One-time token, one tab.** `blob_save` creates a transfer with a random token, tied to the tab the video was picked in, and adds a job to Downloads. The app then calls `window.__tdlPull(token, url)` in that tab (a non-writable function the detector defines).
- **Only the blob's own origin hears it.** A `blob:` URL carries its creator's origin. The top frame walks the frame tree and posts the request with that `targetOrigin`, so frames of other origins (ads, widgets) never receive the token. The frame that made the blob sends it; other frames ignore the request.
- **Checked on arrival** (`blobsave.rs`): chunks are raw bytes of at most 8 MiB, in order, from the right tab with the right token, up to the size announced first and never over 4 GB. Anything else ends the transfer and fails the job.
- **Media only.** The first bytes must be a known container (MP4/MOV/M4A, WebM/MKV, Ogg, FLV, MPEG-TS, MP3, FLAC, WAV, AVI). The extension comes from those bytes, never from the page, so a page can't save an executable or a script under any name.
- **No surprises on disk.** The file is written as `.tdl-<token>.part` in the download folder and renamed to `<cleaned title> [blob].<ext>` when complete, never overwriting a file. Failed, cancelled or stalled transfers (no data for 60 s) are deleted.
- **Both IPC paths.** Pages usually send raw bytes over Tauri's custom protocol; when a page's CSP blocks that, Tauri falls back to `postMessage` and the bytes arrive as a JSON array, which is accepted with the same limits.

## Consequences

- ➕ Videos with no stream address at all can be saved, with nothing installed beyond the app.
- ➕ The browser capability grows by two commands (`blob_chunk`, `blob_done`), both useless without a token the user caused to exist.
- ➕ Tested: Rust unit tests for every refusal, a headless-Chrome test that a cross-origin iframe sends its blob in order and that a frame of another origin never sees the token (the test fails if the relay goes back to `'*'`), and a real-app run on macOS.
- ➖ The page decides what bytes it sends. A hostile page the user asked to save from can hand over a different (but media-shaped) file. That is the same trust as downloading any file from that site.
- ➖ A page script in the frame that made the blob could read the token (for example by wrapping Tauri's `invoke`). It could only send to this transfer, which it is the source of anyway.
- ➖ Blobs the page has revoked and let go of can't be read; the job fails with the browser's error.
- ➖ MediaSource players (most streaming sites) are not covered: their data comes from a manifest (yt-dlp) or needs MSE recording (roadmap).
