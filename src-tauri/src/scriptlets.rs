//! uBlock-style scriptlets for the built-in browser (opt-in, ADR-0015).
//!
//! Some filter lists (uBlock filters above all) defuse anti-adblock walls and
//! other annoyances with "scriptlets": small functions run in the page before
//! its own scripts (`example.com##+js(set-constant, adblock, false)`).
//! adblock-rust picks the scriptlets for a page and fills in their arguments;
//! the functions themselves come from uBlock Origin.
//!
//! uBlock Origin publishes them as JavaScript modules (GPLv3), so they are
//! not bundled with the app. When the user switches scriptlets on:
//!
//! 1. the 35 source files are downloaded from uBlock Origin's repository at a
//!    pinned release tag, and each is checked against a SHA-256 built into
//!    the app (nothing else is accepted, and nothing newer until an app update);
//! 2. Deno (the app's managed JavaScript runtime) converts them to
//!    adblock-rust resources with the app's own converter, sandboxed: no
//!    network, no prompts, no config, read access to that one folder only;
//! 3. the result is cached and given to the ad engine.
//!
//! "Trusted" scriptlets (`trusted-*`, which can set arbitrary values) are
//! kept but never run: they need a trust level no list in this app has.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use adblock::resources::Resource;
use sha2::{Digest, Sha256};

use crate::tools;

pub const UBO_TAG: &str = "1.78.2";
const RAW_BASE: &str = "https://raw.githubusercontent.com/gorhill/uBlock";

/// The files needed, relative to `src/`, with their SHA-256 at UBO_TAG.
const FILES: &[(&str, &str)] = &[
    ("js/resources/abort-current-script.js", "820b2234576b91a7d71b8ff380a03d604a561a83a0ad7334900d146b616e380d"),
    ("js/resources/attribute.js", "c8cfbf5f44baa8d80f8150218540d50fce0a6d4f65823ec15648ae105603a90e"),
    ("js/resources/base.js", "5eb0f5c20866149f99537e64959c51c466f9b43cd4fde1682ae0534a4096a4b8"),
    ("js/resources/cookie.js", "31cf19e9dd0f6e5c957e9e952647e1bc7094ff603303924625c3c530a009a315"),
    ("js/resources/create-html.js", "0d8025aa3748395c6d0c7bd1b7487a2d2d8b1632e109b509576341cb7254fedf"),
    ("js/resources/href-sanitizer.js", "b17df68062d8d87240c970763c10e891224961759b6178cb7c58e1ade2ed7bfc"),
    ("js/resources/json-edit.js", "56887ef336b10aec5319ac62deb9ce4800314d2893cddae512f531e2d18eb161"),
    ("js/resources/json-prune.js", "e4f13cc99cb4ae8428de4889135ed5f62e30f02c397f3f5f4b2941189bd76ced"),
    ("js/resources/localstorage.js", "ea2ebb44b8189fb4c98e08a86c2ac6afde781c6b3d6af03195b8fcaeaef89ced"),
    ("js/resources/noeval.js", "0b42472114120bd586410d0bbfd912c198de1abb0b3b62d11183ff6b893e5731"),
    ("js/resources/object-prune.js", "fc68ac88bcadc6774c0a1a3d87b142a9062d804dc5f0f87bb18a7d48c690d135"),
    ("js/resources/parse-replace.js", "fca20f23d68dfc906a02838330e26d1123dce48fcdaa086b37dba5c0d5b38e57"),
    ("js/resources/prevent-addeventlistener.js", "ce919028953e4cb4a49db61e0649d475ccab7b3cf150c77aeb001305a384b8c8"),
    ("js/resources/prevent-bab.js", "ef5762c46a193211b335e0cb2ea439865cb98cb9cd4df8a90b159ddd35a66094"),
    ("js/resources/prevent-clipboard-write.js", "b6e20d9983f55c1592c08c07d46434441a4c36094b0126cb5c2d1d8437090ec1"),
    ("js/resources/prevent-dialog.js", "904fcae08eb72ea2e1624650c7e24741fc80f717f8c2438367807fbca195821d"),
    ("js/resources/prevent-fetch.js", "46ab941003b999cb506201c786eaf428e78a4c3e519656f45361d7b0a1b6c887"),
    ("js/resources/prevent-innerHTML.js", "18719306c7beb87b5f09d5b241cf2ec893638e3fb96a93d2218cbde217bbee2d"),
    ("js/resources/prevent-navigation.js", "bd7031b200172aca316b489e4b4e95a52e891b1098b83c483a45f8cf7995ac49"),
    ("js/resources/prevent-settimeout.js", "4a5152c4cc9715183bc9e49c4e4e27a87f02b978de89b71c6a1586cc9cc15f95"),
    ("js/resources/prevent-xhr.js", "3619684e46f0cfc7a9f48553cc8e8f193c807b61a07e4b9e9a7ff043c242d9bf"),
    ("js/resources/proxy-apply.js", "7fb12b6e29dcdae0dcaa5709e76271bf6152eb0dfc7e55894ffceb3eafd8a4ca"),
    ("js/resources/replace-argument.js", "788b9ebc880231869ed3e594197dbe493d7e136ffb4d38df4195aab5882ca7bf"),
    ("js/resources/run-at.js", "12daa1b79691095b8ba782b77122ef68923ff2dd1020f3b1b008fc33adf95a6c"),
    ("js/resources/safe-self.js", "83cb27e451df70be39223d45279829e6a0966ad47b6013fa8aea2ae3d265c91b"),
    ("js/resources/scriptlets.js", "64a78f0ba08d9aba641e77e67e8dfea6b7031b69097c14042ae51ca4b676c0ee"),
    ("js/resources/set-constant.js", "827d8ca244d2fbcdb967592c9247958e9e6eb7ebbe7186d0165015093ced0ab9"),
    ("js/resources/shared.js", "26b04fa095d81230f46ac90addf6810a01bbf096f06afd14304dfbb9001995e2"),
    ("js/resources/spoof-css.js", "dd30b098802b23ef0b46c62d9242c0af49997a6d66afac54493791d7fbcee225"),
    ("js/resources/stack-trace.js", "7a912904f5816f09605cbafa6e40be595e520f96eeb8e267e4f628f29a9767db"),
    ("js/resources/utils.js", "a064befd7b565681876436f95501d183651fecc6705a0c41b6046840cce3ed68"),
    ("js/resources/vod.js", "8de2a299d79f51336ebaa5ac66c2c8f73e0ca34dfe562e1e18da557d0b594899"),
    ("js/urlskip.js", "1d71ddafee30b70137e603e32c79b5ae65af65e7b71f4b61ae65301d76216d6d"),
    ("js/arglist-parser.js", "57dbdf89705f59d79bb20189c8b1c784ea4105323d0bcd07eec74e818cc8c106"),
    ("js/jsonpath.js", "2accde5c2b714e96b22e9811cd7accb6a964b5144a26c9586073560e648ead44"),
];

