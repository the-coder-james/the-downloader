# ADR-0002: yt-dlp + ffmpeg, called as child processes

- Status: accepted (2026-12-23)

## Context

The app needs to download progressive files, HLS, DASH and Smooth Streaming, and handle the many sites whose video URLs come from private APIs. Writing extractors is a never-ending job.

## Decision

Use yt-dlp as the only download engine for now, with ffmpeg for merging and conversion. Run them as child processes and talk to them only through machine-readable output (`-J`, `--progress-template`, `--print`) with `--ignore-config`.

## Consequences

- ➕ 1,800+ site extractors and a generic extractor; HLS/DASH/ISM; cookies; live streams; quick fixes when sites change.
- ➕ yt-dlp can be updated without an app release (`yt-dlp -U`, managed in phase 1).
- ➕ A crash or hang in yt-dlp cannot take the app down; cancel means killing the process.
- ➖ Users must install yt-dlp and ffmpeg until phase 1 adds managed downloads.
- ➖ YouTube needs a JavaScript runtime (Deno) alongside yt-dlp.
- ➖ The output format must be watched across yt-dlp versions (unit tests cover the parser).
- Licensing: yt-dlp is Unlicense; ffmpeg builds are LGPL or GPL. Ship an LGPL build, or fetch it on first run, according to the app's own licence (open question in the roadmap).
