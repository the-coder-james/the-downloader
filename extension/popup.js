"use strict";
const api = globalThis.browser ?? globalThis.chrome;
const KIND = { hls: "HLS stream", dash: "DASH stream", mss: "Smooth stream", video: "Video file", audio: "Audio" };
const $ = (id) => document.getElementById(id);
const NOT_CONNECTED =
  "The app isn't connected to this browser. In The Downloader, open Settings → Browser extension → Connect browsers.";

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
    const kind = Object.assign(document.createElement("span"), { className: "kind", textContent: KIND[m.kind] ?? m.kind });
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
    status.textContent = `Connected to The Downloader${ping.version ? ` ${ping.version}` : ""}`;
    status.className = "status ok";
  } else if (ping?.error === "notConnected") {
    status.textContent = NOT_CONNECTED;
    status.className = "status bad";
  } else {
    status.textContent = "The Downloader isn't open. Sending will start it.";
    status.className = "status";
  }

  $("send").addEventListener("click", async () => {
    const button = $("send");
    const result = $("result");
    button.disabled = true;
    result.className = "result";
    result.textContent = "Sending…";
    const r = await api.runtime.sendMessage({ cmd: "send", tabId: tab.id });
    button.disabled = false;
    if (r?.ok) {
      result.textContent = "Sent. Choose the quality in The Downloader.";
    } else {
      result.className = "result bad";
      result.textContent = r?.error === "notConnected" ? NOT_CONNECTED : `Couldn't send: ${r?.error ?? "no answer"}`;
    }
  });
}

main().catch((e) => {
  $("status").textContent = String(e?.message ?? e);
});
