//! Optional Google Safe Browsing check for the built-in browser (ADR-0014).
//!
//! Off by default. It needs the user's own API key (Google's Safe Browsing
//! API is for non-commercial use), which is kept in the system's credential
//! store (macOS Keychain, Windows Credential Manager, Secret Service on Linux),
//! never in settings.json, and never sent back to the UI.
//!
//! Uses the v5 `hashes:search` method, which keeps addresses private: the app
//! computes the Safe Browsing expressions of a page address (host suffixes ×
//! path prefixes), hashes them with SHA-256, and sends only the first 4 bytes
//! of each hash. Google answers with the full hashes that start with those
//! prefixes; the app compares them locally. Google never receives the address.
//!
//! Verdicts are cached for the duration the server gives, and an "unsafe"
//! verdict is never used after 30 minutes (the API terms).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

const API: &str = "https://safebrowsing.googleapis.com/v5/hashes:search";
const KEYRING_SERVICE: &str = "dev.thedownloader.desktop";
const KEYRING_USER: &str = "google-safe-browsing-api-key";
/// The terms: don't treat an address as unsafe on information older than this.
const MAX_UNSAFE_AGE: Duration = Duration::from_secs(30 * 60);
const MAX_SAFE_AGE: Duration = Duration::from_secs(24 * 3600);

// ---------------------------------------------------------------- expressions

fn unescape_fully(s: &str) -> String {
    let mut current = s.to_string();
    for _ in 0..8 {
        let decoded = percent_decode(&current);
        if decoded == current {
            break;
        }
        current = decoded;
    }
    current
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Escapes characters <= 0x20, >= 0x7f, '#' and '%' (the Safe Browsing rule).
fn sb_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b <= 0x20 || b >= 0x7f || b == b'#' || b == b'%' {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
    out
}

/// Resolves "." and ".." segments and collapses repeated slashes.
fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let trailing = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let mut out = format!("/{}", parts.join("/"));
    if trailing && out != "/" {
        out.push('/');
    }
    out
}

/// The canonical host and path(+query) of an address, or None for addresses
/// Safe Browsing doesn't cover (not http/https, no host).
pub fn canonicalize(url: &Url) -> Option<(String, String, Option<String>)> {
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_matches(['[', ']']);
    let host = unescape_fully(host).to_ascii_lowercase();
    let host: String = host.split('.').filter(|p| !p.is_empty()).collect::<Vec<_>>().join(".");
    if host.is_empty() {
        return None;
    }
    let path = normalize_path(&unescape_fully(url.path()));
    let query = url.query().map(|q| sb_escape(&unescape_fully(q)));
    Some((sb_escape(&host), sb_escape(&path), query))
}

