import { Fragment, useSyncExternalStore, type ReactNode } from "react";
import { lang, onLangChange, t, type Key, type Lang, type Vars } from "./index";

/** The current language; the component re-renders when it changes. */
export function useLang(): Lang {
  return useSyncExternalStore(onLangChange, lang);
}

/**
 * t() for text with elements inside: "Check again in {settings}." with
 * settings: <button/>. Each language puts the pieces where it needs them.
 */
export function tx(key: Key, parts: Record<string, ReactNode>, vars?: Vars): ReactNode {
  const text = t(key, vars);
  const out: ReactNode[] = [];
  let last = 0;
  for (const m of text.matchAll(/\{(\w+)\}/g)) {
    if (!Object.prototype.hasOwnProperty.call(parts, m[1])) continue;
    out.push(text.slice(last, m.index));
    out.push(<Fragment key={out.length}>{parts[m[1]]}</Fragment>);
    last = m.index! + m[0].length;
  }
  out.push(text.slice(last));
  return out;
}