/// The converter: imports uBlock Origin's scriptlets module and prints
/// adblock-rust resources as JSON. Scriptlets meant for an isolated world are
/// left out (pages here only have the main world).
const CONVERTER: &str = r#"
const dir = Deno.args[0];
const { builtinScriptlets } = await import(new URL(`file://${dir}/scriptlets.js`).href);
const b64 = (s) => { const bytes = new TextEncoder().encode(s); let bin = ""; for (const b of bytes) bin += String.fromCharCode(b); return btoa(bin); };
const out = builtinScriptlets
  .filter((s) => s.world !== "ISOLATED")
  .map((s) => ({
    name: s.name,
    aliases: s.aliases ?? [],
    kind: { mime: s.name.endsWith(".fn") ? "fn/javascript" : "application/javascript" },
    content: b64(s.fn.toString()),
    dependencies: s.dependencies ?? [],
    ...(s.requiresTrust ? { permission: 1 } : {}),
  }));
console.log(JSON.stringify(out));
"#;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks a downloaded file against the pinned hash.
pub fn verify(path: &str, bytes: &[u8]) -> Result<(), String> {
    let (_, want) = FILES.iter().find(|(p, _)| *p == path).ok_or_else(|| format!("{path} is not a pinned file"))?;
    let got = sha256_hex(bytes);
    if got != *want {
        return Err(format!("{path} did not match its pinned checksum, so scriptlets were not set up."));
    }
    Ok(())
}

