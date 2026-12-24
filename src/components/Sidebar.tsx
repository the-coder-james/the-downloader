import { Download, Globe, ListVideo, Settings, ShieldCheck, TriangleAlert } from "lucide-react";
import { activeTab, useApp, type View } from "../store";
import { num, t, type Key } from "../i18n";

/** What a badge count means, for screen readers. */
const BADGE_MEANING: Partial<Record<View, Key>> = { queue: ", {n} in progress", browser: ", {n} found on this page" };

const ITEMS: { view: View; label: Key; Icon: typeof Download }[] = [
  { view: "download", label: "Link", Icon: Download },
  { view: "browser", label: "Browser", Icon: Globe },
  { view: "queue", label: "Downloads", Icon: ListVideo },
  { view: "settings", label: "Settings", Icon: Settings },
];

export function Sidebar({ inert }: { inert?: boolean }) {
  const view = useApp((s) => s.view);
  const setView = useApp((s) => s.setView);
  const jobs = useApp((s) => s.jobs);
  const detected = useApp((s) => s.detected);
  const pageUrl = useApp((s) => activeTab(s)?.url ?? "");
  const blocker = useApp((s) => s.blocker);
  const tools = useApp((s) => s.tools);

  const active = Object.values(jobs).filter((j) => ["queued", "downloading", "processing"].includes(j.status)).length;
  const found = pageUrl ? detected.filter((d) => d.pageUrl === pageUrl).length : 0;
  const missing = tools.some((t) => t.required && (!t.path || t.tooOld));
  const badge: Partial<Record<View, number>> = { queue: active, browser: found };

  return (
    <nav className="sidebar" aria-label={t("Main")} inert={inert}>
      <div className="brand">
        <span className="logo" aria-hidden>
          <Download size={18} strokeWidth={2.5} />
        </span>
        <span>The Downloader</span>
      </div>
      <ul>
        {ITEMS.map(({ view: v, label, Icon }) => (
          <li key={v}>
            <button
              className={view === v ? "on" : ""}
              aria-current={view === v ? "page" : undefined}
              title={t(label)}
              onClick={() => setView(v)}
            >
              <Icon size={18} aria-hidden />
              <span className="nav-label">{t(label)}</span>
              {badge[v] ? (
                <>
                  <span className="count" aria-hidden>{badge[v]}</span>
                  <span className="sr-only">{t(BADGE_MEANING[v]!, { n: badge[v]! })}</span>
                </>
              ) : null}
              {v === "settings" && missing ? (
                <>
                  <TriangleAlert size={14} className="bad" aria-hidden />
                  <span className="sr-only">{t(", a required tool is missing")}</span>
                </>
              ) : null}
            </button>
          </li>
        ))}
      </ul>
      <div className="sidebar-foot small">
        <ShieldCheck size={14} className={blocker?.adsEnabled || blocker?.malwareEnabled ? "ok" : "muted"} />
        <span>
          {blocker ? t("{n} blocked", { n: num(blocker.blockedAds + blocker.blockedMalware) }) : t("Shield starting…")}
        </span>
      </div>
    </nav>
  );
}
