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

// Like the app, only the top frame has IPC: the stub records its invokes there,
// including the save and record calls subframes relay to it. Subframes count
// the relays they start. Every frame counts the blob requests it sees, before
// the detector can hide them.
const STUB = `
  window.__reports = [];
  window.__blob = [];
  window.__sawPull = 0;
  window.__relayed = 0;
  window.addEventListener("message", (e) => { if (e.data && (e.data.pull || e.data.record || e.data.recordStop)) window.__sawPull++; }, true);
  if (window !== window.top) {
    const Channel = window.MessageChannel;
    window.MessageChannel = function () { window.__relayed++; return new Channel(); };
  } else window.__TAURI_INTERNALS__ = {
    invoke: (cmd, args, options) => {
      if (cmd === "report_media") window.__reports.push(args.report);
      if (cmd === "blob_chunk") {
        const h = (options && options.headers) || {};
        window.__blob.push({ cmd, token: h["Tdl-Token"], offset: Number(h["Tdl-Offset"]), total: h["Tdl-Total"] ? Number(h["Tdl-Total"]) : null,
          len: args.byteLength, head: Array.from(new Uint8Array(args.slice(0, 8))) });
      }
      if (cmd === "blob_done") window.__blob.push({ cmd, ...args });
      if (cmd === "mse_chunk") {
        const h = (options && options.headers) || {};
        window.__blob.push({ cmd, token: h["Tdl-Token"], track: Number(h["Tdl-Track"]), kind: h["Tdl-Kind"], mime: h["Tdl-Mime"] || null,
          len: args.byteLength, head: Array.from(args.slice(0, 4)) });
      }
      if (cmd === "mse_end") window.__blob.push({ cmd, ...args });
      if (cmd === "page_config") {
        (window.__configs = window.__configs || []).push((args && args.frameUrl) || null);
        return Promise.resolve({ css: "#ad-box { display: none !important; }", overlay: true });
      }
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
<!-- A MediaSource player (same origin as /embed). -->
<iframe src="http://localhost:${port}/msembed" style="width:400px;height:240px"></iframe>
<!-- Another site on the page: must never see a save request. -->
<iframe src="http://127.0.0.1:${spyPort}/spy" style="width:100px;height:60px"></iframe>
</body></html>`;

// A 1-second 64x36 VP9 WebM; the init segment ends where the first Cluster starts.
const WEBM_B64 = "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";
const WEBM = Buffer.from(WEBM_B64, "base64");
const WEBM_INIT_LEN = WEBM.indexOf(Buffer.from([0x1f, 0x43, 0xb6, 0x75]));
const MS_EMBED = `<!doctype html><html><body style="margin:0">
<video id="v" muted style="width:320px;height:180px;display:block;background:#000"></video>
<video id="drm" muted style="width:120px;height:68px;display:block"></video>
<script>
  const bytes = Uint8Array.from(atob("${WEBM_B64}"), (c) => c.charCodeAt(0));
  const init = bytes.slice(0, ${WEBM_INIT_LEN});
  const media = bytes.slice(${WEBM_INIT_LEN});
  const ms = new MediaSource();
  window.__msUrl = URL.createObjectURL(ms);
  document.getElementById("v").src = window.__msUrl;
  window.__ready = new Promise((ready) => ms.addEventListener("sourceopen", () => {
    const sb = ms.addSourceBuffer('video/webm; codecs="vp9"');
    sb.addEventListener("updateend", ready, { once: true });
    sb.appendBuffer(init);
    window.__appendMedia = () => new Promise((done) => { sb.addEventListener("updateend", done, { once: true }); sb.appendBuffer(media); });
    window.__end = () => ms.endOfStream();
  }));
  // A player that uses EME (DRM): must never be recorded.
  const ms2 = new MediaSource();
  window.__drmUrl = URL.createObjectURL(ms2);
  const d = document.getElementById("drm");
  d.src = window.__drmUrl;
  Object.defineProperty(d, "mediaKeys", { get: () => ({}) });
</script></body></html>`;

