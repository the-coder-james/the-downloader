// Tests the browser extension in real Chrome: network detection per tab, and
// native messaging to the app's own binary in connector mode, registered in
// a temporary profile only (the real browser profile is not touched).
//
//   npm run test:extension     # builds nothing: run `cargo build` first
import { createServer } from "node:http";
import { mkdtempSync, mkdirSync, writeFileSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import puppeteer from "puppeteer-core";

const EXT_ID = "ekgokdfonnanalalhlgnfoklljdfcmgk";
const HOST = "dev.thedownloader.companion";
const extPath = resolve("extension");
const appBin = resolve("src-tauri/target/debug/the-downloader" + (process.platform === "win32" ? ".exe" : ""));

const page = `<!doctype html><title>Extension test</title><script>
  fetch("/stream/master.m3u8"); fetch("/files/clip.mp4"); fetch("/stream/seg-1.ts");
</script>`;
const server = createServer((req, res) => {
  const url = req.url || "/";
  if (url === "/") return res.writeHead(200, { "content-type": "text/html" }).end(page);
  if (url.endsWith(".m3u8")) return res.writeHead(200, { "content-type": "application/vnd.apple.mpegurl" }).end("#EXTM3U\n");
  if (url.endsWith(".mp4")) return res.writeHead(200, { "content-type": "video/mp4" }).end("x");
  if (url.endsWith(".ts")) return res.writeHead(200, { "content-type": "video/mp2t" }).end("x");
  res.writeHead(404).end();
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}`;

// A throwaway profile, with the app registered as the connector in it.
const profile = mkdtempSync(join(tmpdir(), "tdl-ext-"));
const canNativeTest = existsSync(appBin);
if (canNativeTest) {
  mkdirSync(join(profile, "NativeMessagingHosts"), { recursive: true });
  writeFileSync(
    join(profile, "NativeMessagingHosts", `${HOST}.json`),
    JSON.stringify({ name: HOST, description: "test", path: appBin, type: "stdio", allowed_origins: [`chrome-extension://${EXT_ID}/`] }),
  );
}

const chrome = [process.env.CHROME_PATH, "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome"].find((p) => p && existsSync(p));
const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  pipe: true,
  enableExtensions: [extPath],
  userDataDir: profile,
});

const failures = [];
const check = (ok, what) => {
  console.log(`${ok ? "✓" : "✗"} ${what}`);
  if (!ok) failures.push(what);
};

try {
  const swTarget = await browser.waitForTarget((t) => t.type() === "service_worker" && t.url().startsWith(`chrome-extension://${EXT_ID}/`), { timeout: 15000 });
  check(!!swTarget, `the extension loads with its fixed ID (${EXT_ID})`);
  const worker = await swTarget.worker();

  const tab = await browser.newPage();
  await tab.goto(base + "/", { waitUntil: "networkidle0" });
  await new Promise((r) => setTimeout(r, 500));
  const list = await worker.evaluate(async (pageUrl) => {
    const [t] = await chrome.tabs.query({ url: pageUrl });
    return t ? tdl.getMedia(t.id) : null;
  }, base + "/");
  const kinds = (list || []).map((m) => `${m.kind}:${new URL(m.url).pathname}`).sort();
  check(kinds.join() === "hls:/stream/master.m3u8,video:/files/clip.mp4", `finds the stream and the file, not the segment (${kinds.join(", ")})`);

  const cls = await worker.evaluate(() => [
    tdl.classify("https://a.test/x/manifest.mpd"),
    tdl.classify("https://a.test/api/play?id=1", "application/x-mpegURL"),
    tdl.classify("https://a.test/v.isml/Manifest"),
    tdl.classify("https://a.test/song.mp3"),
    tdl.classify("https://a.test/init.mp4"),
    tdl.classify("ftp://a.test/v.mp4"),
  ]);
  check(JSON.stringify(cls) === JSON.stringify(["dash", "hls", "mss", "audio", null, null]), `classifies like the app (${JSON.stringify(cls)})`);

  // Navigating the tab starts a new list.
  await tab.goto(base + "/nothing", { waitUntil: "networkidle0" }).catch(() => {});
  const after = await worker.evaluate(async (u) => {
    const [t] = await chrome.tabs.query({ url: u });
    return t ? (await tdl.getMedia(t.id)).length : -1;
  }, base + "/nothing");
  check(after === 0, "a new page in the tab starts an empty list");

  if (canNativeTest) {
    const ping = await worker.evaluate(async () => {
      try {
        return await chrome.runtime.sendNativeMessage("dev.thedownloader.companion", { type: "ping" });
      } catch (e) {
        return { transportError: String(e?.message ?? e) };
      }
    });
    const reached = ping && !ping.transportError && (ping.ok === true || /not running/.test(ping.error ?? ""));
    check(reached, `native messaging reaches the app's connector (${JSON.stringify(ping)})`);
  } else {
    console.log("- skipped the native messaging check: build the app first (cargo build)");
  }
} finally {
  await browser.close();
  server.close();
  rmSync(profile, { recursive: true, force: true });
}

console.log(failures.length ? `\n${failures.length} extension check(s) failed.` : "\nAll extension checks passed.");
process.exit(failures.length ? 1 : 0);
