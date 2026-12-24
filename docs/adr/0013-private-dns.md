# ADR-0013: Optional DNS-over-HTTPS for the built-in browser

- Status: accepted (2026-12-24).

## Context

Even with HTTPS, the names of the sites the built-in browser opens go out as plain DNS queries, which the local network or the ISP can see, log or change. The browser sends every request through the app's local proxy, and for HTTPS it only names the host (`CONNECT host:443`). So the proxy already makes every DNS lookup the browser needs, and it is the one place to change.

## Decision

- **Setting:** Settings → Protection → "Private DNS", off by default. The providers:
  - Cloudflare (1.1.1.1);
  - Quad9, which also blocks malware domains;
  - Mullvad (no logging).
- **How the proxy looks names up** (`doh.rs`, RFC 8484):
  - binary DNS messages (`application/dns-message`) over HTTPS, A and AAAA in parallel;
  - each provider is reached at its fixed IP addresses (`resolve_to_addrs`), so no plain DNS is needed even to find it, and its TLS certificate is checked as usual;
  - HTTP/2 is enabled, because Quad9 refuses HTTP/1.1;
  - answers are cached for their TTL, kept between 30 seconds and 1 hour;
  - IP addresses and `localhost` are used as they are.
- **No silent fallback.** If the provider can't be reached, the lookup fails and the page doesn't load. You chose private DNS, so falling back to plain DNS without telling you would defeat it. Switching it off restores the system's DNS at once.
- **Scope:** only the built-in browser uses it. yt-dlp, ffmpeg and N_m3u8DL-RE resolve names themselves with the system's DNS, and the setting says so.

## Consequences

- ➕ The local network sees encrypted traffic to the provider, not the names of the sites visited.
- ➕ Tested:
  - unit tests for query building (including refusing non-punycode names), answer parsing (compressed names, CNAME chains, NXDOMAIN, wrong id, truncated answers), literals and switching;
  - real lookups against all three providers (`cargo test -- --ignored real_doh`): Cloudflare and Quad9 answer, and Mullvad was unreachable from the test network, which the test reports rather than fails;
  - a real-app run on macOS that loaded `https://example.com/` with every lookup going through Cloudflare.
- ➖ The provider sees the sites instead. That is the trade the setting explains.
- ➖ A network that blocks the chosen provider stops the built-in browser until the setting is switched off or changed.
- ➖ Downloads are not covered (see Scope).
