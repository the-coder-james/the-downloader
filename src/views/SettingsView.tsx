import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { CircleCheck, CircleX, FolderOpen, LoaderCircle, RefreshCw, Trash2 } from "lucide-react";
import { api, errorText, type Settings } from "../lib/api";
import { timeAgo } from "../lib/format";
import { useApp } from "../store";
import { DiagnosticsSettings, ToolsSettings } from "../components/ToolsSettings";
import { SafeBrowsingSettings } from "../components/SafeBrowsingSettings";
import { ExtensionSettings } from "../components/ExtensionSettings";
import { AppUpdateSettings } from "../components/AppUpdateSettings";
import { list, num, t } from "../i18n";
import { tr } from "../i18n/backend";

export function SettingsView() {
  const saved = useApp((s) => s.settings);
  const blocker = useApp((s) => s.blocker);
  const saveSettings = useApp((s) => s.saveSettings);
  const notify = useApp((s) => s.notify);
  const [draft, setDraft] = useState<Settings | null>(saved);
  const [allowText, setAllowText] = useState(saved?.adAllowlist.join("\n") ?? "");
  const [popupText, setPopupText] = useState(saved?.popupAllowlist.join("\n") ?? "");
  const [confirmClear, setConfirmClear] = useState(false);

  useEffect(() => {
    setDraft(saved);
    setAllowText(saved?.adAllowlist.join("\n") ?? "");
    setPopupText(saved?.popupAllowlist.join("\n") ?? "");
  }, [saved]);

  if (!draft) return <div className="view"><LoaderCircle className="spin" /></div>;
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setDraft({ ...draft, [k]: v });
  /** The settings with the two site lists from their text boxes. */
  const withLists = (s: Settings): Settings => ({
    ...s,
    adAllowlist: allowText.split(/\s+/).filter(Boolean),
    popupAllowlist: popupText.split(/\s+/).filter(Boolean),
  });
  const dirty =
    JSON.stringify(withLists(draft)) !== JSON.stringify(saved);

  async function pickFolder() {
    const dir = await open({ directory: true, defaultPath: draft!.downloadDir || undefined });
    if (typeof dir === "string") set("downloadDir", dir);
  }

  async function clearHistory() {
    setConfirmClear(false);
    try {
      await api.historyClear();
      void useApp.getState().refreshPlaces();
      notify({ kind: "success", text: t("History cleared") });
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  async function updateLists() {
    try {
      const failed = await api.updateFilterLists();
      notify(
        failed.length
          ? { kind: "warn", text: t("Updated, but these lists failed: {lists}", { lists: list(failed) }) }
          : { kind: "success", text: t("Filter lists updated") },
      );
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
  }

  return (
    <div className="view">
      <header className="view-head row-between">
        <div>
          <h1>{t("Settings")}</h1>
          <p className="muted">{t("Saved on this computer only.")}</p>
        </div>
        <button
          className="primary"
          disabled={!dirty}
          onClick={() => saveSettings(withLists(draft))}
        >
          {t("Save changes")}
        </button>
      </header>

      <section className="card settings">
        <h2>{t("Language")}</h2>
        <div className="setting">
          <label htmlFor="lang">{t("Interface language")}</label>
          <div>
            <select id="lang" value={draft.language} onChange={(e) => set("language", e.target.value as Settings["language"])}>
              <option value="system">{t("Same as the system")}</option>
              <option value="en" lang="en">English</option>
              <option value="ja" lang="ja">日本語</option>
            </select>
            <p className="muted small">{t("Changes when you save.")}</p>
          </div>
        </div>
      </section>

      <section className="card settings">
        <h2>{t("Downloads")}</h2>
        <div className="setting">
          <label htmlFor="dir">{t("Save videos to")}</label>
          <div className="row grow">
            <input id="dir" type="text" value={draft.downloadDir} onChange={(e) => set("downloadDir", e.target.value)} />
            <button onClick={pickFolder}><FolderOpen size={16} /> {t("Choose…")}</button>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="q">{t("Default quality")}</label>
          <select id="q" value={draft.defaultQuality} onChange={(e) => set("defaultQuality", e.target.value as Settings["defaultQuality"])}>
            <option value="best">{t("Best available")}</option>
            <option value="2160">{t("Up to 4K (2160p)")}</option>
            {["1440", "1080", "720", "480", "360"].map((p) => (
              <option key={p} value={p}>{t("Up to {p}p", { p })}</option>
            ))}
            <option value="audio">{t("Audio only")}</option>
          </select>
        </div>
        <div className="setting">
          <label htmlFor="c">{t("Video file type")}</label>
          <select id="c" value={draft.container} onChange={(e) => set("container", e.target.value as Settings["container"])}>
            <option value="mp4">{t("MP4 (plays everywhere)")}</option>
            <option value="mkv">{t("MKV (keeps every codec)")}</option>
            <option value="webm">WebM</option>
          </select>
        </div>
        <div className="setting">
          <label htmlFor="a">{t("Audio file type")}</label>
          <select id="a" value={draft.audioFormat} onChange={(e) => set("audioFormat", e.target.value as Settings["audioFormat"])}>
            <option value="mp3">MP3</option>
            <option value="m4a">M4A (AAC)</option>
            <option value="opus">Opus</option>
            <option value="best">{t("Keep original")}</option>
          </select>
        </div>
        <div className="setting">
          <label htmlFor="es">{t("Subtitles")}</label>
          <div>
            <select id="es" value={draft.embedSubtitles ? "embed" : "files"} onChange={(e) => set("embedSubtitles", e.target.value === "embed")}>
              <option value="embed">{t("Put them inside the video file")}</option>
              <option value="files">{t("Save them as .srt files next to the video")}</option>
            </select>
            <p className="muted small">{t("Only when you choose subtitles for a download. Audio-only downloads always get .srt files.")}</p>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="fn">{t("File names")}</label>
          <select id="fn" value={draft.fileNames} onChange={(e) => set("fileNames", e.target.value as Settings["fileNames"])}>
            <option value="title-id">{t('Title [id] — "Sunset timelapse [a1b2c3].mp4"')}</option>
            <option value="title">{t('Title only — "Sunset timelapse.mp4"')}</option>
            <option value="uploader-title">{t('Channel - title — "Example Studio - Sunset timelapse [a1b2c3].mp4"')}</option>
            <option value="date-title">{t('Date and title — "2026-12-24 Sunset timelapse [a1b2c3].mp4"')}</option>
          </select>
        </div>
        <div className="setting">
          <label htmlFor="rl">{t("Speed limit")}</label>
          <div>
            <input id="rl" type="text" className="short" placeholder={t("No limit")} value={draft.rateLimit} onChange={(e) => set("rateLimit", e.target.value)} />
            <p className="muted small">{t("Per download, in bytes per second: 500K, 2M, 1.5M. Leave empty for no limit.")}</p>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="px">{t("Proxy for downloads")}</label>
          <div>
            <input id="px" type="url" placeholder={t("None")} value={draft.downloadProxy} onChange={(e) => set("downloadProxy", e.target.value)} />
            <p className="muted small">{t("For yt-dlp's downloads: http://, https:// or socks5:// with a host and port. The built-in browser is not affected.")}</p>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="mc">{t("Downloads at the same time")}</label>
          <input id="mc" type="number" min={1} max={8} value={draft.maxConcurrent} onChange={(e) => set("maxConcurrent", Number(e.target.value))} />
        </div>
        <div className="setting">
          <label htmlFor="wc">{t("Copied links")}</label>
          <div>
            <label className="switch">
              <input id="wc" type="checkbox" checked={draft.watchClipboard} onChange={(e) => set("watchClipboard", e.target.checked)} />
              {t("Offer to download a video link I copy")}
            </label>
            <p className="muted small">
              {t("Checked only when you switch to this app, and only for links to video sites and video files. Off by default.")}
            </p>
          </div>
        </div>
      </section>

      <section className="card settings">
        <h2>{t("Browser")}</h2>
        <div className="setting">
          <label htmlFor="bmode">{t("Show pages")}</label>
          <div>
            <select id="bmode" value={draft.browserMode} onChange={(e) => set("browserMode", e.target.value as Settings["browserMode"])}>
              <option value="embedded">{t("In tabs inside this window")}</option>
              <option value="window">{t("In a separate window")}</option>
            </select>
            <p className="muted small">{t("Changing this closes the pages that are open.")}</p>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="rh">{t("History")}</label>
          <div>
            <label className="switch">
              <input id="rh" type="checkbox" checked={draft.rememberHistory} onChange={(e) => set("rememberHistory", e.target.checked)} />
              {t("Remember pages I visit, for address suggestions and the History list")}
            </label>
            {confirmClear ? (
              <div className="row" role="group" aria-label={t("Clear history")}>
                <span className="small">{t("Remove every page from the history? Bookmarks are kept.")}</span>
                <button className="danger" autoFocus onClick={clearHistory}>{t("Clear")}</button>
                <button onClick={() => setConfirmClear(false)}>{t("Cancel")}</button>
              </div>
            ) : (
              <div className="row">
                <button onClick={() => setConfirmClear(true)}>
                  <Trash2 size={16} aria-hidden /> {t("Clear history…")}
                </button>
              </div>
            )}
          </div>
        </div>
        <div className="setting">
          <label htmlFor="home">{t("Home page")}</label>
          <input id="home" type="url" value={draft.homePage} onChange={(e) => set("homePage", e.target.value)} />
        </div>
        <div className="setting">
          <label htmlFor="ov">{t('"Download this video" button')}</label>
          <label className="switch">
            <input id="ov" type="checkbox" checked={draft.showOverlay} onChange={(e) => set("showOverlay", e.target.checked)} />
            {t("Show it on videos when the pointer is over them")}
          </label>
        </div>
        <div className="setting">
          <label htmlFor="ck">{t("Sign-ins for downloads")}</label>
          <div>
            <select id="ck" value={draft.cookieSource} onChange={(e) => set("cookieSource", e.target.value as Settings["cookieSource"])}>
              <option value="builtin">{t("Use the built-in browser's sign-ins")}</option>
              <option value="none">{t("Don't use any sign-ins")}</option>
              {(
                [
                  ["chrome", "Chrome"],
                  ["firefox", "Firefox"],
                  ["safari", "Safari"],
                  ["edge", "Edge"],
                  ["brave", "Brave"],
                  ["chromium", "Chromium"],
                  ["opera", "Opera"],
                  ["vivaldi", "Vivaldi"],
                ] as const
              ).map(([value, browser]) => (
                <option key={value} value={value}>{t("Use {browser}'s sign-ins", { browser })}</option>
              ))}
            </select>
            <p className="muted small">
              {t("Needed for videos you can only see when signed in. Cookies are passed to yt-dlp for that download only.")}
            </p>
          </div>
        </div>
      </section>

      <section className="card settings">
        <h2>{t("Protection")}</h2>
        <div className="setting">
          <label htmlFor="ba">{t("Ads and trackers")}</label>
          <label className="switch">
            <input id="ba" type="checkbox" checked={draft.blockAds} onChange={(e) => set("blockAds", e.target.checked)} />
            {t("Block them in the built-in browser")}
          </label>
        </div>
        <div className="setting">
          <label htmlFor="bm">{t("Malware and phishing")}</label>
          <label className="switch">
            <input id="bm" type="checkbox" checked={draft.blockMalware} onChange={(e) => set("blockMalware", e.target.checked)} />
            {t("Block known dangerous sites")}
          </label>
        </div>
        <div className="setting">
          <label htmlFor="bp">{t("Pop-ups")}</label>
          <label className="switch">
            <input id="bp" type="checkbox" checked={draft.blockPopups} onChange={(e) => set("blockPopups", e.target.checked)} />
            {t("Block pop-up windows (you can still open one from the notice)")}
          </label>
        </div>
        <div className="setting">
          <label htmlFor="pal">{t("Allow pop-ups on")}</label>
          <div>
            <textarea id="pal" rows={2} placeholder="example.com" value={popupText} onChange={(e) => setPopupText(e.target.value)} />
            <p className="muted small">{t("One site per line. Its pages can open pop-ups, as new tabs. Dangerous sites are still blocked.")}</p>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="scr">{t("Anti-adblock fixes")}</label>
          <div>
            <label className="switch">
              <input id="scr" type="checkbox" checked={draft.scriptlets} onChange={(e) => set("scriptlets", e.target.checked)} />
              {t("Run uBlock-style scriptlets from the lists")}
            </label>
            {blocker && draft.scriptlets && blocker.scriptlets !== "off" && (
              <p className={`small ${blocker.scriptlets.startsWith("error") ? "bad" : "muted"}`}>{t("Status: {status}", { status: tr(blocker.scriptlets) })}</p>
            )}
            <p className="muted small">
              {t(
                'Small scripts that defuse "please disable your ad blocker" walls, from rules in the lists (mostly "uBlock filters" under More lists). They come from uBlock Origin {version}: downloaded once, each file checked against a checksum built into the app, and converted with Deno (Settings → Tools). Off where ads are allowed.',
                { version: "1.78.2" },
              )}
            </p>
          </div>
        </div>
        <SafeBrowsingSettings draft={draft} set={set} />
        <div className="setting">
          <label htmlFor="doh">{t("Private DNS")}</label>
          <div>
            <select id="doh" value={draft.dnsOverHttps} onChange={(e) => set("dnsOverHttps", e.target.value as Settings["dnsOverHttps"])}>
              <option value="off">{t("Off (use this computer's DNS)")}</option>
              <option value="cloudflare">Cloudflare (1.1.1.1)</option>
              <option value="quad9">{t("Quad9 (also blocks malware domains)")}</option>
              <option value="mullvad">{t("Mullvad (no logging)")}</option>
            </select>
            <p className="muted small">
              {t(
                "Looks up the sites the built-in browser opens over encrypted DNS-over-HTTPS, so your network can't see or change them. The provider sees them instead. If it can't be reached, pages won't load until you switch it off. Downloads by yt-dlp still use this computer's DNS.",
              )}
            </p>
          </div>
        </div>
        <div className="setting">
          <label htmlFor="al">{t("Allow ads on")}</label>
          <div>
            <textarea id="al" rows={3} placeholder="example.com" value={allowText} onChange={(e) => setAllowText(e.target.value)} />
            <p className="muted small">{t("One site per line. Malware blocking still applies there.")}</p>
          </div>
        </div>
        <div className="setting">
          <span className="label-like">{t("Filter lists")}</span>
          <div>
            <ul className="lists">
              {blocker?.lists.filter((l) => !l.optional).map((l) => (
                <li key={l.id}>
                  {l.downloaded ? <CircleCheck size={14} className="ok" /> : <CircleX size={14} className="muted" />}
                  <span>{l.name}</span>
                  <span className="muted small">{l.category === "ads" ? t("ads") : t("security")} · {timeAgo(l.updatedAt)}</span>
                </li>
              ))}
            </ul>
            <button onClick={updateLists} disabled={blocker?.updating}>
              {blocker?.updating ? <LoaderCircle size={16} className="spin" /> : <RefreshCw size={16} />} {t("Update now")}
            </button>
            {blocker?.fullUrlRules != null && (
              <p className="muted small">
                {blocker.fullUrlRules > 0
                  ? t("Full addresses are checked too: {n} rules in the browser's own content blocker.", { n: num(blocker.fullUrlRules) })
                  : t("The browser's content blocker is getting ready.")}
              </p>
            )}
          </div>
        </div>
        {(["More", "Regional"] as const).map((group) => (
          <div className="setting" key={group}>
            <span className="label-like" id={`lists-${group}`}>{group === "More" ? t("More lists") : t("Regional lists")}</span>
            <div role="group" aria-labelledby={`lists-${group}`} className="list-choices">
              {blocker?.lists.filter((l) => l.optional && l.group === group).map((l) => (
                <label className="switch" key={l.id}>
                  <input
                    type="checkbox"
                    checked={draft.extraLists.includes(l.id)}
                    onChange={(e) =>
                      set("extraLists", e.target.checked ? [...draft.extraLists, l.id] : draft.extraLists.filter((x) => x !== l.id))
                    }
                  />
                  {l.name}
                  {l.enabled && l.downloaded ? <span className="muted small">· {timeAgo(l.updatedAt)}</span> : null}
                </label>
              ))}
              {group === "More" && (
                <p className="muted small">{t('More lists block more, and can occasionally break a site: use "Allow ads on" for it. New lists are downloaded when you save.')}</p>
              )}
            </div>
          </div>
        ))}
      </section>

      <ExtensionSettings />

      <ToolsSettings draft={draft} set={set} />

      <AppUpdateSettings draft={draft} set={set} />

      <DiagnosticsSettings />

      <p className="muted small legal">
        {t("Download only videos you have the right to save. The Downloader does not remove DRM or other copy protection.")}
      </p>
    </div>
  );
}
