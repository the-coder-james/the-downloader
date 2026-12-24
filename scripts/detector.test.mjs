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

// The stub records invokes in the top frame (subframes relay to it), and the
// blob calls in whichever frame makes them. It also counts every blob request
// a frame sees, before the detector can hide it.
const STUB = `
  window.__reports = [];
  window.__blob = [];
  window.__sawPull = 0;
  window.addEventListener("message", (e) => { if (e.data && e.data.pull) window.__sawPull++; }, true);
  window.__TAURI_INTERNALS__ = {
    invoke: (cmd, args, options) => {
      if (cmd === "report_media") window.__reports.push(args.report);
      if (cmd === "blob_chunk") {
        const h = (options && options.headers) || {};
        window.__blob.push({ cmd, token: h["Tdl-Token"], offset: Number(h["Tdl-Offset"]), total: h["Tdl-Total"] ? Number(h["Tdl-Total"]) : null,
          len: args.byteLength, head: Array.from(new Uint8Array(args.slice(0, 8))) });
      }
      if (cmd === "blob_done") window.__blob.push({ cmd, ...args });
      if (cmd === "page_config") return Promise.resolve({ css: "#ad-box { display: none !important; }", overlay: true });
      return Promise.resolve(null);
    },
  };
`;

const pageHtml = (port, spyPort) => `<!doctype html><html><head><title>Test player</title></head><body>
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
<!-- A player that holds its video as one Blob (same origin as /embed). -->
<iframe src="http://localhost:${port}/blobembed" style="width:400px;height:240px"></iframe>
<!-- Another site on the page: must never see a save request. -->
<iframe src="http://127.0.0.1:${spyPort}/spy" style="width:100px;height:60px"></iframe>
</body></html>`;

const BLOB_SIZE = 5 * 1024 * 1024 + 123;
const BLOB_EMBED = `<!doctype html><html><body style="margin:0">
<video id="v" style="width:320px;height:180px;display:block;background:#000"></video>
<script>
  const bytes = new Uint8Array(${BLOB_SIZE});
  bytes.set([0, 0, 0, 0x18, 0x66, 0x74, 0x79, 0x70, 0x69, 0x73, 0x6f, 0x6d]); // ....ftypisom
  window.__blobUrl = URL.createObjectURL(new Blob([bytes], { type: "video/mp4" }));
  document.getElementById("v").src = window.__blobUrl;
</script></body></html>`;

const EMBED = `<!doctype html><html><body><script>fetch("/embed/movie.mpd")</script></body></html>`;

const server = createServer((req, res) => {
  const url = req.url || "/";
  if (url === "/") return res.writeHead(200, { "content-type": "text/html" }).end(pageHtml(server.address().port, spy.address().port));
  if (url === "/blobembed") return res.writeHead(200, { "content-type": "text/html" }).end(BLOB_EMBED);
  if (url === "/embed") return res.writeHead(200, { "content-type": "text/html" }).end(EMBED);
  if (url.endsWith(".m3u8")) return res.writeHead(200, { "content-type": "application/vnd.apple.mpegurl" }).end("#EXTM3U\n");
  if (url.startsWith("/api/playlist")) return res.writeHead(200, { "content-type": "application/x-mpegURL" }).end("#EXTM3U\n");
  if (url.endsWith(".mpd")) return res.writeHead(200, { "content-type": "application/dash+xml" }).end("<MPD/>");
  if (url.endsWith(".ts")) return res.writeHead(200, { "content-type": "video/mp2t" }).end("x");
  res.writeHead(404).end();
});
const spy = createServer((_req, res) => res.writeHead(200, { "content-type": "text/html" }).end("<!doctype html><p>other site</p>"));
await new Promise((r) => spy.listen(0, "127.0.0.1", r));
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}`;

const chrome = [
  process.env.CHROME_PATH,
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
].find((p) => p && existsSync(p));
// Site isolation off: puppeteer's evaluateOnNewDocument then reaches every
// frame reliably (with out-of-process iframes it sometimes misses one).
// Cross-origin rules (origin checks, postMessage targetOrigin) still apply.
const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  args: ["--disable-site-isolation-trials", "--disable-features=IsolateOrigins,site-per-process"],
});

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

  // A whole-file Blob in a cross-origin iframe.
  async function frameWithDetector(suffix) {
    const f = page.frames().find((x) => x.url().endsWith(suffix));
    if (f && (await f.evaluate(() => !!window.__tdlInstalled && Array.isArray(window.__blob)))) return f;
    throw new Error(`the detector did not load in the ${suffix} frame`);
  }
  const blobFrame = await frameWithDetector("/blobembed");
  const embedFrame = await frameWithDetector("/embed");
  const spyFrame = await frameWithDetector("/spy");
  const blobUrl = await blobFrame.evaluate(() => window.__blobUrl);
  await blobFrame.evaluate(() =>
    document.dispatchEvent(new KeyboardEvent("keydown", { altKey: true, shiftKey: true, code: "KeyD", key: "D", bubbles: true })),
  );
  await new Promise((r) => setTimeout(r, 100));
  r = await reports();
  const blobPick = r.find((x) => x.kind === "picked" && x.isBlob);
  check(!!blobPick && blobPick.blobUrl === blobUrl && blobPick.mime === "blob", "picking a video that plays a whole Blob carries its blob: URL");

  await page.evaluate((u) => window.__tdlPull("tok-1", u), blobUrl);
  await page.evaluate(() => window.__tdlPull("tok-2", "blob:http://localhost:1/not-made-here"));
  await blobFrame.waitForFunction(() => window.__blob.some((x) => x.cmd === "blob_done"), { timeout: 10_000 }).catch(() => {});
  const sent = await blobFrame.evaluate(() => window.__blob);
  const chunks = sent.filter((x) => x.cmd === "blob_chunk");
  const done = sent.find((x) => x.cmd === "blob_done");
  check(
    chunks.length === 2 && chunks[0].offset === 0 && chunks[1].offset === chunks[0].len && chunks[0].total === BLOB_SIZE && chunks[1].total === null,
    "the frame that made the blob sends it in order, with the size first",
  );
  check(chunks.every((c) => c.token === "tok-1") && chunks[0].head.slice(4, 8).join() === "102,116,121,112", "chunks carry the token and the file's own bytes");
  check(!!done && done.size === BLOB_SIZE && done.error === null && chunks.reduce((n, c) => n + c.len, 0) === BLOB_SIZE, "then says it is done, with the full size");
  const topSent = await page.evaluate(() => window.__blob.length);
  const embedSent = await embedFrame.evaluate(() => window.__blob.length);
  check(topSent === 0 && embedSent === 0, "frames that did not make the blob send nothing");
  const spySaw = await spyFrame.evaluate(() => window.__sawPull);
  const embedSaw = await embedFrame.evaluate(() => window.__sawPull);
  check(spySaw === 0 && embedSaw >= 1, "the request (and its token) only reaches frames of the blob's own origin");
} finally {
  await browser.close();
  server.close();
  spy.close();
}

console.log(failures.length ? `\n${failures.length} detector check(s) failed.` : "\nAll detector checks passed.");
process.exit(failures.length ? 1 : 0);
