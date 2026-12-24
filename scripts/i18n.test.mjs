// Checks the interface translations (src/i18n):
//   * every Japanese text keeps the {placeholders} of its English key;
//   * no key is defined twice with different text, and none is unused;
//   * every Rust message the UI translates (i18n/backend.ts) still exists in
//     the Rust source, so a reworded message is noticed;
//   * tr() translates real error output and leaves unknown text alone.
// That every t() key has a Japanese text is checked by the type checker.
//
//   npm run test:i18n
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { createServer } from "vite";

let failed = 0;
function check(ok, what) {
  console.log(`${ok ? "✓" : "✗"} ${what}`);
  if (!ok) failed++;
}

const server = await createServer({ server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
try {
  const partsDir = "src/i18n/ja";
  const parts = {};
  for (const f of readdirSync(partsDir).filter((f) => f.endsWith(".ts"))) {
    const mod = await server.ssrLoadModule(`/${partsDir}/${f}`);
    Object.assign(parts, { [f]: Object.values(mod)[0] });
  }
  const { ja } = await server.ssrLoadModule("/src/i18n/ja.ts");
  const i18n = await server.ssrLoadModule("/src/i18n/index.ts");
  const { tr, _messages } = await server.ssrLoadModule("/src/i18n/backend.ts");

  // Placeholders.
  const holes = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(",");
  const badHoles = Object.entries(ja).filter(([en, text]) => holes(en) !== holes(text));
  check(badHoles.length === 0, `Japanese texts keep their placeholders${badHoles.length ? `: ${badHoles.map(([k]) => k).join(" | ")}` : ""}`);
  const empty = Object.entries(ja).filter(([, text]) => !text.trim());
  check(empty.length === 0, `no empty Japanese text${empty.length ? `: ${empty.map(([k]) => k).join(" | ")}` : ""}`);

  // The same key in two parts must say the same thing.
  const seen = new Map();
  const clashes = [];
  for (const [file, dict] of Object.entries(parts)) {
    for (const [k, v] of Object.entries(dict)) {
      if (seen.has(k) && seen.get(k).text !== v) clashes.push(`${k} (${seen.get(k).file} / ${file})`);
      seen.set(k, { file, text: v });
    }
  }
  check(clashes.length === 0, `no key with two different texts${clashes.length ? `: ${clashes.join(" | ")}` : ""}`);

  // Unused keys: each key must appear in the code as a string.
  const code = [];
  const walk = (dir) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, e.name);
      if (e.isDirectory()) {
        if (p !== "src/i18n" && p !== "src/dev") walk(p);
      } else if (/\.(ts|tsx)$/.test(e.name)) code.push(readFileSync(p, "utf8"));
    }
  };
  walk("src");
  const all = code.join("\n");
  const quoted = (k) => [JSON.stringify(k), `'${k.replace(/'/g, "\\'")}'`].some((q) => all.includes(q));
  const unused = Object.keys(ja).filter((k) => !quoted(k));
  check(unused.length === 0, `every key is used${unused.length ? `: ${unused.join(" | ")}` : ""}`);

  // Rust messages the UI translates must still exist in the Rust source.
  const rust = readdirSync("src-tauri/src")
    .filter((f) => f.endsWith(".rs"))
    .map((f) => readFileSync(join("src-tauri/src", f), "utf8"))
    .join("\n")
    .replace(/\\"/g, '"');
  const gone = Object.keys(_messages.EXACT).filter((m) => !rust.includes(`"${m}"`));
  check(gone.length === 0, `every translated Rust message is still in the Rust source${gone.length ? `: ${gone.join(" | ")}` : ""}`);

  // The browser extension's own text (extension/_locales).
  const en = JSON.parse(readFileSync("extension/_locales/en/messages.json", "utf8"));
  const jaExt = JSON.parse(readFileSync("extension/_locales/ja/messages.json", "utf8"));
  const diff = [...Object.keys(en).filter((k) => !(k in jaExt)), ...Object.keys(jaExt).filter((k) => !(k in en))];
  check(diff.length === 0, `the extension has the same messages in English and Japanese${diff.length ? `: ${diff.join(", ")}` : ""}`);
  const extCode = ["popup.html", "popup.js", "background.js", "manifest.json", "manifest.firefox.json"]
    .map((f) => readFileSync(join("extension", f), "utf8"))
    .join("\n");
  const usedExt = new Set([
    ...[...extCode.matchAll(/data-i18n="(\w+)"/g)].map((m) => m[1]),
    ...[...extCode.matchAll(/(?:msg|getMessage)\("(\w+)"/g)].map((m) => m[1]),
    ...[...extCode.matchAll(/__MSG_(\w+)__/g)].map((m) => m[1]),
    ...[...extCode.matchAll(/: "(kind\w+)"/g)].map((m) => m[1]),
  ]);
  const missingExt = [...usedExt].filter((k) => !(k in en));
  const unusedExt = Object.keys(en).filter((k) => !usedExt.has(k));
  check(missingExt.length === 0 && unusedExt.length === 0, `every extension message is used and defined${missingExt.length || unusedExt.length ? `: missing ${missingExt.join(", ")}; unused ${unusedExt.join(", ")}` : ""}`);
  const extHoles = Object.keys(en).filter((k) => (en[k].message.match(/\$\d/g) ?? []).join() !== (jaExt[k]?.message.match(/\$\d/g) ?? []).join());
  check(extHoles.length === 0, `extension messages keep their $1 substitutions${extHoles.length ? `: ${extHoles.join(", ")}` : ""}`);

  // tr() on real output.
  i18n.setLang("ja");
  const advice =
    "The site refused the download (403). The link may have expired or may need a sign-in: open the page again, play the video, and retry.\n\nyt-dlp said: [generic] Unable to download webpage: HTTP Error 403: Forbidden";
  const out = tr(advice);
  check(out.startsWith("サイトがダウンロードを拒否しました") && out.includes("\n\nyt-dlp のメッセージ: [generic] Unable to download webpage: HTTP Error 403: Forbidden"), "advice and yt-dlp's text are translated paragraph by paragraph");
  check(tr("Could not start yt-dlp: No such file or directory") === "yt-dlp を起動できませんでした: No such file or directory", "a message with a detail keeps the detail");
  check(tr("ready (12 scriptlets)") === "準備完了（スクリプトレット 12 個）", "the scriptlets status is translated");
  check(tr("Something nobody translated") === "Something nobody translated", "unknown text is left as it is");
  check(i18n.t("{n} blocked", { n: 1234 }) === "1,234 件ブロック", "t() fills placeholders and formats numbers");
  i18n.setLang("en");
  check(tr("Nothing was recorded.") === "Nothing was recorded.", "tr() changes nothing in English");
  check(i18n.t("{n} min ago", { n: 5 }) === "5 min ago", "t() returns the key in English");
} finally {
  await server.close();
}

console.log(failed ? `\n${failed} check(s) failed.` : "\nAll i18n checks passed.");
process.exit(failed ? 1 : 0);