const BLOB_SIZE = 5 * 1024 * 1024 + 123;
const BLOB_EMBED = `<!doctype html><html><body style="margin:0">
<video id="v" style="width:320px;height:180px;display:block;background:#000"></video>
<script>
  const bytes = new Uint8Array(${BLOB_SIZE});
  bytes.set([0, 0, 0, 0x18, 0x66, 0x74, 0x79, 0x70, 0x69, 0x73, 0x6f, 0x6d]); // ....ftypisom
  window.__blobUrl = URL.createObjectURL(new Blob([bytes], { type: "video/mp4" }));
  document.getElementById("v").src = window.__blobUrl;
</script></body></html>`;

const EMBED = `<!doctype html><html><body><div id="ad-box">AD</div><script>fetch("/embed/movie.mpd")</script></body></html>`;

const server = createServer((req, res) => {
  const url = req.url || "/";
  if (url === "/") return res.writeHead(200, { "content-type": "text/html" }).end(pageHtml(server.address().port, spy.address().port));
  if (url === "/blobembed") return res.writeHead(200, { "content-type": "text/html" }).end(BLOB_EMBED);
  if (url === "/msembed") return res.writeHead(200, { "content-type": "text/html" }).end(MS_EMBED);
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

  // A page faking the shortcut gets nothing (it would open the pick dialog
  // and start probes without the user).
  const pickedBefore = (await reports()).filter((x) => x.kind === "picked").length;
  await page.evaluate(() => {
    for (const target of [document, document.body, window]) {
      target.dispatchEvent(new KeyboardEvent("keydown", { altKey: true, shiftKey: true, code: "KeyD", key: "D", bubbles: true }));
    }
  });
  await new Promise((r) => setTimeout(r, 200));
  check((await reports()).filter((x) => x.kind === "picked").length === pickedBefore, "a shortcut faked by the page picks nothing");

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
  /** A real Alt+Shift+D in a frame (the detector ignores keys a page makes up). */
  async function pressPick(frame) {
    await frame.evaluate(() => {
      document.body.tabIndex = -1;
      document.body.focus();
    });
    await page.keyboard.down("Alt");
    await page.keyboard.down("Shift");
    await page.keyboard.press("KeyD");
    await page.keyboard.up("Shift");
    await page.keyboard.up("Alt");
  }
  await pressPick(blobFrame);
  await new Promise((r) => setTimeout(r, 100));
  r = await reports();
  const blobPick = r.find((x) => x.kind === "picked" && x.isBlob);
  check(!!blobPick && blobPick.blobUrl === blobUrl && blobPick.mime === "blob", "picking a video that plays a whole Blob carries its blob: URL");

  check(await blobFrame.evaluate(() => !window.__TAURI_INTERNALS__), "the iframe has no IPC of its own, as in the app");
  // Element-hiding rules reach the cross-origin iframe too, for its own address.
  await embedFrame.waitForFunction(() => getComputedStyle(document.getElementById("ad-box")).display === "none", { timeout: 5000 }).catch(() => {});
  check((await embedFrame.evaluate(() => getComputedStyle(document.getElementById("ad-box")).display)) === "none", "an embedded frame gets the element-hiding rules for its own address");
  check((await page.evaluate(() => window.__configs || [])).some((u) => u && u.endsWith("/embed")), "it asks with its own address, through the top frame");
  const relaysBefore = { blob: await blobFrame.evaluate(() => window.__relayed), embed: await embedFrame.evaluate(() => window.__relayed) };
  await page.evaluate((u) => window.__tdlPull("tok-1", u), blobUrl);
  await page.evaluate(() => window.__tdlPull("tok-2", "blob:http://localhost:1/not-made-here"));
  await page.waitForFunction(() => window.__blob.some((x) => x.cmd === "blob_done"), { timeout: 10_000 }).catch(() => {});
  const sent = await page.evaluate(() => window.__blob);
  const chunks = sent.filter((x) => x.cmd === "blob_chunk");
  const done = sent.find((x) => x.cmd === "blob_done");
  check(
    chunks.length === 2 && chunks[0].offset === 0 && chunks[1].offset === chunks[0].len && chunks[0].total === BLOB_SIZE && chunks[1].total === null,
    "the frame that made the blob sends it through the top frame, in order, with the size first",
  );
  check(chunks.every((c) => c.token === "tok-1") && chunks[0].head.slice(4, 8).join() === "102,116,121,112", "chunks carry the token and the file's own bytes");
  check(!!done && done.size === BLOB_SIZE && done.error === null && chunks.reduce((n, c) => n + c.len, 0) === BLOB_SIZE, "then says it is done, with the full size");
  const blobRelays = (await blobFrame.evaluate(() => window.__relayed)) - relaysBefore.blob;
  const embedRelays = (await embedFrame.evaluate(() => window.__relayed)) - relaysBefore.embed;
  check(blobRelays === chunks.length + 1 && embedRelays === 0 && !sent.some((x) => x.token === "tok-2"), "frames that did not make the blob send nothing");
  const spySaw = await spyFrame.evaluate(() => window.__sawPull);
  const embedSaw = await embedFrame.evaluate(() => window.__sawPull);
  check(spySaw === 0 && embedSaw >= 1, "the request (and its token) only reaches frames of the blob's own origin");

  // Recording from a MediaSource player in a cross-origin iframe.
  const msFrame = await frameWithDetector("/msembed");
  await msFrame.evaluate(() => window.__ready);
  const msUrl = await msFrame.evaluate(() => window.__msUrl);
  await pressPick(msFrame);
  await new Promise((r) => setTimeout(r, 100));
  r = await reports();
  const msPick = r.find((x) => x.kind === "picked" && x.mseUrl);
  check(!!msPick && msPick.mseUrl === msUrl && msPick.mime === "mse", "picking a MediaSource video carries its blob: URL");

  const msSent = () => page.evaluate(() => window.__blob);
  await page.evaluate((u) => window.__tdlRecord("rec-1", u), msUrl);
  await page.waitForFunction(() => window.__blob.some((x) => x.token === "rec-1"), { timeout: 5000 }).catch(() => {});
  let rec = (await msSent()).filter((x) => x.token === "rec-1");
  check(
    rec.length === 1 && rec[0].kind === "init" && rec[0].track === 0 && rec[0].len === WEBM_INIT_LEN && rec[0].head.join() === "26,69,223,163" && /webm/.test(rec[0].mime),
    "a recording starts with the init segment the player had already appended",
  );
  await msFrame.evaluate(() => window.__appendMedia());
  await msFrame.evaluate(() => window.__end());
  await page.waitForFunction(() => window.__blob.some((x) => x.cmd === "mse_end" && x.token === "rec-1"), { timeout: 5000 }).catch(() => {});
  rec = (await msSent()).filter((x) => x.token === "rec-1");
  check(rec[1] && rec[1].kind === "media" && rec[1].len === WEBM.length - WEBM_INIT_LEN, "then every buffer the player appends, in order");
  check(rec[2] && rec[2].cmd === "mse_end" && rec[2].reason === "ended" && rec.length === 3, "and ends when the player reaches the end of the stream");

  await page.evaluate((u) => window.__tdlRecord("rec-2", u), msUrl);
  await new Promise((r) => setTimeout(r, 200));
  await page.evaluate(() => window.__tdlRecordStop("rec-2"));
  await page.waitForFunction(() => window.__blob.some((x) => x.cmd === "mse_end" && x.token === "rec-2"), { timeout: 5000 }).catch(() => {});
  const stopped = (await msSent()).find((x) => x.cmd === "mse_end" && x.token === "rec-2");
  check(!!stopped && stopped.reason === "stopped", "Stop and save ends a recording");

  const drmUrl = await msFrame.evaluate(() => window.__drmUrl);
  await page.evaluate((u) => window.__tdlRecord("rec-drm", u), drmUrl);
  await page.waitForFunction(() => window.__blob.some((x) => x.token === "rec-drm"), { timeout: 5000 }).catch(() => {});
  const drm = (await msSent()).filter((x) => x.token === "rec-drm");
  check(drm.length === 1 && drm[0].cmd === "mse_end" && drm[0].reason === "drm", "a player that uses EME (DRM) is refused: no data, only \"drm\"");
  check((await spyFrame.evaluate(() => window.__sawPull)) === 0, "recording requests never reach a frame of another origin");
} finally {
  await browser.close();
  server.close();
  spy.close();
}

console.log(failures.length ? `\n${failures.length} detector check(s) failed.` : "\nAll detector checks passed.");
process.exit(failures.length ? 1 : 0);
