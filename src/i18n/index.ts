// Interface languages: English (the text in the code is the key) and
// Japanese (ja.ts). Every t() key must have a Japanese entry: the type
// checker refuses a key that ja.ts doesn't have.
//
// Text with markup inside uses tx() (i18n/react.tsx). Messages that come from
// the Rust side are translated by tr() (i18n/backend.ts).

import { ja } from "./ja";

export type Lang = "en" | "ja";
export type Key = keyof typeof ja;
export type Vars = Record<string, string | number>;

let current: Lang = "en";
const listeners = new Set<() => void>();

/** "system" follows the OS (Japanese if it is the first Japanese-or-English language listed). */
export function resolveLang(setting: string | undefined): Lang {
  if (setting === "en" || setting === "ja") return setting;
  for (const l of navigator.languages ?? [navigator.language]) {
    const base = l.toLowerCase().split("-")[0];
    if (base === "ja") return "ja";
    if (base === "en") return "en";
  }
  return "en";
}

export function lang(): Lang {
  return current;
}

/** BCP 47 tag for Intl (dates, numbers, language names). */
export function locale(): string {
  return current === "ja" ? "ja-JP" : "en";
}

export function setLang(l: Lang) {
  if (l === current && typeof document !== "undefined" && document.documentElement.lang === l) return;
  current = l;
  if (typeof document !== "undefined") document.documentElement.lang = l;
  listeners.forEach((f) => f());
}

export function onLangChange(f: () => void): () => void {
  listeners.add(f);
  return () => listeners.delete(f);
}

function fill(s: string, vars?: Vars): string {
  if (!vars) return s;
  return s.replace(/\{(\w+)\}/g, (m, k: string) =>
    Object.prototype.hasOwnProperty.call(vars, k) ? String(typeof vars[k] === "number" ? num(vars[k] as number) : vars[k]) : m,
  );
}

/** The text for `key` in the current language, with {name} filled from `vars`. */
export function t(key: Key, vars?: Vars): string {
  return fill(current === "ja" ? ja[key] : key, vars);
}

/** t() for a count: `one` when n is 1 in English (Japanese has one form). */
export function plural(n: number, one: Key, other: Key, vars?: Vars): string {
  return t(n === 1 ? one : other, { n, ...vars });
}

/** A number in the current language's style (1,234). */
export function num(n: number): string {
  return n.toLocaleString(locale());
}

/** "A, B and C" / "A、B、C". */
export function list(items: string[]): string {
  try {
    return new Intl.ListFormat(locale(), { style: "long", type: "conjunction" }).format(items);
  } catch {
    return items.join(", ");
  }
}
