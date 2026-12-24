import { useEffect, useRef, useState } from "react";
import { CircleCheck, CircleX, Info, TriangleAlert, X } from "lucide-react";
import { useApp, type Toast } from "../store";
import { t as tr } from "../i18n";

const ICON = { info: Info, success: CircleCheck, warn: TriangleAlert, error: CircleX };

function ToastItem({ t, onDismiss }: { t: Toast; onDismiss: () => void }) {
  // Paused while the pointer or keyboard focus is on it (WCAG 2.2.1).
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const paused = hovered || focused;
  const dismissRef = useRef(onDismiss);
  dismissRef.current = onDismiss;

  useEffect(() => {
    if (paused) return;
    const ms = t.action ? 10_000 : t.kind === "error" ? 8_000 : 5_000;
    const timer = setTimeout(() => dismissRef.current(), ms);
    return () => clearTimeout(timer);
  }, [paused, t.id, t.action, t.kind]);

  const Icon = ICON[t.kind];
  return (
    <div
      className={`toast ${t.kind}`}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onFocus={() => setFocused(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setFocused(false);
      }}
    >
      <Icon size={16} aria-hidden />
      <span>{t.text}</span>
      {t.action && (
        <button
          className="link"
          onClick={() => {
            t.action!.run();
            onDismiss();
          }}
        >
          {t.action.label}
        </button>
      )}
      <button className="icon" aria-label={tr("Dismiss notification")} onClick={onDismiss}>
        <X size={14} aria-hidden />
      </button>
    </div>
  );
}

export function Toasts() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismiss);
  // A page in a tab is drawn above all HTML: keep notifications over the
  // side panel, where they can be seen.
  const overPage = useApp((s) => s.view === "browser" && s.browser.mode === "embedded" && s.browser.tabs.length > 0);

  // Screen readers are told through two live regions that always exist
  // (regions added together with their text are often not announced).
  const lastPolite = [...toasts].reverse().find((t) => t.kind !== "error");
  const lastError = [...toasts].reverse().find((t) => t.kind === "error");

  return (
    <>
      <div className="sr-only" role="status" aria-live="polite">
        {lastPolite ? (lastPolite.action ? tr("{text}. {label} is available in the notification.", { text: lastPolite.text, label: lastPolite.action.label }) : lastPolite.text) : ""}
      </div>
      <div className="sr-only" role="alert" aria-live="assertive">
        {lastError?.text ?? ""}
      </div>
      <section className={overPage ? "toasts over-page" : "toasts"} aria-label={tr("Notifications")}>
        {toasts.map((t) => (
          <ToastItem key={t.id} t={t} onDismiss={() => dismiss(t.id)} />
        ))}
      </section>
    </>
  );
}
