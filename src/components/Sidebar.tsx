import { Download, Globe, ListVideo, Settings, ShieldCheck, TriangleAlert } from "lucide-react";
import { useApp, type View } from "../store";

const ITEMS: { view: View; label: string; Icon: typeof Download }[] = [
  { view: "download", label: "Link", Icon: Download },
  { view: "browser", label: "Browser", Icon: Globe },
  { view: "queue", label: "Downloads", Icon: ListVideo },
  { view: "settings", label: "Settings", Icon: Settings },
];

export function Sidebar() {
  const view = useApp((s) => s.view);
  const setView = useApp((s) => s.setView);
  const jobs = useApp((s) => s.jobs);
  const detected = useApp((s) => s.detected);
  const browser = useApp((s) => s.browser);
  const blocker = useApp((s) => s.blocker);
  const tools = useApp((s) => s.tools);

  const active = Object.values(jobs).filter((j) => ["queued", "downloading", "processing"].includes(j.status)).length;
  const found = browser.url ? detected.filter((d) => d.pageUrl === browser.url).length : 0;
  const missing = tools.some((t) => t.required && !t.path);
  const badge: Partial<Record<View, number>> = { queue: active, browser: found };

  return (
    <nav className="sidebar" aria-label="Main">
      <div className="brand">
        <span className="logo" aria-hidden>
          <Download size={18} strokeWidth={2.5} />
        </span>
        <span>The Downloader</span>
      </div>
      <ul>
        {ITEMS.map(({ view: v, label, Icon }) => (
          <li key={v}>
            <button className={view === v ? "on" : ""} aria-current={view === v ? "page" : undefined} onClick={() => setView(v)}>
              <Icon size={18} />
              <span>{label}</span>
              {badge[v] ? <span className="count">{badge[v]}</span> : null}
              {v === "settings" && missing ? <TriangleAlert size={14} className="bad" aria-label="A required tool is missing" /> : null}
            </button>
          </li>
        ))}
      </ul>
      <div className="sidebar-foot small">
        <ShieldCheck size={14} className={blocker?.adsEnabled || blocker?.malwareEnabled ? "ok" : "muted"} />
        <span>
          {blocker ? `${(blocker.blockedAds + blocker.blockedMalware).toLocaleString()} blocked` : "Shield starting…"}
        </span>
      </div>
    </nav>
  );
}
