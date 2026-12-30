# ADR-0018: Releases on GitHub, and a notice when a new version is out

- Status: accepted (2026-12-30)

## Context

The owner decided on 2026-12-30:

- **Name:** "The Downloader", with the bundle id `dev.thedownloader.desktop`. The id is now fixed: changing it would move the app's data folder, the saved Safe Browsing key and the browser extension's registration.
- **Distribution:** GitHub Releases only. No app stores: the Mac App Store refuses apps that download from video sites (guideline 5.2.3) or download programs at run time. The Microsoft Store's rules for downloaders are unclear.
- **Tools:** downloaded on first run, as before (ADR-0007). No offline installer.
- **Updates:** a notice now. Signed automatic updates (`tauri-plugin-updater`) come later, once builds are code-signed, because they need their own signing key kept safe for the life of the app.

The weekly yt-dlp update (ADR-0007) already covers most of what breaks when sites change, so app updates are less urgent than in most apps. People still need to hear about fixes and new versions.

## Decision

**Releases.** A `v1.2.3` tag runs `release.yml`:

1. A check job refuses the release unless the tag is a plain version (no `-rc`) equal to `version` in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
2. The builds are attached to a **draft** release, as before.
3. A last job adds `SHA256SUMS.txt` with the SHA-256 of every file.

The owner publishes the draft by hand.

**The notice** (`appupdate.rs`):

- About 20 s after start-up, then once a day while the app runs, the app sends `HEAD https://github.com/the-coder-james/the-downloader/releases/latest` without following redirects.
  - GitHub redirects that address to the newest published release that isn't a pre-release. With none published, it redirects to the release list.
  - This page isn't covered by GitHub's API limit (60 requests an hour per address, soon used up on shared networks), and the answer has no body to parse.
- A version is offered only when all of these hold:
  - the redirect goes to `https://github.com/the-coder-james/the-downloader/releases/tag/<tag>`, with nothing after the tag and no query;
  - the tag is a plain `1.2.3` or `v1.2.3`;
  - the version is newer than the running one.
- The app builds the release page address itself from that tag.
  - The UI never receives an address to open: `open_app_update` opens the one Rust holds.
- What the check found is kept in memory only. The UI asks for it at start-up (`app_update_status`) and gets every later result through the `app-update` event.
- A notification ("The Downloader 0.2.0 is available", with "Open the release page") is shown **once per version**. The last version announced is kept in the window's local storage.
- Settings → App version shows the running version, what the last check found, "Check now" and the release page button.
- Setting "Tell me when a new version of The Downloader is out" (`checkAppUpdates`), on by default. Off means the app never contacts GitHub for this. "Check now" still works when asked.
- Nothing is downloaded or installed. The user downloads the new installer from the release page.

## Consequences

- ➕ Users hear about new versions without the app downloading or running anything.
- ➕ No API limits, no tokens, no JSON parsing of a third-party answer. A wrong or hostile redirect can only lead to "nothing newer".
- ➕ A release whose tag doesn't match the app's version can't be published by mistake, so a new copy never calls itself out of date.
- ➖ Updating takes a few clicks: download, install over the old copy.
- ➖ The check tells GitHub the app's version (in the User-Agent) and the user's IP address once a day. It can be switched off.
- ➖ If the repository is renamed or moved, GitHub's redirect points elsewhere and the notice stops offering versions. `REPO` in `appupdate.rs` must change with it.
- Later: once builds are signed, the Tauri updater can replace the notice with an "Install and restart" button, using the same Releases page (`latest.json`) and a separate updater key.
