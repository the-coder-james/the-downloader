# ADR-0007: Download the tools on first run, verified by checksum

- Status: accepted (2026-12-23)

## Context

yt-dlp and ffmpeg are required, and Deno is needed for YouTube. Asking users to install them with a package manager loses most people, and yt-dlp goes stale within weeks. The alternatives were to bundle the tools in the installer as Tauri sidecars, or to have the app download them on first run.

## Decision

The app downloads them on first run, after asking, into `<app data>/bin`:

| Tool | Source | Checksum |
|---|---|---|
| yt-dlp | `github.com/yt-dlp/yt-dlp` releases (standalone binary per OS/CPU) | `SHA2-256SUMS` from the same release |
| ffmpeg + ffprobe, Windows/Linux | `github.com/yt-dlp/FFmpeg-Builds`, tag `latest` (GPL builds) | `checksums.sha256` from the same tag |
| ffmpeg + ffprobe, macOS | `ffmpeg.martin-riedl.de`, release channel (separate zips) | `<file>.sha256` next to each file |
| Deno | `github.com/denoland/deno` releases | `<file>.sha256sum` next to each file |

Rules:

- Every "latest" link is first resolved to its versioned URL by following redirects on the same host. The file and its checksum always come from that one release, even if a new release appears meanwhile.
- The file is hashed while it downloads, then compared with the published SHA-256. On a mismatch nothing is installed.
- Only the wanted executables are taken from archives, by file name, so paths inside an archive cannot write elsewhere.
- Binaries are prepared in a staging folder and then moved into place. A running binary is renamed aside first, which Windows allows.
- `manifest.json` records the asset hashes. An update check compares the published hashes with the recorded ones, so nothing is downloaded until an update exists.
- Lookup order everywhere: custom path from Settings → the app's copy → `PATH` → known folders. Child processes get the app's folder first on `PATH`, so yt-dlp finds the app's Deno and ffprobe.
- The app's yt-dlp is checked weekly and updated automatically when no download is running (can be switched off). ffmpeg and Deno update only when the user asks.

## Consequences

- ➕ A fresh machine works after one click; yt-dlp stays current without app releases.
- ➕ Installers stay small, and the app doesn't redistribute GPL ffmpeg itself.
- ➖ First run needs internet and 100–200 MB.
- ➖ Checksums published next to a download protect against corruption and mirror mistakes, not against a compromised release host. The sources are the projects' official channels (and, for macOS ffmpeg, a long-standing builder that publishes checksums). Signature checking (yt-dlp publishes GPG signatures) is a possible later step.
- ➖ Relies on third-party URL layouts. `has_assets_for_every_desktop_target` covers the mapping in unit tests, and `real_tool_downloads` (ignored by default; it uses the network) checks the live sources.
