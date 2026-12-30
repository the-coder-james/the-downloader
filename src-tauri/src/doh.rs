//! Optional DNS-over-HTTPS for the built-in browser (Settings → Protection).
//!
//! The browser sends every request through the local proxy, and for HTTPS
//! it only names the host (`CONNECT host:443`). So the proxy does every DNS
//! lookup the browser needs, and with this on it asks the chosen provider
//! over HTTPS (RFC 8484, `application/dns-message`) instead of the system
//! resolver.
//!
//! * The provider is reached at fixed IP addresses (no plain DNS lookup is
//!   needed even to find it), and its certificate is checked as usual.
//! * Answers are cached for their TTL (between 30 s and 1 h).
//! * If the provider can't be reached, the lookup fails: there is no silent
//!   fallback to plain DNS. Switch it off to use the system's DNS again.
//! * Only the built-in browser uses it. yt-dlp and the other tools resolve
//!   names themselves, with the system's DNS.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};
use crate::state::{Recover, RecoverRw};

pub struct Provider {
    pub id: &'static str,
    host: &'static str,
    ips: &'static [&'static str],
}

pub const PROVIDERS: &[Provider] = &[
    Provider { id: "cloudflare", host: "cloudflare-dns.com", ips: &["1.1.1.1", "1.0.0.1"] },
    Provider { id: "quad9", host: "dns.quad9.net", ips: &["9.9.9.9", "149.112.112.112"] },
    Provider { id: "mullvad", host: "dns.mullvad.net", ips: &["194.242.2.2"] },
];

pub fn provider_ids() -> Vec<&'static str> {
    PROVIDERS.iter().map(|p| p.id).collect()
}

const TYPE_A: u16 = 1;
const TYPE_AAAA: u16 = 28;

/// A DNS query for `host` (RFC 1035), recursion desired. None for names that
/// can't be encoded (empty or over-long labels).
pub fn build_query(id: u16, host: &str, qtype: u16) -> Option<Vec<u8>> {
    let host = host.trim_end_matches('.');
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    let mut q = Vec::with_capacity(32 + host.len());
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[0x01, 0x00]); // RD
    q.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]); // 1 question
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 || !label.is_ascii() {
            return None;
        }
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.push(0);
    q.extend_from_slice(&qtype.to_be_bytes());
    q.extend_from_slice(&[0, 1]); // IN
    Some(q)
}

/// Skips a (possibly compressed) name; returns the offset after it.
fn skip_name(msg: &[u8], mut at: usize) -> Option<usize> {
    for _ in 0..128 {
        let len = *msg.get(at)?;
        match len {
            0 => return Some(at + 1),
            l if l & 0xC0 == 0xC0 => return Some(at + 2), // pointer ends the name
            l => at += 1 + l as usize,
        }
    }
    None
}

fn u16_at(msg: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*msg.get(at)?, *msg.get(at + 1)?]))
}

fn u32_at(msg: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes([*msg.get(at)?, *msg.get(at + 1)?, *msg.get(at + 2)?, *msg.get(at + 3)?]))
}

/// The A/AAAA addresses in a DNS response, and the smallest TTL among them.
pub fn parse_answer(msg: &[u8], id: u16) -> Result<(Vec<IpAddr>, u32), String> {
    let bad = || "The DNS answer could not be read".to_string();
    if u16_at(msg, 0).ok_or_else(bad)? != id {
        return Err(bad());
    }
    let flags = u16_at(msg, 2).ok_or_else(bad)?;
    if flags & 0x8000 == 0 {
        return Err(bad());
    }
    match flags & 0x000F {
        0 => {}
        3 => return Err("This site's name does not exist".into()),
        _ => return Err("The DNS provider could not answer for this site".into()),
    }
    let questions = u16_at(msg, 4).ok_or_else(bad)?;
    let answers = u16_at(msg, 6).ok_or_else(bad)?;
    let mut at = 12;
    for _ in 0..questions {
        at = skip_name(msg, at).ok_or_else(bad)? + 4;
    }
    let mut ips = Vec::new();
    let mut ttl = u32::MAX;
    for _ in 0..answers {
        at = skip_name(msg, at).ok_or_else(bad)?;
        let rtype = u16_at(msg, at).ok_or_else(bad)?;
        let rttl = u32_at(msg, at + 4).ok_or_else(bad)?;
        let len = u16_at(msg, at + 8).ok_or_else(bad)? as usize;
        let data = msg.get(at + 10..at + 10 + len).ok_or_else(bad)?;
        match (rtype, len) {
            (TYPE_A, 4) => ips.push(IpAddr::V4(Ipv4Addr::new(data[0], data[1], data[2], data[3]))),
            (TYPE_AAAA, 16) => {
                let mut b = [0u8; 16];
                b.copy_from_slice(data);
                ips.push(IpAddr::V6(Ipv6Addr::from(b)));
            }
            _ => {} // CNAMEs and others: the addresses follow
        }
        if matches!(rtype, TYPE_A | TYPE_AAAA) {
            ttl = ttl.min(rttl);
        }
        at += 10 + len;
    }
    Ok((ips, if ttl == u32::MAX { 60 } else { ttl }))
}

