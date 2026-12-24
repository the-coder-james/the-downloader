# ADR-0010: Recording from the player (MSE recording)

- Status: accepted (2026-12-24).

## Context

Most streaming players fill a `MediaSource` from a manifest (HLS, DASH) that the detector reports and yt-dlp downloads. Some don't expose one: segments arrive over a WebSocket, through custom fetch code, with signed addresses that only work inside the page, or the manifest is built in memory. For those, nothing outside the page can get the video. What the page does have is every buffer the player appends to its `SourceBuffer`s.

Recording those buffers must never become a way around DRM. An EME player appends encrypted data, and the key stays inside the browser's CDM.

## Decision

- **The user starts it.** When the picked video plays from a `MediaSource`, the pick dialog offers "Record from the player" below the normal sources, which stay the first choice. `mse_record_start` (app window only) creates a recording with a one-time token tied to the tab, adds a job, and calls `window.__tdlRecord(token, url)`. The request reaches only frames of the MediaSource's origin, as in ADR-0009.
- **What the detector keeps.** It wraps `MediaSource.prototype.addSourceBuffer` (and `ManagedMediaSource`, which WebKit uses) and `SourceBuffer.prototype.appendBuffer`. The player's own call always runs first, and nothing the wrapper does can make it fail. Per SourceBuffer it keeps the track number, the MIME type and the latest initialization segment (a few KB), so a recording can start after playback began. Appended data is copied only while a recording runs.
- **What it sends.** Each track's current init segment first, then every append, in order (`mse_chunk`: raw bytes, track and kind in headers, appends over 8 MiB split). It stops on `sourceended` (the player appended everything) or on "Stop and save", then calls `mse_end`.
- **DRM is refused twice.**
  - In the page: if the media element has `mediaKeys`, or fires `encrypted`, the recording ends with `drm` and sends nothing.
  - In Rust: an MP4 init segment with protection boxes (`encv`, `enca`, `sinf`, `tenc`, `pssh`), or a WebM one with content encryption, ends the recording, deletes what was written and fails the job with the DRM message. Nothing encrypted is ever written to disk.
- **Checked on arrival** (`mserec.rs`):
  - only from the right tab, with the right token;
  - each track must begin with an init segment of a known container (fragmented MP4 or WebM);
  - at most 4 tracks, 64 parts per track, 16 MiB per chunk and 16 GB in total.
- **Quality switches.** A different init segment on a track starts a new part. At the end, ffmpeg joins the parts (concat demuxer, `-c copy`), falling back to the biggest part, then muxes the tracks into `<title> [recorded].mp4` (`.webm`, or `.mkv` when mixed).
- **Never lost, never left behind.**
  - Data goes to a hidden `.tdl-rec-<token>` folder in the download folder.
  - If muxing fails or ffmpeg is missing, the tracks are moved to a visible "[recording parts]" folder.
  - A recording whose tab is closed is saved with what it has.
  - Leftover temporary files from a crash are removed at the next start; only exact `.tdl-rec-<32 hex>` and `.tdl-<32 hex>.part` names are touched.

## Consequences

- ➕ Videos with no usable address can still be saved, without any network tricks: the app records exactly what the user's player received.
- ➕ DRM stays out of reach. Encrypted streams are refused in the page and again in Rust, by looking at the data itself.
- ➕ Tested:
  - Rust unit tests: init and encryption detection, every refusal, cleanup, and a real H.264 + AAC recording with a quality switch, muxed by ffmpeg;
  - headless Chrome: a real VP9 MediaSource in a cross-origin iframe, init first, appends in order, end of stream, stop, EME refused, other origins never see the request;
  - a real-app run on macOS.
- ➖ It only gets what the player loads. The user has to play the video through, and seeking can leave gaps or repeats. Players that buffer ahead make this faster.
- ➖ The page decides what it appends. A hostile page can feed junk that looks like a stream, which is the same trust as downloading from that site.
- ➖ Wrapping `appendBuffer` adds a copy per append while recording, and a tiny check otherwise.
- ➖ Players that pass data in some other way (`SourceBuffer` subclasses that bypass the prototype, WebCodecs) are not covered.
