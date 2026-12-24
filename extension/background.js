// The Downloader companion: watches the network for streams and media
// files per tab (read-only: it never blocks or changes a request), and sends
// "download this" to the app through native messaging. The app opens its pick
// dialog; nothing downloads without the user choosing there.
"use strict";

const api = globalThis.browser ?? globalThis.chrome;
const HOST = "dev.thedownloader.companion";
const MAX_PER_TAB = 50;

const MEDIA_EXT = /\.(m3u8|mpd|mp4|webm|mov|m4v|mkv|flv|ogv|m4a|mp3|ogg|opus|wav|flac)(?:[?#]|$)/i;
const ISM = /\.isml?\/manifest/i;
const MEDIA_MIME = /(mpegurl|dash\+xml|vnd\.ms-sstr\+xml|^video\/|^audio\/)/i;
const SEGMENT_EXT = /\.(ts|m4s|m4f|cmfv|cmfa|vtt|key|aac)(?:[?#]|$)/i;
const SEGMENT_MIME = /(mp2t|iso\.segment|audio\/aac)/i;
const SEGMENT_NAME = /\/(seg|init|chunk|frag)[^/]*$/i;

/** "hls", "dash", "mss", "video", "audio" or null, like the app's own classify(). */
function classify(url, mime) {
  let path;
  try {
    const u = new URL(url);
    if (!/^https?:$/.test(u.protocol)) return null;
    path = u.pathname.toLowerCase();
  } catch {
    return null;
  }
  mime = (mime || "").toLowerCase().split(";")[0].trim();
  if (mime.includes("mpegurl") || path.endsWith(".m3u8")) return "hls";
  if (mime.includes("dash+xml") || path.endsWith(".mpd")) return "dash";
  if (ISM.test(path)) return "mss";
  if (SEGMENT_EXT.test(path) || SEGMENT_MIME.test(mime)) return null;
  const media = MEDIA_EXT.exec(path);
  if ((media || MEDIA_MIME.test(mime)) && !SEGMENT_NAME.test(path)) {
    if (/^audio\//.test(mime) || (media && /^(m4a|mp3|ogg|opus|wav|flac)$/i.test(media[1]))) return "audio";
    return "video";
  }
  return null;
}

// Per-tab lists live in session storage, so they survive the service worker
// being stopped (Chromium stops idle workers).
const key = (tabId) => `tab:${tabId}`;

async function getMedia(tabId) {
  const got = await api.storage.session.get(key(tabId));
  return got[key(tabId)] ?? [];
}

async function setMedia(tabId, list) {
  await api.storage.session.set({ [key(tabId)]: list });
  const n = list.filter((m) => m.kind !== "audio").length;
  api.action.setBadgeText({ tabId, text: n ? String(Math.min(n, 99)) : "" }).catch(() => {});
  api.action.setBadgeBackgroundColor?.({ tabId, color: "#6d28d9" })?.catch?.(() => {});
}

// Responses arrive together: changes to a tab's list run one at a time, or
// a read-modify-write would overwrite another's.
const queues = new Map();
function inOrder(tabId, fn) {
  const next = (queues.get(tabId) ?? Promise.resolve()).then(fn, fn);
  queues.set(tabId, next.catch(() => {}));
  return next;
}

function addMedia(tabId, url, mime) {
  const kind = classify(url, mime);
  if (!kind || tabId < 0) return Promise.resolve();
  return inOrder(tabId, async () => {
    const list = await getMedia(tabId);
    if (list.some((m) => m.url === url)) return;
    list.push({ url, kind, mime: mime || null, at: Date.now() });
    await setMedia(tabId, list.slice(-MAX_PER_TAB));
  });
}

api.webRequest.onHeadersReceived.addListener(
  (d) => {
    if (d.type === "main_frame") return;
    const ct = (d.responseHeaders || []).find((h) => h.name.toLowerCase() === "content-type")?.value;
    addMedia(d.tabId, d.url, ct).catch(() => {});
  },
  { urls: ["<all_urls>"] },
  ["responseHeaders"],
);

// A new page in the tab: start a new list.
api.webRequest.onBeforeRequest.addListener(
  (d) => {
    if (d.type === "main_frame" && d.tabId >= 0) inOrder(d.tabId, () => setMedia(d.tabId, [])).catch(() => {});
  },
  { urls: ["<all_urls>"], types: ["main_frame"] },
);
api.tabs.onRemoved.addListener((tabId) => api.storage.session.remove(key(tabId)).catch(() => {}));

/** Sends to the app. Resolves to its reply ({ ok, error }). */
async function sendToApp(message) {
  try {
    return await api.runtime.sendNativeMessage(HOST, message);
  } catch (e) {
    return { ok: false, error: "notConnected", detail: String(e?.message ?? e) };
  }
}

async function sendTab(tab, targetUrl) {
  const streams = (await getMedia(tab.id)).map((m) => ({ url: m.url, mime: m.mime }));
  return sendToApp({ type: "send", pageUrl: tab.url ?? "", pageTitle: tab.title ?? "", targetUrl: targetUrl ?? null, streams });
}

api.runtime.onInstalled.addListener(() => {
  api.contextMenus.create({
    id: "tdl-send",
    title: api.i18n.getMessage("menuDownload") || "Download with The Downloader",
    contexts: ["video", "audio", "link", "page"],
  });
});

api.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId !== "tdl-send" || !tab) return;
  const target = [info.srcUrl, info.linkUrl].find((u) => u && /^https?:/i.test(u));
  sendTab(tab, target).catch(() => {});
});

// The popup asks for the list, the app's status, and to send.
api.runtime.onMessage.addListener((msg, sender, reply) => {
  (async () => {
    if (msg?.cmd === "list") return getMedia(msg.tabId);
    if (msg?.cmd === "ping") return sendToApp({ type: "ping" });
    if (msg?.cmd === "send") return sendTab(await api.tabs.get(msg.tabId), msg.targetUrl);
    return null;
  })().then(reply, (e) => reply({ ok: false, error: String(e) }));
  return true; // reply comes later
});

// For tests: the background's own functions.
globalThis.tdl = { classify, getMedia, sendTab };
