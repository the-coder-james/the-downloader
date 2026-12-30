import { useEffect, useState, type ReactNode } from "react";
import { api } from "../lib/api";

/** Answers shared by every thumbnail of the same address. */
const loaded = new Map<string, Promise<string | null>>();

function load(url: string): Promise<string | null> {
  let p = loaded.get(url);
  if (!p) {
    p = api.thumbnail(url).catch(() => null);
    loaded.set(url, p);
  }
  return p;
}

/**
 * A video's thumbnail. Rust fetches it through the app's proxy (blocker,
 * private DNS) and returns a data: URL: the window loads nothing from the
 * internet itself. Shows `fallback` until then, or if it can't be fetched.
 */
export function Thumb({ url, fallback }: { url: string | null | undefined; fallback: ReactNode }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    setSrc(null);
    if (!url) return;
    let current = true;
    void load(url).then((s) => current && setSrc(s));
    return () => {
      current = false;
    };
  }, [url]);
  return src ? <img src={src} alt="" /> : <>{fallback}</>;
}
