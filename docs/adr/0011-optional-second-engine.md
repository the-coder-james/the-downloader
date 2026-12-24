# ADR-0011: N_m3u8DL-RE as an optional second engine

- Status: accepted (2026-12-24).

## Context

yt-dlp handles almost every HLS and DASH stream, but some it can't read: unusual playlist layouts, multi-period DASH, odd segment templates. N_m3u8DL-RE (MIT, by nilaoda) is a dedicated HLS/DASH/MSS downloader that copes with many of those. It also has options to decrypt streams with keys the user supplies, which The Downloader must never use.

## Decision

- **Optional and on request.** N_m3u8DL-RE is a fourth managed tool (Settings → Tools). It is not part of the first-run setup. It is offered only where yt-dlp failed on a stream address: in the pick dialog for an HLS/DASH/MSS source, and on the Link screen for a `.m3u8`/`.mpd` link. There it reads "Try the other engine" and can install the tool on the spot.
- **Verified install.** Its release files carry a version and a date in their names, so the app looks up the latest release through the GitHub API (`releases/latest`). It takes this platform's file (glibc builds on Linux, not musl or Android), and only from `github.com/nilaoda/N_m3u8DL-RE/releases/download/`. It downloads it and checks it against the SHA-256 digest GitHub publishes for that file. A file with no digest is refused. `.tar.gz` archives are now unpacked too.
- **No decryption, and DRM refused before it runs.**
  - The app never passes any of its key options (`--key`, `--key-text-file`, `--custom-hls-key`, `--custom-hls-method`, `--decryption-*`); a unit test checks the command line.
  - N_m3u8DL-RE itself doesn't report DRM (it would quietly download encrypted data), so the app first reads the manifest itself, then the first four media playlists of an HLS master. It refuses:
    - DASH or Smooth Streaming with any `ContentProtection`/`Protection` element;
    - HLS keys with a SAMPLE-AES method or a key format other than `identity` (FairPlay, Widevine, PlayReady).
  - Plain AES-128 HLS with an ordinary key file is standard, not DRM, and yt-dlp handles it the same way.
- **How it runs:**
  - flags: `--auto-select` (best video and audio), `--disable-update-check`, `--no-log`, `--no-ansi-color`, `--write-meta-json false`;
  - the page's Referer and Origin are passed when known; with ffmpeg it muxes to MP4;
  - temporary files go to the app's cache folder and are removed afterwards; the result is `<title> [stream].mp4`, never overwriting a file;
  - its progress is a line redrawn in place, so the app reads raw output chunks and takes the latest "n/m p% downloaded/total" reading;
  - Cancel stops its process tree.
- **Environment.** It runs with `TERM=xterm-256color` and without `COLUMNS`/`LINES`. With `TERM=dumb` or a `COLUMNS` value, version 0.6.0 crashes while drawing its progress bar, after downloading.

## Consequences

- ➕ A second chance for streams yt-dlp can't read, with the same "no DRM" line held by the app itself, not left to the tool.
- ➕ Tested:
  - unit tests for the release pick (wrong platform, missing digest, foreign host), `.tar.gz` unpacking, DRM detection (DASH, Smooth, HLS FairPlay/Widevine/PlayReady/SAMPLE-AES vs AES-128), media playlist discovery, the command line, progress and error parsing;
  - a real install through the GitHub API (`cargo test -- --ignored real_nre_install`);
  - a real-app run on macOS with local HLS streams: the clear one saved as a complete MP4, and the protected one (FairPlay key only in the media playlist) refused before the tool ran.
- ➖ Always best quality: N_m3u8DL-RE selects streams with its own regular-expression syntax, which is not worth exposing for a fallback.
- ➖ Depends on GitHub's API for the lookup (60 requests an hour without a token: plenty for installs and update checks).
- ➖ Its console output is not a stable interface. Progress parsing may need care on upgrades, and the scripted run (`TDL_DEV_SCENARIO=nre`) should be repeated then.