/// Reads and checks converter output.
pub fn parse_resources(json: &str) -> Result<Vec<Resource>, String> {
    let list: Vec<Resource> = serde_json::from_str(json).map_err(|e| format!("Unexpected converter output: {e}"))?;
    let mut names = std::collections::HashSet::new();
    if list.len() < 50 || !list.iter().all(|r| names.insert(r.name.clone())) {
        return Err("The converted scriptlets look incomplete".into());
    }
    Ok(list)
}

fn cache_file(data_dir: &Path) -> PathBuf {
    data_dir.join("scriptlets").join(format!("ubo-{UBO_TAG}.json"))
}

/// The resources from the cache, if they were prepared before.
pub fn cached(data_dir: &Path) -> Option<Vec<Resource>> {
    let text = std::fs::read_to_string(cache_file(data_dir)).ok()?;
    parse_resources(&text).ok()
}

/// Downloads, verifies and converts the scriptlets, then caches them.
pub async fn prepare(data_dir: &Path, cache_dir: &Path) -> Result<Vec<Resource>, String> {
    if let Some(r) = cached(data_dir) {
        return Ok(r);
    }
    let deno = tools::find("deno", "").ok_or("Scriptlets need Deno to be set up once. Install it in Settings → Tools.")?;
    let work = cache_dir.join(format!("ubo-src-{UBO_TAG}-{}", uuid::Uuid::new_v4().simple()));
    let src = work.join("src");
    let result = async {
        let client = reqwest::Client::builder()
            .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?;
        for (path, _) in FILES {
            let url = format!("{RAW_BASE}/{UBO_TAG}/src/{path}");
            let bytes = client
                .get(&url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| format!("Could not download the scriptlets: {}", e.without_url()))?
                .bytes()
                .await
                .map_err(|e| e.to_string())?;
            verify(path, &bytes)?;
            let dest = src.join(path);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
        }
        // The converter lives outside the folder Deno may read.
        let converter = work.join("convert.js");
        std::fs::write(&converter, CONVERTER).map_err(|e| e.to_string())?;
        let js_dir = src.join("js");
        let out = tokio::time::timeout(
            Duration::from_secs(90),
            tools::command(&deno)
                .arg("run")
                .args(["--quiet", "--no-prompt", "--no-remote", "--no-config", "--no-lock", "--no-npm"])
                .arg(format!("--allow-read={}", js_dir.display()))
                .arg(&converter)
                .arg(js_dir.join("resources"))
                .env("DENO_DIR", work.join("deno-cache"))
                .env("DENO_NO_UPDATE_CHECK", "1")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output(),
        )
        .await
        .map_err(|_| "Converting the scriptlets took too long".to_string())?
        .map_err(|e| format!("Could not run Deno: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("Converting the scriptlets failed: {}", err.lines().last().unwrap_or("").chars().take(200).collect::<String>()));
        }
        let json = String::from_utf8_lossy(&out.stdout).into_owned();
        let resources = parse_resources(json.trim())?;
        let file = cache_file(data_dir);
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&file, json.trim()).map_err(|e| e.to_string())?;
        Ok(resources)
    }
    .await;
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use adblock::lists::{FilterSet, ParseOptions};
    use adblock::Engine;
    use base64::Engine as _;

    fn resource(name: &str, kind: &str, js: &str, deps: &[&str], permission: u8) -> serde_json::Value {
        serde_json::json!({
            "name": name, "aliases": [],
            "kind": { "mime": kind },
            "content": base64::engine::general_purpose::STANDARD.encode(js),
            "dependencies": deps,
            "permission": permission,
        })
    }

    #[test]
    fn pinned_files_are_complete() {
        assert_eq!(FILES.len(), 35);
        assert!(FILES.iter().any(|(p, _)| *p == "js/resources/scriptlets.js"));
        assert!(FILES.iter().all(|(_, h)| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())));
        assert!(verify("js/resources/set-constant.js", b"something else").is_err());
        assert!(verify("js/evil.js", b"").is_err());
    }

    #[test]
    fn engine_injects_only_untrusted_scriptlets_for_matching_sites() {
        // Function-style scriptlets like uBlock Origin's, with a dependency.
        let helper = resource("safe-self.fn", "fn/javascript", "function safeSelf() { return {}; }", &[], 0);
        let mut list: Vec<serde_json::Value> = vec![
            helper,
            resource("set-constant.js", "application/javascript", "function setConstant(name, value) { window[name] = value; }", &["safe-self.fn"], 0),
            resource("trusted-set-constant.js", "application/javascript", "function trustedSetConstant(name, value) { window[name] = value; }", &[], 1),
        ];
        // Padding so parse_resources accepts the set.
        for i in 0..60 {
            list.push(resource(&format!("pad-{i}.js"), "application/javascript", "function pad() {}", &[], 0));
        }
        let resources = parse_resources(&serde_json::to_string(&list).unwrap()).unwrap();
        let mut set = FilterSet::new(false);
        set.add_filter_list(
            "example.com##+js(set-constant, tdlFlag, true)\nexample.com##+js(trusted-set-constant, other, 1)\n".to_string(),
            ParseOptions::default(),
        );
        let mut engine = Engine::new_with_filter_set(set);
        engine.use_resources(resources);
        let script = engine.url_cosmetic_resources("https://www.example.com/page").injected_script;
        assert!(script.contains("setConstant") && script.contains("tdlFlag"), "{script}");
        assert!(script.contains("safeSelf"), "dependencies come along");
        assert!(!script.contains("trustedSetConstant"), "trusted scriptlets never run from these lists");
        assert!(engine.url_cosmetic_resources("https://other.test/").injected_script.is_empty());

        // Rules for an IP-address host (used by the scripted real-app check).
        let mut set = FilterSet::new(false);
        set.add_filter_list("127.0.0.1##+js(set-constant, tdlFlag, true)\n".to_string(), ParseOptions::default());
        let mut ip_engine = Engine::new_with_filter_set(set);
        ip_engine.use_resources(engine_resources());
        assert!(ip_engine.url_cosmetic_resources("http://127.0.0.1:8769/").injected_script.contains("tdlFlag"));
    }

    fn engine_resources() -> Vec<adblock::resources::Resource> {
        let mut list = vec![resource("set-constant.js", "application/javascript", "function setConstant(name, value) { window[name] = value; }", &[], 0)];
        for i in 0..60 {
            list.push(resource(&format!("pad-{i}.js"), "application/javascript", "function pad() {}", &[], 0));
        }
        parse_resources(&serde_json::to_string(&list).unwrap()).unwrap()
    }

    #[test]
    fn rejects_incomplete_output() {
        assert!(parse_resources("[]").is_err());
        assert!(parse_resources("not json").is_err());
    }

    /// Writes the script the real resources give for a test rule to
    /// $TDL_SCRIPT_OUT, for inspection. `cargo test -- --ignored dump_real_script`.
    #[test]
    #[ignore = "reads the app's cached scriptlets"]
    fn dump_real_script() {
        let data = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap()
            .join("Library/Application Support/dev.thedownloader.desktop");
        let resources = cached(&data).expect("scriptlets were prepared by the app");
        let mut set = FilterSet::new(false);
        set.add_filter_list("127.0.0.1##+js(set-constant, tdlFlag, true)\n".to_string(), ParseOptions::default());
        let mut engine = Engine::new_with_filter_set(set);
        engine.use_resources(resources);
        let script = engine.url_cosmetic_resources("http://127.0.0.1:8769/").injected_script;
        std::fs::write(std::env::var("TDL_SCRIPT_OUT").unwrap(), &script).unwrap();
        println!("{} chars", script.len());
    }

    /// The whole pipeline: download, verify, convert with Deno. Uses the
    /// network and Deno: `cargo test -- --ignored real_scriptlets`.
    #[tokio::test]
    #[ignore = "uses the network and Deno"]
    async fn real_scriptlets_pipeline() {
        let dir = std::env::temp_dir().join(format!("tdl-scriptlets-{}", uuid::Uuid::new_v4().simple()));
        let resources = prepare(&dir.join("data"), &dir.join("cache")).await.unwrap();
        println!("{} resources", resources.len());
        assert!(resources.iter().any(|r| r.name == "set-constant.js"));
        assert!(cached(&dir.join("data")).is_some(), "cached for next time");
        assert!(std::fs::read_dir(dir.join("cache")).map(|d| d.count()).unwrap_or(0) == 0, "work folder removed");
        let mut set = FilterSet::new(false);
        set.add_filter_list("example.com##+js(set-constant, tdlFlag, true)\n".to_string(), ParseOptions::default());
        let mut engine = Engine::new_with_filter_set(set);
        engine.use_resources(resources);
        let script = engine.url_cosmetic_resources("https://example.com/").injected_script;
        assert!(script.contains("tdlFlag"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
