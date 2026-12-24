import { useEffect, useState } from "react";
import { Clock, Search, Star, Trash2, X } from "lucide-react";
import { api, errorText, type PlacesList } from "../lib/api";
import { host, timeAgo } from "../lib/format";
import { useApp } from "../store";
import { t } from "../i18n";

interface Props {
  kind: "bookmarks" | "history";
  /** Opens a page in the current tab. */
  onOpen: (url: string) => void;
}

/** Bookmarks or history in the browser's side panel, with a filter. */
export function PlacesPanel({ kind, onOpen }: Props) {
  const rev = useApp((s) => s.placesRev);
  const notify = useApp((s) => s.notify);
  const refreshPlaces = useApp((s) => s.refreshPlaces);
  const rememberHistory = useApp((s) => s.settings?.rememberHistory ?? true);
  const [query, setQuery] = useState("");
  const [list, setList] = useState<PlacesList | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);

  useEffect(() => {
    let current = true;
    const timer = window.setTimeout(() => {
      api
        .placesList(query)
        .then((l) => current && setList(l))
        .catch(() => current && setList({ bookmarks: [], history: [] }));
    }, 100);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [query, rev]);

  async function run(fn: () => Promise<unknown>) {
    try {
      await fn();
    } catch (e) {
      notify({ kind: "error", text: errorText(e) });
    }
    await refreshPlaces();
  }

  const isHistory = kind === "history";
  const rows = isHistory
    ? (list?.history ?? []).map((v) => ({ url: v.url, title: v.title, when: v.lastVisit }))
    : (list?.bookmarks ?? []).map((b) => ({ url: b.url, title: b.title, when: b.addedAt }));

  return (
    <>
      <div className="side-head">
        <h2>{isHistory ? t("History") : t("Bookmarks")}</h2>
        {isHistory && rows.length > 0 && !query && !confirmClear && (
          <button className="icon" aria-label={t("Clear history")} title={t("Clear history")} onClick={() => setConfirmClear(true)}>
            <Trash2 size={15} aria-hidden />
          </button>
        )}
      </div>

      {confirmClear && (
        <div className="notice warn small confirm" role="group" aria-label={t("Clear history")}>
          <span>{t("Remove every page from the history?")}</span>
          <div className="row">
            <button
              className="danger"
              autoFocus
              onClick={() => {
                setConfirmClear(false);
                void run(() => api.historyClear()).then(() => notify({ kind: "success", text: t("History cleared") }));
              }}
            >
              {t("Clear")}
            </button>
            <button onClick={() => setConfirmClear(false)}>{t("Cancel")}</button>
          </div>
        </div>
      )}

      <div className="input-icon small">
        <Search size={14} aria-hidden />
        <input
          type="search"
          aria-label={isHistory ? t("Search history") : t("Search bookmarks")}
          placeholder={isHistory ? t("Search history") : t("Search bookmarks")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </div>

      {isHistory && !rememberHistory && (
        <p className="muted small">{t("History is off. Turn it on in Settings → Browser.")}</p>
      )}

      {list && rows.length === 0 ? (
        <div className="empty small">
          {isHistory ? <Clock size={22} aria-hidden /> : <Star size={22} aria-hidden />}
          <p>
            {query
              ? isHistory
                ? t("Nothing in history matches.")
                : t("Nothing in bookmarks matches.")
              : isHistory
                ? t("Pages you visit will be listed here.")
                : t("No bookmarks yet. Use the star in the address bar (Ctrl/Cmd+D) to add the page you're on.")}
          </p>
        </div>
      ) : (
        <ul className="place-list">
          {rows.map((r) => {
            const label = r.title || host(r.url);
            return (
              <li key={r.url}>
                <button className="place" title={r.url} onClick={() => onOpen(r.url)}>
                  <span className="p-title">{label}</span>
                  <span className="muted small">
                    {host(r.url)} · {timeAgo(r.when)}
                  </span>
                </button>
                <button
                  className="icon"
                  aria-label={isHistory ? t("Remove {label} from history", { label }) : t("Remove bookmark {label}", { label })}
                  title={isHistory ? t("Remove from history") : t("Remove bookmark")}
                  onClick={() => run(() => (isHistory ? api.historyRemove(r.url) : api.bookmarkRemove(r.url)))}
                >
                  <X size={14} aria-hidden />
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </>
  );
}
