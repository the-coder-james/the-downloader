//! A small local HTTP proxy that the built-in browser sends all its traffic
//! through. It does not decrypt anything:
//!
//! * HTTPS arrives as `CONNECT host:443`. The proxy sees only the host name,
//!   asks the blocker, and then either refuses or opens a blind tunnel.
//! * Plain HTTP arrives with the full URL, which the blocker checks in full.
//!
//! It listens on 127.0.0.1 only, on a random port.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use crate::blocker::Blocker;
use crate::doh::Resolver;

const MAX_HEAD: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const BLOCKED: &[u8] =
    b"HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: 30\r\nConnection: close\r\n\r\nBlocked by The Downloader shield";

pub async fn start(blocker: Arc<Blocker>, resolver: Arc<Resolver>) -> std::io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    tauri::async_runtime::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else { continue };
            let blocker = blocker.clone();
            let resolver = resolver.clone();
            tauri::async_runtime::spawn(async move {
                let _ = handle(socket, blocker, resolver).await;
            });
        }
    });
    Ok(port)
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

/// Splits "host:port" (with IPv6 "[::1]:443" support) and defaults the port.
fn split_authority(authority: &str, default_port: u16) -> Option<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = after.strip_prefix(':').map(|p| p.parse().ok()).unwrap_or(Some(default_port))?;
        return Some((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((h, p)) => Some((h.to_string(), p.parse().ok()?)),
        None => Some((authority.to_string(), default_port)),
    }
}

/// Connects to `host:port`. With DNS-over-HTTPS on, the name is looked up
/// through the provider (no plain DNS); otherwise the system resolves it.
async fn connect(host: &str, port: u16, resolver: &Resolver) -> std::io::Result<TcpStream> {
    let attempt = async {
        let local = host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok();
        if resolver.active().is_none() || local {
            return TcpStream::connect((host, port)).await;
        }
        let ips = resolver
            .lookup(host)
            .await
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
        let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, "no address");
        for ip in ips {
            match TcpStream::connect((ip, port)).await {
                Ok(s) => return Ok(s),
                Err(e) => last = e,
            }
        }
        Err(last)
    };
    match timeout(CONNECT_TIMEOUT, attempt).await {
        Ok(r) => r,
        Err(_) => Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "connect timed out")),
    }
}

async fn handle(mut client: TcpStream, blocker: Arc<Blocker>, resolver: Arc<Resolver>) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = timeout(Duration::from_secs(30), client.read(&mut chunk))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "slow client"))??;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = find_head_end(&buf) {
            break end;
        }
        if buf.len() > MAX_HEAD {
            return Ok(());
        }
    };

    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next()) else {
        return Ok(());
    };

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = split_authority(target, 443) else { return Ok(()) };
        let probe = if port == 443 { format!("https://{host}/") } else { format!("https://{host}:{port}/") };
        if blocker.check(&probe).is_some() {
            client.write_all(BLOCKED).await?;
            return Ok(());
        }
        let mut upstream = match connect(&host, port, &resolver).await {
            Ok(s) => s,
            Err(_) => {
                client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
                return Ok(());
            }
        };
        client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
        if buf.len() > head_end {
            upstream.write_all(&buf[head_end..]).await?;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        return Ok(());
    }

    // Plain HTTP: the target is an absolute URL.
    let Ok(url) = url::Url::parse(target) else { return Ok(()) };
    if url.scheme() != "http" {
        return Ok(());
    }
    let Some(host) = url.host_str().map(|h| h.trim_matches(['[', ']']).to_string()) else { return Ok(()) };
    let port = url.port().unwrap_or(80);
    if blocker.check(url.as_str()).is_some() {
        client.write_all(BLOCKED).await?;
        return Ok(());
    }
    let mut upstream = match connect(&host, port, &resolver).await {
        Ok(s) => s,
        Err(_) => {
            client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
            return Ok(());
        }
    };

    // Rewrite to origin-form and force one request per connection, so a
    // reused client connection can never reach a host that was not checked.
    let mut path = url.path().to_string();
    if let Some(q) = url.query() {
        path.push('?');
        path.push_str(q);
    }
    let mut out = format!("{method} {path} {version}\r\n");
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let name = line.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
        if matches!(name.as_str(), "proxy-connection" | "connection" | "keep-alive" | "proxy-authorization") {
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    upstream.write_all(out.as_bytes()).await?;
    if buf.len() > head_end {
        upstream.write_all(&buf[head_end..]).await?;
    }
    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_authorities() {
        assert_eq!(split_authority("example.com:443", 443), Some(("example.com".into(), 443)));
        assert_eq!(split_authority("example.com", 443), Some(("example.com".into(), 443)));
        assert_eq!(split_authority("[::1]:8443", 443), Some(("::1".into(), 8443)));
        assert_eq!(split_authority("example.com:bad", 443), None);
    }

    #[test]
    fn finds_end_of_head() {
        assert_eq!(find_head_end(b"CONNECT a:443 HTTP/1.1\r\nHost: a\r\n\r\nrest"), Some(35));
        assert_eq!(find_head_end(b"CONNECT a:443 HTTP/1.1\r\n"), None);
    }

    async fn read_head(c: &mut TcpStream) -> String {
        let mut buf = Vec::new();
        let mut b = [0u8; 1];
        while find_head_end(&buf).is_none() {
            if c.read(&mut b).await.unwrap() == 0 {
                break;
            }
            buf.push(b[0]);
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn tunnels_allowed_hosts_and_refuses_blocked_ones() {
        let blocker = Arc::new(crate::blocker::blocker_with("||ads.test^", "||evil.test^"));
        let port = start(blocker.clone(), Arc::new(Resolver::default())).await.unwrap();

        // A local "site" that echoes five bytes.
        let upstream = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let up_port = upstream.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = upstream.accept().await.unwrap();
            let mut b = [0u8; 5];
            s.read_exact(&mut b).await.unwrap();
            s.write_all(&b).await.unwrap();
        });

        let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        c.write_all(format!("CONNECT 127.0.0.1:{up_port} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).await.unwrap();
        assert!(read_head(&mut c).await.starts_with("HTTP/1.1 200"));
        c.write_all(b"hello").await.unwrap();
        let mut echo = [0u8; 5];
        c.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"hello");

        for host in ["tracker.ads.test:443", "dl.evil.test:443"] {
            let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            c.write_all(format!("CONNECT {host} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()).await.unwrap();
            assert!(read_head(&mut c).await.starts_with("HTTP/1.1 403"), "{host} should be refused");
        }

        // Plain HTTP with a full URL is checked in full.
        let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        c.write_all(b"GET http://ads.test/banner.js HTTP/1.1\r\nHost: ads.test\r\n\r\n").await.unwrap();
        assert!(read_head(&mut c).await.starts_with("HTTP/1.1 403"));

        let s = blocker.status();
        assert_eq!(s.blocked_ads, 2);
        assert_eq!(s.blocked_malware, 1);
    }
}
