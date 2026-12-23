// Tests src-tauri/src/detector.js in headless Chrome.
//
// Serves a tiny test site on 127.0.0.1, injects the detector into every frame
// before page scripts (as Tauri does) with a stub in place of Tauri's IPC that
// records every report, and checks what the detector reports.
//
//   npm run test:detector             # CHROME_PATH=... to pick a browser
import { createServer } from "node:http";
import { readFileSync, existsSync } from "node:fs";
import puppeteer from "puppeteer-core";

const DETECTOR = readFileSync(new URL("../src-tauri/src/detector.js", import.meta.url), "utf8").replace(
  "__TDL_TOKEN__",
  "test-token",
);

// The stub records invokes in the top frame (subframes relay to it).
const STUB = `
  window.__reports = [];
  window.__TAURI_INTERNALS__ = {
    invoke: (cmd, args) => {
      if (cmd === "report_media") window.__reports.push(args.report);
      if (cmd === "page_config") return Promise.resolve({ css: "#ad-box { display: none !important; }", overlay: true });
      return Promise.resolve(null);
    },
  };
`;

const pageHtml = (port) => `<!doctype html><html><head><title>Test player</title></head><body>
<div id="ad-box">AD</div>
<div id="player-host" style="width:640px;height:360px"></div>
<script>
  // A custom element with its video in an open shadow root.
  const host = document.getElementById("player-host");
  const root = host.attachShadow({ mode: "open" });
  const v = document.createElement("video");
  v.style.width = "640px"; v.style.height = "360px"; v.style.display = "block"; v.style.background = "#000";
  root.appendChild(v);
  // Like hls.js: fetch the manifest, then segments.
  fetch("/stream/master.m3u8").then(r => r.text());
  fetch("/stream/seg-1.ts");
  const x = new XMLHttpRequest(); x.open("GET", "/api/playlist?id=7"); x.send();
</script>
<!-- Cross-origin, like real embedded players: localhost is not 127.0.0.1. -->
<iframe src="http://localhost:${port}/embed" style="width:400px;height:240px"></iframe>
</body></html>`;

const EMBED = `<!doctype html><html><body><script>fetch("/embed/movie.mpd")</script></body></html>`;

const server = createServer((req, res) => {
  const url = req.url || "/";
  if (url === "/") return res.writeHead(200, { "content-type": "text/html" }).end(pageHtml(server.address().port));
  if (url === "/embed") return res.writeHead(200, { "content-type": "text/html" }).end(EMBED);
  if (url.endsWith(".m3u8")) return res.writeHead(200, { "content-type": "application/vnd.apple.mpegurl" }).end("#EXTM3U\n");
  if (url.startsWith("/api/playlist")) return res.writeHead(200, { "content-type": "application/x-mpegURL" }).end("#EXTM3U\n");
  if (url.endsWith(".mpd")) return res.writeHead(200, { "content-type": "application/dash+xml" }).end("<MPD/>");
  if (url.endsWith(".ts")) return res.writeHead(200, { "content-type": "video/mp2t" }).end("x");
  res.writeHead(404).end();
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}`;

const chrome = [
  process.env.CHROME_PATH,
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
].find((p) => p && existsSync(p));
const browser = await puppeteer.launch({ executablePath: chrome, headless: true, args: ["--site-per-process"] });

const failures = [];
const check = (ok, what) => {
  console.log(`${ok ? "✓" : "✗"} ${what}`);
  if (!ok) failures.push(what);
};

try {
  const page = await browser.newPage();
  await page.setViewport({ width: 1000, height: 800 });
  // Tauri injects into every frame; puppeteer's evaluateOnNewDocument does too.
  await page.evaluateOnNewDocument(STUB + DETECTOR);
  await page.goto(base + "/", { waitUntil: "networkidle0" });
  await new Promise((r) => setTimeout(r, 300));
  const reports = () => page.evaluate(() => window.__reports);

  let r = await reports();
  const urls = r.filter((x) => x.kind === "stream").map((x) => x.url);
  check(urls.includes(base + "/stream/master.m3u8"), "fetch of a .m3u8 is reported");
  check(urls.includes(base + "/api/playlist?id=7"), "an XHR without extension is reported from its Content-Type");
  check(!urls.some((u) => u.endsWith(".ts")), "stream segments (.ts) are not reported");
  const embedded = urls.find((u) => u.endsWith("/embed/movie.mpd"));
  check(!!embedded && embedded.startsWith("http://localhost:"), "a manifest loaded in a cross-origin iframe is relayed to the top frame");
  check(new Set(urls).size === urls.length, "each URL is reported once");

  const hidden = await page.$eval("#ad-box", (el) => getComputedStyle(el).display);
  check(hidden === "none", "cosmetic CSS from page_config hides matching elements");

  // Keyboard pick finds the video inside the shadow root.
  await page.keyboard.down("Alt");
  await page.keyboard.down("Shift");
  await page.keyboard.press("KeyD");
  await page.keyboard.up("Shift");
  await page.keyboard.up("Alt");
  r = await reports();
  const picked = r.find((x) => x.kind === "picked");
  check(!!picked, "Alt+Shift+D picks a video inside an open shadow root");
  check(!!picked && picked.candidates.includes(base + "/stream/master.m3u8"), "the pick carries the streams seen on the page");

  // Hovering the shadow-root video shows the button.
  await page.mouse.move(300, 200);
  await page.mouse.move(320, 210);
  await new Promise((r) => setTimeout(r, 250));
  const shown = await page.evaluate(() => {
    const host = document.querySelector("tdl-overlay");
    return !!host;
  });
  check(shown, "hovering the video adds the Download button");

  // Single-page navigation.
  await page.evaluate(() => history.pushState({}, "", "/watch/42"));
  await new Promise((r) => setTimeout(r, 100));
  r = await reports();
  const nav = r.find((x) => x.kind === "navigated");
  check(!!nav && nav.url === base + "/watch/42", "history.pushState is reported as a navigation");
} finally {
  await browser.close();
  server.close();
}

console.log(failures.length ? `\n${failures.length} detector check(s) failed.` : "\nAll detector checks passed.");
process.exit(failures.length ? 1 : 0);