struct Active {
    provider: &'static Provider,
    client: reqwest::Client,
}

#[derive(Default)]
pub struct Resolver {
    active: RwLock<Option<Active>>,
    cache: Mutex<HashMap<String, (Vec<IpAddr>, Instant)>>,
}

impl Resolver {
    /// "off" or a provider id. Unknown ids switch it off.
    pub fn set_provider(&self, id: &str) {
        let next = PROVIDERS.iter().find(|p| p.id == id).and_then(|p| {
            let addrs: Vec<SocketAddr> = p.ips.iter().filter_map(|ip| ip.parse::<IpAddr>().ok()).map(|ip| SocketAddr::new(ip, 443)).collect();
            reqwest::Client::builder()
                .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
                .resolve_to_addrs(p.host, &addrs)
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(8))
                .build()
                .ok()
                .map(|client| Active { provider: p, client })
        });
        let changed = self.active.read_lock().as_ref().map(|a| a.provider.id) != next.as_ref().map(|a| a.provider.id);
        *self.active.write_lock() = next;
        if changed {
            self.cache.locked().clear();
        }
    }

    pub fn active(&self) -> Option<&'static str> {
        self.active.read_lock().as_ref().map(|a| a.provider.id)
    }

    async fn ask(client: &reqwest::Client, host: &str, name: &str, qtype: u16) -> Result<(Vec<IpAddr>, u32), String> {
        let id: u16 = rand_id();
        let query = build_query(id, name, qtype).ok_or("This site's name can't be looked up")?;
        let resp = client
            .post(format!("https://{host}/dns-query"))
            .header(reqwest::header::CONTENT_TYPE, "application/dns-message")
            .header(reqwest::header::ACCEPT, "application/dns-message")
            .body(query)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("The DNS-over-HTTPS provider could not be reached: {e}"))?;
        let body = resp.bytes().await.map_err(|e| e.to_string())?;
        parse_answer(&body, id)
    }

    /// The addresses for `host` from the chosen provider.
    pub async fn lookup(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(vec![ip]);
        }
        let key = host.to_ascii_lowercase();
        if let Some((ips, until)) = self.cache.locked().get(&key) {
            if *until > Instant::now() {
                return Ok(ips.clone());
            }
        }
        let (client, provider_host) = {
            let a = self.active.read_lock();
            let a = a.as_ref().ok_or("DNS-over-HTTPS is off")?;
            (a.client.clone(), a.provider.host)
        };
        let (v4, v6) = tokio::join!(
            Self::ask(&client, provider_host, &key, TYPE_A),
            Self::ask(&client, provider_host, &key, TYPE_AAAA)
        );
        let mut ips = Vec::new();
        let mut ttl = u32::MAX;
        let mut error = None;
        for r in [v4, v6] {
            match r {
                Ok((found, t)) => {
                    if !found.is_empty() {
                        ttl = ttl.min(t);
                    }
                    ips.extend(found);
                }
                Err(e) => error = Some(e),
            }
        }
        if ips.is_empty() {
            return Err(error.unwrap_or_else(|| "This site has no address".into()));
        }
        if cfg!(debug_assertions) {
            log::info!("DNS-over-HTTPS ({}): {key} -> {} address(es)", provider_host, ips.len());
        }
        let keep = Duration::from_secs(u64::from(ttl.clamp(30, 3600)));
        self.cache.locked().insert(key, (ips.clone(), Instant::now() + keep));
        Ok(ips)
    }
}

