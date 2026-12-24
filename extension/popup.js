"use strict";
const api = globalThis.browser ?? globalThis.chrome;
// Text comes from _locales/<language>/messages.json (the browser's language).
const msg = (key, ...subs) => api.i18n.getMessage(key, subs.map(String)) || key;
const KIND = { hls: "kindHls", dash: "kindDash", mss: "kindMss", video: "kindVideo", audio: "kindAudio" };
const $ = (id) => document.getElementById(id);
const NOT_CONNECTED = msg("notConnected");

document.documentElement.lang = api.i18n.getUILanguage?.() || "en";
for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = msg(el.dataset.i18n);

function fileName(url) {
  try {
    const u = new URL(url);
    return decodeURIComponent(u.pathname.split("/").filter(Boolean).pop() || u.host);
  } catch {
    return url;
  }
}

async function main() {
  const [tab] = await api.tabs.query({ active: true, currentWindow: true });
  const media = (await api.runtime.sendMessage({ cmd: "list", tabId: tab.id })) ?? [];
  const list = $("list");
  for (const m of media) {
    const li = document.createElement("li");
    const kind = Object.assign(document.createElement("span"), { className: "kind", textContent: KIND[m.kind] ? msg(KIND[m.kind]) : m.kind });
    const name = Object.assign(document.createElement("span"), { className: "name", textContent: fileName(m.url), title: m.url });
    let host = "";
    try { host = new URL(m.url).host; } catch {}
    const h = Object.assign(document.createElement("span"), { className: "host", textContent: host });
    li.append(kind, name, h);
    list.append(li);
  }
  $("empty").hidden = media.length > 0;

  const ping = await api.runtime.sendMessage({ cmd: "ping" });
  const status = $("status");
  if (ping?.ok) {
    status.textContent = ping.version ? msg("connectedVersion", ping.version) : msg("connected");
    status.className = "status ok";
  } else if (ping?.error === "notConnected") {
    status.textContent = NOT_CONNECTED;
    status.className = "status bad";
  } else {
    status.textContent = msg("notOpen");
    status.className = "status";
  }

  $("send").addEventListener("click", async () => {
    const button = $("send");
    const result = $("result");
    button.disabled = true;
    result.className = "result";
    result.textContent = msg("sending");
    const r = await api.runtime.sendMessage({ cmd: "send", tabId: tab.id });
    button.disabled = false;
    if (r?.ok) {
      result.textContent = msg("sent");
    } else {
      result.className = "result bad";
      result.textContent = r?.error === "notConnected" ? NOT_CONNECTED : msg("couldNotSend", r?.error ?? msg("noAnswer"));
    }
  });
}

main().catch((e) => {
  $("status").textContent = String(e?.message ?? e);
});
