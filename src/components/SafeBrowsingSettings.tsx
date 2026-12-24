import { useEffect, useState } from "react";
import { KeyRound, LoaderCircle, Trash2 } from "lucide-react";
import { api, errorText, type SafeBrowsingStatus, type Settings } from "../lib/api";
import { useApp } from "../store";
import { t } from "../i18n";
import { tr } from "../i18n/backend";

interface Props {
  draft: Settings;
  set: <K extends keyof Settings>(k: K, v: Settings[K]) => void;
}

/**
 * Google Safe Browsing (ADR-0014): the user's own API key, saved straight
 * into the system's credential store after Google accepts it. The key is
 * never shown again or kept in the settings file.
 */
export function SafeBrowsingSettings({ draft, set }: Props) {
  const notify = useApp((s) => s.notify);
  const [status, setStatus] = useState<SafeBrowsingStatus | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.safeBrowsingStatus().then(setStatus).catch(() => setStatus({ keySaved: false, lastError: null }));
  }, []);

  async function save() {
    setBusy(true);
    try {
      setStatus(await api.safeBrowsingSetKey(key.trim()));
      setKey("");
      notify({ kind: "success", text: t("Key checked with Google and saved in the system's credential store") });
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    setBusy(true);
    try {
      setStatus(await api.safeBrowsingClearKey());
      if (draft.safeBrowsing) set("safeBrowsing", false);
      notify({ kind: "success", text: t("Key removed") });
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  }

  const saved = !!status?.keySaved;
  return (
    <div className="setting">
      <label htmlFor="sb">{t("Google Safe Browsing")}</label>
      <div>
        <label className="switch">
          <input id="sb" type="checkbox" checked={draft.safeBrowsing && saved} disabled={!saved} onChange={(e) => set("safeBrowsing", e.target.checked)} />
          {t("Also check pages with Google Safe Browsing")}
        </label>
        {saved ? (
          <div className="row">
            <span className="muted small"><KeyRound size={13} aria-hidden /> {t("A key is saved in this computer's credential store.")}</span>
            <button className="ghost" onClick={remove} disabled={busy}>
              <Trash2 size={16} aria-hidden /> {t("Remove key")}
            </button>
          </div>
        ) : (
          <div className="row grow">
            <label className="sr-only" htmlFor="sb-key">{t("Google API key")}</label>
            <input
              id="sb-key"
              type="password"
              autoComplete="off"
              spellCheck={false}
              placeholder={t("Your Google API key")}
              value={key}
              onChange={(e) => setKey(e.target.value)}
            />
            <button onClick={save} disabled={busy || key.trim().length < 30}>
              {busy ? <LoaderCircle size={16} className="spin" aria-hidden /> : <KeyRound size={16} aria-hidden />} {t("Save key")}
            </button>
          </div>
        )}
        {status?.lastError && <p className="small bad">{tr(status.lastError)}</p>}
        <p className="muted small">
          {t(
            'Uses your own key, for the Safe Browsing API (non-commercial use only). Create one in the Google Cloud console: a project, the "Safe Browsing API" enabled, then an API key. The key is checked with Google, then kept in this computer\'s credential store (Keychain on macOS), not in the app\'s settings. Google never receives the pages you visit: the app sends short hash prefixes and compares Google\'s answers itself.',
          )}
        </p>
      </div>
    </div>
  );
}
