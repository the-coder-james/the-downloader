# ADR-0014: Optional Google Safe Browsing, with the user's own key

- Status: accepted (2026-12-24).

## Context

The malware and phishing lists are domain lists. They miss brand-new phishing pages and compromised legitimate sites, which Google Safe Browsing often knows about within minutes. The Safe Browsing API needs an API key, and Google's terms say it is **for non-commercial use only** (commercial use needs the Web Risk API). Shipping a key inside the app would expose it and tie every user to the developer's quota and terms. So each user brings their own key.

## Decision

- **Opt-in, the user's own key.** Settings → Protection → "Google Safe Browsing": a password field and "Save key". The app first checks the key with Google (one harmless lookup). Only if Google accepts it is it saved, in the **system's credential store** through `keyring-core` and each system's store crate (`keyring` 3 until 2026-12-30, replaced because its Linux store pulled in `zbus` 4, which has unfixed D-Bus advisories):
  - macOS: Keychain;
  - Windows: Credential Manager;
  - Linux: Secret Service.

  The key is never written to `settings.json` and never sent back to the UI: the UI only learns "a key is saved". "Remove key" deletes it. Error messages never include the request URL, which holds the key.
- **The address never leaves the computer** (v5 `hashes:search`):
  - the app canonicalizes the page address the Safe Browsing way and forms up to 30 host-suffix × path-prefix expressions;
  - it hashes them with SHA-256 and sends only the first 4 bytes of each;
  - Google answers with the full hashes that start with those prefixes, and the app compares them itself.
- **Which answers count:** a match counts only for MALWARE, SOCIAL_ENGINEERING, UNWANTED_SOFTWARE or POTENTIALLY_HARMFUL_APPLICATION. Details marked CANARY, FRAME_ONLY (only top-level pages are checked) or with unknown values are ignored, as the API requires.
- **Caching:** verdicts are kept for the cache duration Google gives. "Unsafe" verdicts are never kept beyond 30 minutes (the terms) and "safe" ones beyond 24 hours.
- **When it acts:**
  - a page known to be unsafe (fresh verdict) is not loaded at all;
  - otherwise the check runs alongside the load, and if Google reports the page, the tab switches to the "Dangerous site blocked" page.

  That page names the threat in plain words and carries "Advisory provided by Google".

## Consequences

- ➕ Catches new phishing and malware pages the domain lists miss, without telling Google which pages are visited.
- ➕ No key ships with the app; each user's key stays in the OS's protected store.
- ➕ Tested:
  - unit tests for canonicalization and expressions (Google's documented examples), response handling (canary, frame-only, unknown and foreign hashes ignored, cache duration), key shape and the Google warning page;
  - with the network:
    - Google refused a made-up key with its own message, which never contained the key;
    - a Keychain round trip worked;
    - in the real app, the made-up key was refused, nothing was saved, and the key never reached the log.
- ➖ A page that isn't cached yet can start loading before the verdict arrives (usually well under a second); it is then replaced by the warning.
- ➖ Needs a Google Cloud project and key, and the API is for non-commercial use only. If the app is ever sold, this should move to Google's Web Risk API.
- ➖ A real match could not be tested here (no key). `cargo test -- --ignored real_safe_browsing` with `TDL_SAFE_BROWSING_KEY` checks Google's own test page.
- ➖ On unsigned development builds, macOS may ask for permission when a rebuilt app reads the saved key. Signed releases keep the same identity.