fn rand_id() -> u16 {
    let b = uuid::Uuid::new_v4();
    u16::from_be_bytes([b.as_bytes()[0], b.as_bytes()[1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_queries() {
        let q = build_query(0xBEEF, "example.com", TYPE_A).unwrap();
        assert_eq!(
            q,
            [
                0xBE, 0xEF, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0, 7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0, 1,
                0, 1
            ]
        );
        assert!(build_query(1, "", TYPE_A).is_none());
        assert!(build_query(1, "a..b", TYPE_A).is_none());
        assert!(build_query(1, &format!("{}.com", "a".repeat(64)), TYPE_A).is_none());
        assert!(build_query(1, "bücher.de", TYPE_A).is_none(), "punycode only");
    }

    /// A response for www.example.com: a CNAME, then an A and an AAAA, with
    /// compressed names.
    fn response(id: u16, rcode: u8) -> Vec<u8> {
        let mut m = vec![(id >> 8) as u8, id as u8, 0x81, 0x80 | rcode, 0, 1, 0, 3, 0, 0, 0, 0];
        m.extend_from_slice(&[3, b'w', b'w', b'w', 7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1]);
        // CNAME www.example.com -> example.com (pointer to offset 16)
        m.extend_from_slice(&[0xC0, 12, 0, 5, 0, 1, 0, 0, 0x0E, 0x10, 0, 2, 0xC0, 16]);
        // A 93.184.215.14, TTL 300
        m.extend_from_slice(&[0xC0, 16, 0, 1, 0, 1, 0, 0, 0x01, 0x2C, 0, 4, 93, 184, 215, 14]);
        // AAAA 2606:2800:21f:cb07:6820:80da:af6b:8b2c, TTL 120
        m.extend_from_slice(&[0xC0, 16, 0, 28, 0, 1, 0, 0, 0, 120, 0, 16]);
        m.extend_from_slice(&[0x26, 0x06, 0x28, 0x00, 0x02, 0x1f, 0xcb, 0x07, 0x68, 0x20, 0x80, 0xda, 0xaf, 0x6b, 0x8b, 0x2c]);
        m
    }

    #[test]
    fn parses_answers() {
        let (ips, ttl) = parse_answer(&response(7, 0), 7).unwrap();
        assert_eq!(ips[0], "93.184.215.14".parse::<IpAddr>().unwrap());
        assert_eq!(ips[1], "2606:2800:21f:cb07:6820:80da:af6b:8b2c".parse::<IpAddr>().unwrap());
        assert_eq!(ttl, 120);
        assert!(parse_answer(&response(7, 0), 8).is_err(), "a different id is not our answer");
        assert!(parse_answer(&response(7, 3), 7).unwrap_err().contains("does not exist"));
        assert!(parse_answer(&response(7, 2), 7).is_err());
        let r = response(7, 0);
        assert!(parse_answer(&r[..r.len() - 5], 7).is_err(), "truncated");
        assert!(parse_answer(&[], 7).is_err());
    }

    #[tokio::test]
    async fn literals_and_off() {
        let r = Resolver::default();
        assert_eq!(r.lookup("127.0.0.1").await.unwrap(), vec!["127.0.0.1".parse::<IpAddr>().unwrap()]);
        assert!(r.lookup("example.com").await.is_err(), "off");
        r.set_provider("quad9");
        assert_eq!(r.active(), Some("quad9"));
        r.set_provider("nope");
        assert_eq!(r.active(), None);
    }

    /// Real lookups through each provider: `cargo test -- --ignored real_doh`.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn real_doh_lookups() {
        let mut answered = 0;
        for p in PROVIDERS {
            let r = Resolver::default();
            r.set_provider(p.id);
            match r.lookup("example.com").await {
                Ok(ips) => {
                    println!("{}: {ips:?}", p.id);
                    assert!(!ips.is_empty());
                    assert!(r.lookup("does-not-exist.invalid").await.is_err());
                    answered += 1;
                }
                // Some networks block a provider; that is not a bug here.
                Err(e) if e.contains("could not be reached") => println!("{}: unreachable from this network ({e})", p.id),
                Err(e) => panic!("{}: {e}", p.id),
            }
        }
        assert!(answered > 0, "no provider answered");
    }
}
