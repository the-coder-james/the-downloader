import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { CircleCheck, CircleX, FolderOpen, LoaderCircle, RefreshCw } from "lucide-react";
import { api, errorText, type Settings } from "../lib/api";
import { timeAgo } from "../lib/format";
import { useApp } from "../store";

/** yt-dlp versions are dates (2026.03.17). Sites change often, so old ones break. */
function ytdlpAgeDays(version: string | null): number | null {
  const m = version?.match(/^(\d{4})\.(\d{2})\.(\d{2})/);
  if (!m) return null;
  const built = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).getTime();
  return Math.floor((Date.now() - built) / 86_400_000);
}

const INSTALL_HINT: Record<string, string> = {
  "yt-dlp": "macOS: brew install yt-dlp · Windows: winget install yt-dlp.yt-dlp · Linux: pipx install yt-dlp",
  ffmpeg: "macOS: brew install ffmpeg · Windows: winget install Gyan.FFmpeg · Linux: your package manager",
  deno: "macOS: brew install deno · Windows: winget install DenoLand.Deno · Linux: curl -fsSL https://deno.land/install.sh | sh",
};

export function SettingsView() {
  const saved = useApp((s) => s.settings);
  const tools = useApp((s) => s.tools);
  const blocker = useApp((s) => s.blocker);
  const saveSettings = useApp((s) => s.saveSettings);
  const refreshTools = useApp((s) => s.refreshTools);
  const notify = useApp((s) => s.notify);
  const [draft, setDraft] = useState<Settings | null>(saved);
  const [allowText, setAllowText] = useState(saved?.adAllowlist.join("\n") ?? "");

  useEffect(() => {
    setDraft(saved);
    setAllowText(saved?.adAllowlist.join("\n") ?? "");
  }, [saved]);

  if (!draft) return <div className="view"><LoaderCircle className="spin" /></div>;
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setDraft({ ...draft, [k]: v });
  const dirty =
    JSON.stringify({ ...draft, adAllowlist: allowText.split(/\s+/).filter(Boolean) }) !== JSON.stringify(saved);

  async function pickFolder() {
    const dir = await open({ directory: true, defaultPath: draft!.downloadDir || undefined });
    if (typeof dir === "string") set("downloadDir", dir);
  }

  async function updateLists() {
    try {
      const failed = await api.updateFilterLists();
      notify(
        failed.length
          ? { kind: "warn", text: `Updated, but these lists failed: ${failed.join(", ")}` }
          : { kind: "success", text: "Filter lists updated" },
      );
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  return (
    <div className="view">
      <header className="view-head row-between">
        <div>
          <h1>Settings</h1>
          <p className="muted">Saved on this computer only.</p>
        </div>
        <button
          className="primary"
          disabled={!dirty}
          onClick={() => saveSettings({ ...draft, adAllowlist: allowText.split(/\s+/).filter(Boolean) })}
        >
          Save changes
        </button>
      </header>

      <section className="card settings">
        <h2>Downloads</h2>
        <div className="setting">
          <label htmlFor="dir">Save videos to</label>
          <div className="row grow">
            <input id="dir" type="text" value={draft.downloadDir} onChange={(e) => set("downloadDir", e.target.value)} />
            <button onClick={pickFolder}><FolderOpen size={16} /> Choose…</button>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="q">Default quality</label>
          <select id="q" value={draft.defaultQuality} onChange={(e) => set("defaultQuality", e.target.value as Settings["defaultQuality"])}>
            <option value="best">Best available</option>
            <option value="2160">Up to 4K (2160p)</option>
            <option value="1440">Up to 1440p</option>
            <option value="1080">Up to 1080p</option>
            <option value="720">Up to 720p</option>
            <option value="480">Up to 480p</option>
            <option value="360">Up to 360p</option>
            <option value="audio">Audio only</option>
          </select>
        </div>
        <div className="setting">
          <label htmlFor="c">Video file type</label>
          <select id="c" value={draft.container} onChange={(e) => set("container", e.target.value as Settings["container"])}>
            <option value="mp4">MP4 (plays everywhere)</option>
            <option value="mkv">MKV (keeps every codec)</option>
            <option value="webm">WebM</option>
          </select>
        </div>
        <div className="setting">
          <label htmlFor="a">Audio file type</label>
          <select id="a" value={draft.audioFormat} onChange={(e) => set("audioFormat", e.target.value as Settings["audioFormat"])}>
            <option value="mp3">MP3</option>
            <option value="m4a">M4A (AAC)</option>
            <option value="opus">Opus</option>
            <option value="best">Keep original</option>
          </select>
        </div>
        <div className="setting">
          <label htmlFor="mc">Downloads at the same time</label>
          <div>
            <input id="mc" type="number" min={1} max={8} value={draft.maxConcurrent} onChange={(e) => set("maxConcurrent", Number(e.target.value))} />
            <p className="muted small">Takes effect after you restart the app.</p>
          </div>
        </div>
      </section>

      <section className="card settings">
        <h2>Browser</h2>
        <div className="setting">
          <label htmlFor="home">Home page</label>
          <input id="home" type="url" value={draft.homePage} onChange={(e) => set("homePage", e.target.value)} />
        </div>
        <div className="setting">
          <label htmlFor="ov">"Download this video" button</label>
          <label className="switch">
            <input id="ov" type="checkbox" checked={draft.showOverlay} onChange={(e) => set("showOverlay", e.target.checked)} />
            Show it on videos when the pointer is over them
          </label>
        </div>
        <div className="setting">
          <label htmlFor="ck">Sign-ins for downloads</label>
          <div>
            <select id="ck" value={draft.cookieSource} onChange={(e) => set("cookieSource", e.target.value as Settings["cookieSource"])}>
              <option value="builtin">Use the built-in browser's sign-ins</option>
              <option value="none">Don't use any sign-ins</option>
              <option value="chrome">Use Chrome's sign-ins</option>
              <option value="firefox">Use Firefox's sign-ins</option>
              <option value="safari">Use Safari's sign-ins</option>
              <option value="edge">Use Edge's sign-ins</option>
              <option value="brave">Use Brave's sign-ins</option>
              <option value="chromium">Use Chromium's sign-ins</option>
              <option value="opera">Use Opera's sign-ins</option>
              <option value="vivaldi">Use Vivaldi's sign-ins</option>
            </select>
            <p className="muted small">
              Needed for videos you can only see when signed in. Cookies are passed to yt-dlp for that download
              only.
            </p>
          </div>
        </div>
      </section>

      <section className="card settings">
        <h2>Protection</h2>
        <div className="setting">
          <label htmlFor="ba">Ads and trackers</label>
          <label className="switch">
            <input id="ba" type="checkbox" checked={draft.blockAds} onChange={(e) => set("blockAds", e.target.checked)} />
            Block them in the built-in browser
          </label>
        </div>
        <div className="setting">
          <label htmlFor="bm">Malware and phishing</label>
          <label className="switch">
            <input id="bm" type="checkbox" checked={draft.blockMalware} onChange={(e) => set("blockMalware", e.target.checked)} />
            Block known dangerous sites
          </label>
        </div>
        <div className="setting">
          <label htmlFor="bp">Pop-ups</label>
          <label className="switch">
            <input id="bp" type="checkbox" checked={draft.blockPopups} onChange={(e) => set("blockPopups", e.target.checked)} />
            Block pop-up windows (you can still open one from the notice)
          </label>
        </div>
        <div className="setting">
          <label htmlFor="al">Allow ads on</label>
          <div>
            <textarea id="al" rows={3} placeholder="example.com" value={allowText} onChange={(e) => setAllowText(e.target.value)} />
            <p className="muted small">One site per line. Malware blocking still applies there.</p>
          </div>
        </div>
        <div className="setting">
          <span className="label-like">Filter lists</span>
          <div>
            <ul className="lists">
              {blocker?.lists.map((l) => (
                <li key={l.id}>
                  {l.downloaded ? <CircleCheck size={14} className="ok" /> : <CircleX size={14} className="muted" />}
                  <span>{l.name}</span>
                  <span className="muted small">{l.category === "ads" ? "ads" : "security"} · {timeAgo(l.updatedAt)}</span>
                </li>
              ))}
            </ul>
            <button onClick={updateLists} disabled={blocker?.updating}>
              {blocker?.updating ? <LoaderCircle size={16} className="spin" /> : <RefreshCw size={16} />} Update now
            </button>
          </div>
        </div>
      </section>

      <section className="card settings">
        <div className="card-head">
          <h2>Tools</h2>
          <button className="icon" aria-label="Check again" onClick={() => refreshTools()}><RefreshCw size={16} /></button>
        </div>
        {tools.map((t) => (
          <div className="setting" key={t.name}>
            <span className="label-like">{t.name}</span>
            <div>
              <p className={t.path ? "" : t.required ? "bad" : "muted"}>
                {t.path ? <CircleCheck size={14} className="ok" /> : <CircleX size={14} />}{" "}
                {t.path ? `${t.version ?? "found"} · ${t.path}` : t.required ? "Not found (required)" : "Not found (optional)"}
              </p>
              <p className="muted small">{t.purpose}</p>
              {t.name === "yt-dlp" && (ytdlpAgeDays(t.version) ?? 0) > 60 && (
                <p className="warn-text small">
                  This yt-dlp is {ytdlpAgeDays(t.version)} days old. Sites change often; update it if downloads fail
                  (brew upgrade yt-dlp, pipx upgrade yt-dlp, or yt-dlp -U).
                </p>
              )}
              {!t.path && <p className="muted small code">{INSTALL_HINT[t.name]}</p>}
              {t.name !== "deno" && (
                <input
                  type="text"
                  aria-label={`Custom path to ${t.name}`}
                  placeholder="Custom path (leave empty to find it automatically)"
                  value={t.name === "yt-dlp" ? draft.ytdlpPath : draft.ffmpegPath}
                  onChange={(e) => set(t.name === "yt-dlp" ? "ytdlpPath" : "ffmpegPath", e.target.value)}
                />
              )}
            </div>
          </div>
        ))}
      </section>

      <p className="muted small legal">
        Download only videos you have the right to save. The Downloader does not remove DRM or other copy protection.
      </p>
    </div>
  );
}
