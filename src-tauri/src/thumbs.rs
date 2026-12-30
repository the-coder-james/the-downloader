//! Video thumbnails for the main window. They are fetched here, through the
//! app's own proxy (so the blocker, private DNS and the local-network rule
//! apply, as for the built-in browser), and handed to the UI as `data:`
//! URLs: the main window itself loads nothing from the internet.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;

use crate::state::Recover;

/// Bigger answers are not thumbnails.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const CACHED: usize = 300;
const AT_ONCE: usize = 6;

/// The image types the window shows.
fn image_type(content_type: &str) -> Option<&'static str> {
    let t = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match t.as_str() {
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/png" => Some("image/png"),
        "image/webp" => Some("image/webp"),
        "image/gif" => Some("image/gif"),
        "image/avif" => Some("image/avif"),
        _ => None,
    }
}

/// `data:` URL for the bytes of an image of `mime` type.
fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[derive(Default)]
struct Cache {
    urls: HashMap<String, String>,
    order: VecDeque<String>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The thumbnail at `url` as a `data:` URL.
pub async fn fetch(url: &str, proxy_port: u16) -> Result<String, String> {
    let url = crate::detect::clean_url(url).ok_or("not a web address")?;
    if let Some(hit) = cache().locked().urls.get(url.as_str()) {
        return Ok(hit.clone());
    }
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(AT_ONCE);
    let _turn = LIMIT.acquire().await.map_err(|e| e.to_string())?;

    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{proxy_port}")).map_err(|e| e.to_string())?;
            reqwest::Client::builder()
                .proxy(proxy)
                .user_agent("Mozilla/5.0 (compatible; TheDownloader)")
                .timeout(Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::limited(5))
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)?;

    let mut resp = client.get(url.clone()).send().await.map_err(|e| e.without_url().to_string())?;
    if !resp.status().is_success() {
        return Err(format!("answered {}", resp.status().as_u16()));
    }
    let content_type = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    let mime = image_type(content_type).ok_or("not an image")?;
    if resp.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
        return Err("too big".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.without_url().to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_BYTES {
            return Err("too big".into());
        }
    }
    let data = data_url(mime, &bytes);
    let mut c = cache().locked();
    if c.order.len() >= CACHED {
        if let Some(old) = c.order.pop_front() {
            c.urls.remove(&old);
        }
    }
    c.order.push_back(url.to_string());
    c.urls.insert(url.to_string(), data.clone());
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_images_become_data_urls() {
        assert_eq!(image_type("image/jpeg"), Some("image/jpeg"));
        assert_eq!(image_type("Image/PNG; charset=binary"), Some("image/png"));
        assert_eq!(image_type("image/svg+xml"), None, "SVG can carry script");
        assert_eq!(image_type("text/html"), None);
        assert_eq!(image_type(""), None);
        assert_eq!(data_url("image/png", b"\x89PNG"), "data:image/png;base64,iVBORw==");
    }

    #[tokio::test]
    async fn goes_through_the_proxy_and_refuses_what_is_not_a_thumbnail() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // A stand-in for the app's proxy: answers plain-HTTP requests by path.
        let proxy = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = proxy.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = proxy.accept().await {
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).to_string();
                    let answer: Vec<u8> = if head.starts_with("GET http://thumbs.test/a.jpg") {
                        [&b"HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: 4\r\nConnection: close\r\n\r\n"[..], b"\xff\xd8\xff\xd9"].concat()
                    } else if head.starts_with("GET http://thumbs.test/page.html") {
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi".to_vec()
                    } else {
                        b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                    };
                    let _ = s.write_all(&answer).await;
                });
            }
        });
        assert_eq!(fetch("http://thumbs.test/a.jpg", port).await.unwrap(), "data:image/jpeg;base64,/9j/2Q==");
        assert_eq!(fetch("http://thumbs.test/page.html", port).await.unwrap_err(), "not an image");
        assert!(fetch("http://blocked.test/ad.jpg", port).await.is_err(), "what the proxy refuses is refused");
        assert!(fetch("file:///etc/passwd", port).await.is_err());
    }
}
