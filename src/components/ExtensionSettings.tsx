import { useEffect, useState } from "react";
import { CircleCheck, CircleX, FolderOpen, Link2, Unlink } from "lucide-react";
import { api, errorText, type BrowserTarget } from "../lib/api";
import { useApp } from "../store";

/** Settings → Browser extension (ADR-0016): register the app with browsers, and find the extension. */
export function ExtensionSettings() {
  const notify = useApp((s) => s.notify);
  const [browsers, setBrowsers] = useState<BrowserTarget[] | null>(null);

  useEffect(() => {
    api.companionStatus().then(setBrowsers).catch(() => setBrowsers([]));
  }, []);

  async function run(fn: () => Promise<BrowserTarget[]>, done: string) {
    try {
      setBrowsers(await fn());
      notify({ kind: "success", text: done });
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  const present = (browsers ?? []).filter((b) => b.present);
  const anyMissing = present.some((b) => !b.connected);

  return (
    <section className="card settings">
      <h2>Browser extension</h2>
      <p className="muted small">
        Send videos from your usual browser (Chrome, Edge, Brave, Firefox), signed in as you are there. The extension
        lists the streams a page loads; "Send to The Downloader" opens the pick dialog here.
      </p>
      <div className="setting">
        <span className="label-like">Browsers</span>
        <div>
          {browsers && present.length === 0 && <p className="muted small">No supported browser was found.</p>}
          <ul className="lists">
            {present.map((b) => (
              <li key={b.id}>
                {b.connected ? <CircleCheck size={14} className="ok" aria-hidden /> : <CircleX size={14} className="muted" aria-hidden />}
                <span>{b.name}</span>
                <span className="muted small">{b.connected ? "connected" : "not connected"}</span>
                {b.connected ? (
                  <button className="link small" onClick={() => run(() => api.companionDisconnect(b.id), `Disconnected from ${b.name}`)}>
                    <Unlink size={13} aria-hidden /> Disconnect<span className="sr-only"> {b.name}</span>
                  </button>
                ) : (
                  <button className="link small" onClick={() => run(() => api.companionConnect(b.id), `Connected to ${b.name}`)}>
                    <Link2 size={13} aria-hidden /> Connect<span className="sr-only"> {b.name}</span>
                  </button>
                )}
              </li>
            ))}
          </ul>
          {anyMissing && (
            <button onClick={() => run(() => api.companionConnect(), "Connected to your browsers")}>
              <Link2 size={16} aria-hidden /> Connect all browsers
            </button>
          )}
          <p className="muted small">
            Connecting registers this app with the browser, so only The Downloader's own extension can reach it.
          </p>
        </div>
      </div>
      <div className="setting">
        <span className="label-like">The extension</span>
        <div>
          <button onClick={() => api.companionShowExtension().catch((e) => notify({ kind: "error", text: errorText(e) }))}>
            <FolderOpen size={16} aria-hidden /> Show the extension folder
          </button>
          <p className="muted small">
            Chrome, Edge, Brave: open chrome://extensions, switch on Developer mode, then "Load unpacked" and choose
            that folder. Firefox: about:debugging → This Firefox → "Load Temporary Add-on".
          </p>
        </div>
      </div>
    </section>
  );
}