/// The host-suffix / path-prefix expressions to look up (at most 30):
/// the exact host and up to 4 suffixes made from its last 5 components
/// (never the bare top-level domain; IP addresses only exactly), times the
/// exact path with and without the query, and up to 4 prefixes from "/".
pub fn expressions(url: &Url) -> Vec<String> {
    let Some((host, path, query)) = canonicalize(url) else { return vec![] };
    let mut hosts = vec![host.clone()];
    if host.parse::<std::net::IpAddr>().is_err() {
        let parts: Vec<&str> = host.split('.').collect();
        let last5 = &parts[parts.len().saturating_sub(5)..];
        for start in 0..last5.len().saturating_sub(1) {
            let h = last5[start..].join(".");
            if !hosts.contains(&h) && hosts.len() < 5 {
                hosts.push(h);
            }
        }
    }
    let mut paths: Vec<String> = Vec::new();
    if let Some(q) = &query {
        paths.push(format!("{path}?{q}"));
    }
    paths.push(path.clone());
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let mut prefix = String::from("/");
    let mut prefixes = vec![prefix.clone()];
    // Directories only (not the last segment, which is the exact path).
    for seg in segments.iter().take(segments.len().saturating_sub(1)) {
        if prefixes.len() >= 4 {
            break;
        }
        prefix.push_str(seg);
        prefix.push('/');
        prefixes.push(prefix.clone());
    }
    for p in prefixes {
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    let mut out = Vec::new();
    for h in &hosts {
        for p in &paths {
            out.push(format!("{h}{p}"));
        }
    }
    out.truncate(30);
    out
}

pub fn full_hash(expr: &str) -> [u8; 32] {
    Sha256::digest(expr.as_bytes()).into()
}

// ---------------------------------------------------------------- response

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SearchResponse {
    #[serde(default)]
    full_hashes: Vec<FullHash>,
    #[serde(default)]
    cache_duration: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FullHash {
    full_hash: String,
    #[serde(default)]
    full_hash_details: Vec<FullHashDetail>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FullHashDetail {
    threat_type: String,
    #[serde(default)]
    attributes: Vec<String>,
}

const THREATS: &[&str] = &["MALWARE", "SOCIAL_ENGINEERING", "UNWANTED_SOFTWARE", "POTENTIALLY_HARMFUL_APPLICATION"];

/// The threats in a response for our full hashes, and how long it may be
/// cached. Details with unknown values, CANARY (not for enforcement) or
/// FRAME_ONLY (we only check top-level pages) are ignored.
pub fn parse_response(json: &str, ours: &[[u8; 32]]) -> Result<(Vec<String>, Duration), String> {
    let r: SearchResponse = serde_json::from_str(json).map_err(|e| format!("Unexpected Safe Browsing answer: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut threats = Vec::new();
    for fh in r.full_hashes {
        let Ok(bytes) = b64.decode(&fh.full_hash) else { continue };
        if bytes.len() != 32 || !ours.iter().any(|h| h[..] == bytes[..]) {
            continue;
        }
        for d in fh.full_hash_details {
            let attrs_ok = d.attributes.iter().all(|a| a != "THREAT_ATTRIBUTE_UNSPECIFIED")
                && !d.attributes.iter().any(|a| a == "CANARY" || a == "FRAME_ONLY");
            if attrs_ok && THREATS.contains(&d.threat_type.as_str()) && !threats.contains(&d.threat_type) {
                threats.push(d.threat_type);
            }
        }
    }
    let cache = r
        .cache_duration
        .as_deref()
        .and_then(|d| d.strip_suffix('s'))
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(Duration::from_secs_f64)
        .unwrap_or(Duration::from_secs(300));
    Ok((threats, cache))
}

/// Plain words for a threat type, for the warning page.
pub fn describe(threat: &str) -> &'static str {
    match threat {
        "SOCIAL_ENGINEERING" => "a deceptive site (phishing)",
        "MALWARE" => "a site that spreads malware",
        "UNWANTED_SOFTWARE" => "a site that pushes unwanted software",
        _ => "a harmful site",
    }
}

/// `describe` in Japanese.
pub fn describe_ja(threat: &str) -> &'static str {
    match threat {
        "SOCIAL_ENGINEERING" => "詐欺サイト（フィッシング）",
        "MALWARE" => "マルウェアを広めるサイト",
        "UNWANTED_SOFTWARE" => "不要なソフトウェアを押し付けるサイト",
        _ => "有害なサイト",
    }
}

// ---------------------------------------------------------------- key storage

/// Sets up the system's credential store once: Keychain on macOS, Credential
/// Manager on Windows, Secret Service on Linux (keyring-core and its stores).
fn credential_store() -> Result<(), String> {
    static READY: std::sync::LazyLock<Result<(), String>> = std::sync::LazyLock::new(|| {
        #[cfg(target_os = "macos")]
        let store = apple_native_keyring_store::keychain::Store::new();
        #[cfg(windows)]
        let store = windows_native_keyring_store::Store::new();
        #[cfg(target_os = "linux")]
        let store = zbus_secret_service_keyring_store::Store::new();
        let store = store.map_err(|e| e.to_string())?;
        keyring_core::set_default_store(store);
        Ok(())
    });
    READY.clone()
}

fn entry() -> Result<keyring_core::Entry, String> {
    credential_store()
        .and_then(|()| keyring_core::Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|e| e.to_string()))
        .map_err(|e| format!("The system's credential store is not available: {e}"))
}

/// A Google API key looks like "AIza" + 35 characters; accept that shape
/// loosely (letters, digits, - and _), so a typo is caught before saving.
pub fn valid_key(key: &str) -> bool {
    (30..=100).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

// ---------------------------------------------------------------- checker

#[derive(Default)]
pub struct Checker {
    /// The key, read from the credential store once per run (None: not loaded).
    key: Mutex<Option<Option<String>>>,
    /// Verdict per canonical "host/path?query": (threats, valid until).
    cache: Mutex<HashMap<String, (Vec<String>, Instant)>>,
    last_error: Mutex<Option<String>>,
}

impl Checker {
    fn stored_key(&self) -> Option<String> {
        let mut k = self.key.lock().unwrap();
        if k.is_none() {
            *k = Some(entry().ok().and_then(|e| e.get_password().ok()));
        }
        k.clone().flatten()
    }

    pub fn has_key(&self) -> bool {
        self.stored_key().is_some()
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().unwrap().clone()
    }

    /// Checks the key works with Google, then saves it in the credential store.
    pub async fn set_key(&self, key: &str) -> Result<(), String> {
        let key = key.trim();
        if !valid_key(key) {
            return Err("That doesn't look like a Google API key.".into());
        }
        // A harmless lookup proves the key is accepted for this API.
        let probe = Url::parse("https://example.com/").expect("valid");
        Self::lookup(key, &probe).await?;
        entry()?.set_password(key).map_err(|e| format!("Could not save the key in the system's credential store: {e}"))?;
        *self.key.lock().unwrap() = Some(Some(key.to_string()));
        *self.last_error.lock().unwrap() = None;
        self.cache.lock().unwrap().clear();
        Ok(())
    }

    pub fn clear_key(&self) -> Result<(), String> {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => {}
            Err(e) => return Err(format!("Could not remove the key: {e}")),
        }
        *self.key.lock().unwrap() = Some(None);
        self.cache.lock().unwrap().clear();
        Ok(())
    }

    fn cache_key(url: &Url) -> Option<String> {
        canonicalize(url).map(|(h, p, q)| format!("{h}{p}{}", q.map(|q| format!("?{q}")).unwrap_or_default()))
    }

    /// A cached verdict, if any (unsafe verdicts only while fresh).
    pub fn cached(&self, url: &Url) -> Option<Vec<String>> {
        let key = Self::cache_key(url)?;
        let cache = self.cache.lock().unwrap();
        cache.get(&key).filter(|(_, until)| *until > Instant::now()).map(|(t, _)| t.clone())
    }

    async fn lookup(key: &str, url: &Url) -> Result<(Vec<String>, Duration), String> {
        let exprs = expressions(url);
        if exprs.is_empty() {
            return Ok((vec![], MAX_SAFE_AGE));
        }
        let hashes: Vec<[u8; 32]> = exprs.iter().map(|e| full_hash(e)).collect();
        let b64 = base64::engine::general_purpose::STANDARD;
        let mut prefixes: Vec<String> = hashes.iter().map(|h| b64.encode(&h[..4])).collect();
        prefixes.sort();
        prefixes.dedup();
        let mut req = Url::parse(API).expect("valid");
        {
            let mut q = req.query_pairs_mut();
            q.append_pair("key", key);
            q.append_pair("alt", "json");
            for p in &prefixes {
                q.append_pair("hashPrefixes", p);
            }
        }
        let client = reqwest::Client::builder()
            .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client.get(req).send().await.map_err(|e| format!("Safe Browsing could not be reached: {}", e.without_url()))?;
        let status = resp.status();
        let body = resp.text().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            // Google's error JSON has a readable message; never echo the request URL (it holds the key).
            let msg = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
                .unwrap_or_else(|| status.to_string());
            return Err(format!("Safe Browsing refused the request: {msg}"));
        }
        parse_response(&body, &hashes)
    }

    /// Asks Google about a page address (unless cached). Returns its threats.
    pub async fn check(&self, url: &Url) -> Result<Vec<String>, String> {
        if let Some(t) = self.cached(url) {
            return Ok(t);
        }
        let key = self.stored_key().ok_or("No Safe Browsing API key is saved")?;
        let result = Self::lookup(&key, url).await;
        match &result {
            Ok((threats, duration)) => {
                let keep = if threats.is_empty() { (*duration).min(MAX_SAFE_AGE) } else { (*duration).min(MAX_UNSAFE_AGE) };
                if let Some(k) = Self::cache_key(url) {
                    self.cache.lock().unwrap().insert(k, (threats.clone(), Instant::now() + keep));
                }
                *self.last_error.lock().unwrap() = None;
            }
            Err(e) => *self.last_error.lock().unwrap() = Some(e.clone()),
        }
        result.map(|(t, _)| t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exprs(u: &str) -> Vec<String> {
        expressions(&Url::parse(u).unwrap())
    }

    /// The examples from Google's Safe Browsing documentation.
    #[test]
    fn makes_the_documented_expressions() {
        let mut e = exprs("http://a.b.c/1/2.html?param=1");
        e.sort();
        let mut want = vec![
            "a.b.c/1/2.html?param=1", "a.b.c/1/2.html", "a.b.c/", "a.b.c/1/",
            "b.c/1/2.html?param=1", "b.c/1/2.html", "b.c/", "b.c/1/",
        ];
        want.sort();
        assert_eq!(e, want);

        let mut e = exprs("http://a.b.c.d.e.f.g/1.html");
        e.sort();
        let mut want = vec![
            "a.b.c.d.e.f.g/1.html", "a.b.c.d.e.f.g/",
            "c.d.e.f.g/1.html", "c.d.e.f.g/", "d.e.f.g/1.html", "d.e.f.g/",
            "e.f.g/1.html", "e.f.g/", "f.g/1.html", "f.g/",
        ];
        want.sort();
        assert_eq!(e, want);

        let mut e = exprs("http://1.2.3.4/1/");
        e.sort();
        assert_eq!(e, vec!["1.2.3.4/", "1.2.3.4/1/"]);
        assert!(exprs("ftp://a.b/x").is_empty());
        assert!(exprs("http://a.b.c.d.e.f.g.h/1/2/3/4/5/6/7.html?q").len() <= 30);
    }

    #[test]
    fn canonicalizes() {
        let c = |u: &str| canonicalize(&Url::parse(u).unwrap()).map(|(h, p, q)| format!("{h}{p}{}", q.map(|q| format!("?{q}")).unwrap_or_default()));
        assert_eq!(c("http://www.GOOgle.com/").as_deref(), Some("www.google.com/"));
        assert_eq!(c("http://www.google.com/blah/..").as_deref(), Some("www.google.com/"));
        assert_eq!(c("http://www.google.com/a/./b//c").as_deref(), Some("www.google.com/a/b/c"));
        assert_eq!(c("http://www.google.com/%25%32%35").as_deref(), Some("www.google.com/%25"));
        assert_eq!(c("http://www.google.com/q?r?s").as_deref(), Some("www.google.com/q?r?s"));
        assert_eq!(c("http://evil.com/foo#bar#baz").as_deref(), Some("evil.com/foo"));
    }

    #[test]
    fn reads_responses() {
        let b64 = base64::engine::general_purpose::STANDARD;
        let ours = full_hash("evil.test/");
        let other = full_hash("other.test/");
        let json = format!(
            r#"{{"fullHashes":[
                {{"fullHash":"{}","fullHashDetails":[{{"threatType":"SOCIAL_ENGINEERING"}},{{"threatType":"MALWARE","attributes":["CANARY"]}}]}},
                {{"fullHash":"{}","fullHashDetails":[{{"threatType":"MALWARE"}}]}},
                {{"fullHash":"{}","fullHashDetails":[{{"threatType":"SOMETHING_NEW"}},{{"threatType":"MALWARE","attributes":["FRAME_ONLY"]}}]}}
            ],"cacheDuration":"300.5s"}}"#,
            b64.encode(ours),
            b64.encode(other),
            b64.encode(ours)
        );
        let (threats, cache) = parse_response(&json, &[ours]).unwrap();
        assert_eq!(threats, vec!["SOCIAL_ENGINEERING"], "canary, frame-only, unknown and other hashes ignored");
        assert_eq!(cache, Duration::from_secs_f64(300.5));
        let (none, _) = parse_response(r#"{"cacheDuration":"60s"}"#, &[ours]).unwrap();
        assert!(none.is_empty());
        assert!(parse_response("not json", &[ours]).is_err());
    }

    #[test]
    fn checks_key_shape() {
        assert!(valid_key("AIzaSyD-abcdefghijklmnopqrstuvwxyz01234"));
        assert!(!valid_key("short"));
        assert!(!valid_key("AIzaSy D-abcdefghijklmnopqrstuvwxyz0123"));
        assert!(!valid_key("AIzaSyD-abcdefghijklmnopqrstuvwxyz01234\n"));
    }

    /// With a real key in TDL_SAFE_BROWSING_KEY: Google's own test page is
    /// reported, a normal site isn't. `cargo test -- --ignored real_safe_browsing`.
    #[tokio::test]
    #[ignore = "needs a Google API key and the network"]
    async fn real_safe_browsing() {
        let Ok(key) = std::env::var("TDL_SAFE_BROWSING_KEY") else { return };
        let bad = Url::parse("https://testsafebrowsing.appspot.com/s/malware.html").unwrap();
        let (threats, _) = Checker::lookup(&key, &bad).await.unwrap();
        assert!(threats.contains(&"MALWARE".to_string()), "{threats:?}");
        let ok = Url::parse("https://example.com/").unwrap();
        assert!(Checker::lookup(&key, &ok).await.unwrap().0.is_empty());
    }

    /// A made-up key is refused by Google with a readable message, and the
    /// key never appears in it. Uses the network.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn real_bad_key_is_refused() {
        let fake = "AIzaSyD-not-a-real-key-0000000000000000";
        let err = Checker::lookup(fake, &Url::parse("https://example.com/").unwrap()).await.unwrap_err();
        println!("{err}");
        assert!(err.starts_with("Safe Browsing refused the request"));
        assert!(!err.contains(fake), "the key is never shown");
    }

    /// The system credential store round trip (writes and removes a test
    /// entry): `cargo test -- --ignored real_credential_store`.
    #[test]
    #[ignore = "writes to the system's credential store"]
    fn real_credential_store() {
        credential_store().unwrap();
        let e = keyring_core::Entry::new(KEYRING_SERVICE, "test-entry-please-ignore").unwrap();
        e.set_password("secret-value").unwrap();
        assert_eq!(e.get_password().unwrap(), "secret-value");
        e.delete_credential().unwrap();
        assert!(matches!(e.get_password(), Err(keyring_core::Error::NoEntry)));
    }
}
