import { afterEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { lang, list, num, onLangChange, plural, resolveLang, setLang, t } from "./index";
import { tx } from "./react";
import { tr } from "./backend";

afterEach(() => {
  setLang("en");
  vi.unstubAllGlobals();
});

function languages(list: string[]) {
  vi.stubGlobal("navigator", { ...navigator, languages: list, language: list[0] });
}

describe("choosing the language", () => {
  it("follows the system's language order", () => {
    languages(["fr-FR", "ja-JP", "en-US"]);
    expect(resolveLang("system")).toBe("ja");
    languages(["en-GB", "ja"]);
    expect(resolveLang("system")).toBe("en");
    languages(["fr", "de"]);
    expect(resolveLang("system")).toBe("en");
    expect(resolveLang(undefined)).toBe("en");
  });
  it("uses an explicit choice", () => {
    languages(["ja-JP"]);
    expect(resolveLang("en")).toBe("en");
    expect(resolveLang("ja")).toBe("ja");
  });
  it("tells listeners once and sets <html lang>", () => {
    const seen = vi.fn();
    const stop = onLangChange(seen);
    setLang("ja");
    setLang("ja");
    expect(seen).toHaveBeenCalledTimes(1);
    expect(lang()).toBe("ja");
    expect(document.documentElement.lang).toBe("ja");
    stop();
    setLang("en");
    expect(seen).toHaveBeenCalledTimes(1);
  });
});

describe("text", () => {
  it("fills placeholders, formatting numbers for the language", () => {
    expect(t("{n} blocked", { n: 1234 })).toBe("1,234 blocked");
    setLang("ja");
    expect(t("{n} blocked", { n: 1234 })).toBe("1,234 件ブロック");
    expect(num(1234567)).toBe("1,234,567");
  });
  it("leaves placeholders it has no value for, even Object's own names", () => {
    expect(t("Saves to {dir}", {})).toBe("Saves to {dir}");
    expect(t("Saves to {dir}", { constructor: "x" } as never)).toBe("Saves to {dir}");
  });
  it("picks plurals in English only", () => {
    expect(plural(1, "{n} video", "{n} videos")).toBe("1 video");
    expect(plural(2, "{n} video", "{n} videos")).toBe("2 videos");
    setLang("ja");
    expect(plural(1, "{n} video", "{n} videos")).toBe("1 本の動画");
    expect(plural(2, "{n} video", "{n} videos")).toBe("2 本の動画");
  });
  it("joins lists for the language", () => {
    expect(list(["yt-dlp", "ffmpeg"])).toBe("yt-dlp and ffmpeg");
    setLang("ja");
    expect(list(["yt-dlp", "ffmpeg"])).toBe("yt-dlp、ffmpeg");
  });
});

describe("tx", () => {
  it("puts elements where each language's text has them", () => {
    const part = { b: <b>Download this video</b> };
    const key = "Some sites only reveal the video while it plays. Open the page in the built-in browser, play the video, and click {b} on it." as const;
    const { container, rerender } = render(<p>{tx(key, part)}</p>);
    expect(container.textContent).toMatch(/^Some sites.*click Download this video on it\.$/);
    setLang("ja");
    rerender(<p>{tx(key, part)}</p>);
    expect(container.textContent).toMatch(/動画上の「Download this video」をクリックしてください。$/);
    expect(screen.getByText("Download this video").tagName).toBe("B");
  });
});

describe("messages from Rust", () => {
  it("are translated paragraph by paragraph in Japanese only", () => {
    const msg = "Network problem. Check your connection and try again.\n\nyt-dlp said: Connection reset";
    expect(tr(msg)).toBe(msg);
    setLang("ja");
    expect(tr(msg)).toBe("ネットワークの問題です。接続を確認してから、もう一度お試しください。\n\nyt-dlp のメッセージ: Connection reset");
    expect(tr("constructor")).toBe("constructor");
    expect(tr("toString")).toBe("toString");
    expect(tr(null)).toBeNull();
  });
});
