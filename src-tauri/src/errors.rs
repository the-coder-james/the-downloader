//! Turns yt-dlp's error lines into advice a person can act on. The original
//! text is always kept as "details".

/// (patterns, any of which matches case-insensitively; advice)
const RULES: &[(&[&str], &str)] = &[
    (
        &["no supported javascript runtime", "javascript runtime", "challenge solving failed", "js challenge"],
        "This site needs a JavaScript runtime (Deno). Install it from Settings → Tools.",
    ),
    (
        &["ffmpeg is not installed", "ffmpeg not found", "ffprobe and ffmpeg not found", "ffprobe/avprobe and ffmpeg/avconv not found"],
        "ffmpeg is missing, so video and audio can't be joined. Install it from Settings → Tools.",
    ),
    (
        &["sign in to confirm", "login required", "log in to", "this video is private", "members-only", "join this channel", "account cookies", "use --cookies", "authentication"],
        "This video needs you to be signed in. Sign in on the site in the built-in browser, make sure Settings → \"Sign-ins for downloads\" uses the built-in browser, then try again.",
    ),
    (
        &["available in your country", "geo restricted", "geo-restricted", "not available from your location", "georestricted"],
        "This video is not available in your country.",
    ),
    (
        &["drm protected", "drm-protected", "has drm", "drm content", "widevine", "playready", "fairplay"],
        "This video is DRM-protected. The Downloader does not remove DRM, so it can't be saved.",
    ),
    (
        &["http error 403", "403: forbidden", "403 forbidden"],
        "The site refused the download (403). The link may have expired or may need a sign-in: open the page again, play the video, and retry.",
    ),
    (
        &["http error 404", "404: not found", "404 not found"],
        "Not found (404). The link has expired or the video was removed.",
    ),
    (
        &["http error 429", "too many requests", "rate-limit", "rate limit"],
        "The site is limiting requests (429). Wait a few minutes and try again.",
    ),
    (
        &["unsupported url"],
        "yt-dlp doesn't recognise this address. Open it in the built-in browser, play the video and click \"Download this video\" on it.",
    ),
    (
        &["requested format is not available", "requested formats are incompatible"],
        "That quality isn't available for this video. Pick another quality or \"Best\".",
    ),
    (
        &["video unavailable", "this video has been removed", "this video is no longer available", "has been terminated"],
        "This video is no longer available.",
    ),
    (
        &["this live event will begin", "premieres in", "live event will begin"],
        "This live stream hasn't started yet.",
    ),
    (
        &["no space left on device", "disk full", "not enough space"],
        "The disk is full. Free some space or choose another download folder.",
    ),
    (
        &["permission denied", "access is denied", "read-only file system"],
        "The app can't write to the download folder. Choose another folder in Settings.",
    ),
    (
        &["unable to extract", "signature extraction failed", "nsig extraction failed", "please report this issue", "update to the latest version", "confirm you are on the latest version"],
        "yt-dlp couldn't read this site. The site has probably changed: update yt-dlp in Settings → Tools and try again.",
    ),
    (
        &["timed out", "connection reset", "temporary failure in name resolution", "name or service not known", "network is unreachable", "getaddrinfo failed", "connection refused", "unable to download webpage"],
        "Network problem. Check your connection and try again.",
    ),
];

/// Advice for an error line, if one is known.
pub fn explain(raw: &str) -> Option<&'static str> {
    let lower = raw.to_ascii_lowercase();
    RULES
        .iter()
        .find(|(patterns, _)| patterns.iter().any(|p| lower.contains(p)))
        .map(|(_, advice)| *advice)
}

/// Strips yt-dlp's "ERROR: [extractor] id: " prefix.
pub fn clean(raw: &str) -> String {
    let s = raw.trim().trim_start_matches("ERROR:").trim();
    s.to_string()
}

/// "Advice\n\nyt-dlp said: raw", or just the raw text when there is no advice.
pub fn describe(raw: &str) -> String {
    let raw = clean(raw);
    match explain(&raw) {
        Some(advice) => format!("{advice}\n\nyt-dlp said: {raw}"),
        None => raw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_common_errors() {
        let cases = [
            ("ERROR: [generic] Unable to download webpage: HTTP Error 403: Forbidden", "403"),
            ("ERROR: unable to download video data: HTTP Error 404: Not Found", "404"),
            ("ERROR: Unsupported URL: https://example.com/", "recognise"),
            ("ERROR: [youtube] abc: Sign in to confirm you're not a bot", "signed in"),
            ("ERROR: [vimeo] 1: The uploader has not made this video available in your country", "country"),
            ("ERROR: [youtube] x: nsig extraction failed: some n function", "update yt-dlp"),
            ("ERROR: Requested format is not available. Use --list-formats", "quality"),
            ("ERROR: Postprocessing: ffprobe and ffmpeg not found", "ffmpeg is missing"),
            ("ERROR: [Errno 28] No space left on device", "disk is full"),
            ("ERROR: This video is DRM protected", "DRM"),
            ("ERROR: <urlopen error [Errno 8] nodename nor servname provided, or not known> Temporary failure in name resolution", "Network"),
        ];
        for (raw, expect) in cases {
            let advice = explain(raw).unwrap_or_else(|| panic!("no advice for {raw}"));
            assert!(advice.contains(expect), "{raw} -> {advice}");
        }
    }

    #[test]
    fn keeps_unknown_errors_as_they_are() {
        assert_eq!(explain("ERROR: something new"), None);
        assert_eq!(describe("ERROR: something new"), "something new");
        assert!(describe("HTTP Error 404: Not Found").ends_with("yt-dlp said: HTTP Error 404: Not Found"));
    }
}
