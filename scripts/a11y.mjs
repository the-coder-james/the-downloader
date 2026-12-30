// Accessibility audit of every screen, with axe-core in headless Chrome.
//
// Starts the UI preview (sample data, no Tauri), opens each screen in dark
// and light mode at a wide and a narrow window size, and reports WCAG 2.2 A/AA
// and best-practice violations. Then checks keyboard behaviour axe can't see
// (radio-group arrows, dialog focus trap and return, toast pausing).
// Exits with 1 if anything fails.
//
//   npm run a11y                      # uses Chrome/Chromium/Edge if installed
//   CHROME_PATH=/path/to/chrome npm run a11y
import { createRequire } from "node:module";
import { existsSync } from "node:fs";
import { createServer } from "vite";
import puppeteer from "puppeteer-core";

const require = createRequire(import.meta.url);
const AXE = require.resolve("axe-core/axe.min.js");

const SCREENS = [
  ["link (empty)", "/"],
  ["link (result)", "/?probe=1"],
  ["link (more options)", "/?probe=1&more=1"],
  ["link (playlist)", "/?probe=playlist"],
  ["link (live)", "/?probe=live"],
  ["link (stream error)", "/?probe=stream-error"],
  ["first run", "/?setup=1"],
  ["browser (tabs)", "/?view=browser"],
  ["browser (no tabs)", "/?view=browser&empty=1"],
  ["browser (bookmarks)", "/?view=browser&panel=bookmarks"],
  ["browser (history)", "/?view=browser&panel=history"],
  ["pick dialog", "/?view=browser&pick=1"],
  ["pick dialog (blob)", "/?view=browser&pick=blob"],
  ["pick dialog (record)", "/?view=browser&pick=mse"],
  ["downloads", "/?view=queue"],
  ["settings", "/?view=settings"],
  ["settings (key saved)", "/?view=settings&sbkey=1"],
  ["settings (crash reports)", "/?view=settings&crashes=1"],
  ["settings (yt-dlp too old)", "/?view=settings&oldytdlp=1"],
  ["settings (new app version)", "/?view=settings&update=1"],
  ["error screen", "/?crash=1"],
  // Japanese
  ["ja: link (result)", "/?probe=1&more=1&lang=ja"],
  ["ja: link (playlist)", "/?probe=playlist&lang=ja"],
  ["ja: browser (tabs)", "/?view=browser&lang=ja"],
  ["ja: browser (history)", "/?view=browser&panel=history&lang=ja"],
  ["ja: pick dialog", "/?view=browser&pick=1&lang=ja"],
  ["ja: downloads", "/?view=queue&lang=ja"],
  ["ja: settings", "/?view=settings&crashes=1&update=1&lang=ja"],
  ["ja: first run", "/?setup=1&lang=ja"],
];
const SIZES = [
  ["wide", 1180, 760],
  ["narrow", 900, 700],
];
const SCHEMES = ["dark", "light"];

function chromePath() {
  const candidates = [
    process.env.CHROME_PATH,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
    "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
  ];
  const found = candidates.find((p) => p && existsSync(p));
  if (!found) throw new Error("No Chrome/Chromium/Edge found. Set CHROME_PATH.");
  return found;
}

const server = await createServer({ server: { port: 1430, strictPort: false }, logLevel: "error" });
await server.listen();
const base = server.resolvedUrls.local[0].replace(/\/$/, "");
const browser = await puppeteer.launch({ executablePath: chromePath(), headless: true });

let total = 0;
const seen = new Map();
const keyboardFailures = [];

async function keyboardChecks() {
  const check = (ok, what) => {
    console.log(`${ok ? "✓" : "✗"} ${what}`);
    if (!ok) keyboardFailures.push(what);
  };
  const page = await browser.newPage();
  await page.setViewport({ width: 1180, height: 760 });

  // Quality picker: one Tab stop, arrows move the choice.
  await page.goto(base + "/?probe=1", { waitUntil: "networkidle0" });
  await page.waitForSelector('[role="radiogroup"][aria-label="Quality"] [role="radio"]');
  const stops = await page.$$eval('[aria-label="Quality"] [role="radio"]', (els) => els.filter((e) => e.tabIndex === 0).length);
  check(stops === 1, "quality picker has exactly one Tab stop");
  await page.focus('[aria-label="Quality"] [role="radio"][aria-checked="true"]');
  await page.keyboard.press("ArrowRight");
  const after = await page.evaluate(() => ({
    checked: document.querySelector('[aria-label="Quality"] [aria-checked="true"]')?.textContent,
    focused: document.activeElement?.textContent,
  }));
  check(after.checked === after.focused && after.checked !== "Best", `ArrowRight moves and selects (now "${after.checked}")`);
  await page.keyboard.press("End");
  const end = await page.evaluate(() => document.querySelector('[aria-label="Quality"] [aria-checked="true"]')?.textContent);
  check(!!end?.includes("Audio"), "End selects the last option");

  // Dialog: focus moves in, Tab stays in, Escape closes and returns focus.
  await page.goto(base + "/?view=browser", { waitUntil: "networkidle0" });
  await page.waitForSelector(".media-list li button");
  await page.focus(".media-list li:first-child > button");
  await page.keyboard.press("Enter");
  await page.waitForSelector('[role="dialog"]');
  await new Promise((r) => setTimeout(r, 300));
  const inDialog = () => page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'));
  check(await inDialog(), "opening the dialog moves focus into it");
  let escaped = false;
  for (let i = 0; i < 30; i++) {
    await page.keyboard.press("Tab");
    if (!(await inDialog())) escaped = true;
  }
  for (let i = 0; i < 10; i++) {
    await page.keyboard.down("Shift");
    await page.keyboard.press("Tab");
    await page.keyboard.up("Shift");
    if (!(await inDialog())) escaped = true;
  }
  check(!escaped, "Tab and Shift+Tab stay inside the dialog");
  const behindInert = await page.evaluate(() => document.querySelector("main")?.inert === true && document.querySelector("nav")?.inert === true);
  check(behindInert, "the page behind the dialog is inert");
  await page.keyboard.press("Escape");
  await page.waitForSelector('[role="dialog"]', { hidden: true });
  const back = await page.evaluate(() => !!document.activeElement?.closest(".media-list li:first-child"));

  // Tabs: one Tab stop in the tab list, arrows switch.
  const tabStops = await page.$$eval('[role="tab"]', (els) => els.filter((e) => e.tabIndex === 0).length);
  check(tabStops === 1, "the tab list has one Tab stop");
  check(back, "Escape closes the dialog and returns focus to the button that opened it");

  // Address suggestions: a combobox; arrows choose, Escape closes, focus stays in the input.
  await page.goto(base + "/?view=browser", { waitUntil: "networkidle0" });
  await page.click("#address", { clickCount: 3 });
  await page.keyboard.type("sunset");
  await page.waitForSelector("#address-suggestions:not([hidden]) [role=option]");
  check(await page.$eval("#address", (e) => e.getAttribute("aria-expanded") === "true"), "typing in the address bar opens suggestions");
  await page.keyboard.press("ArrowDown");
  const chosen = await page.$eval("#address", (e) => {
    const id = e.getAttribute("aria-activedescendant");
    return !!id && document.getElementById(id)?.getAttribute("aria-selected") === "true" && document.activeElement === e;
  });
  check(chosen, "ArrowDown marks a suggestion as chosen while focus stays in the input");
  await page.addScriptTag({ path: AXE });
  const open = await page.evaluate(async () => (await axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"] } })).violations.map((v) => v.id));
  check(open.length === 0, `no violations with suggestions open${open.length ? ` (${open.join(", ")})` : ""}`);
  await page.keyboard.press("Escape");
  const closed = await page.$eval("#address", (e) => e.getAttribute("aria-expanded") === "false" && document.activeElement === e);
  check(closed, "Escape closes suggestions and keeps focus in the address bar");

  // Toasts pause while hovered.
  await page.goto(base + "/?probe=1", { waitUntil: "networkidle0" });
  await page.waitForSelector(".actions .primary");
  await page.click(".actions .primary");
  await page.waitForSelector(".toast");
  await page.hover(".toast");
  await new Promise((r) => setTimeout(r, 11_000));
  check(!!(await page.$(".toast")), "a hovered notification stays until the pointer leaves");
  const announced = await page.$eval('[role="status"][aria-live="polite"]', (e) => e.textContent ?? "");
  check(announced.includes("Added to downloads"), "notifications are announced through the polite live region");
  await page.close();
}

try {
  for (const [name, path] of SCREENS) {
    for (const scheme of SCHEMES) {
      for (const [size, width, height] of SIZES) {
        const page = await browser.newPage();
        await page.setViewport({ width, height });
        await page.emulateMediaFeatures([{ name: "prefers-color-scheme", value: scheme }]);
        await page.goto(base + path, { waitUntil: "networkidle0" });
        await new Promise((r) => setTimeout(r, 900)); // let the mock probe answer
        await page.addScriptTag({ path: AXE });
        const result = await page.evaluate(async () => {
          // eslint-disable-next-line no-undef
          return await axe.run(document, {
            runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] },
          });
        });
        for (const v of result.violations) {
          for (const node of v.nodes) {
            const key = `${v.id}|${node.target.join(" ")}`;
            const where = `${name} · ${scheme} · ${size}`;
            if (seen.has(key)) {
              seen.get(key).where.push(where);
              continue;
            }
            total++;
            seen.set(key, { v, node, where: [where] });
          }
        }
        await page.close();
      }
    }
  }
  console.log("Keyboard checks:");
  await keyboardChecks();
} finally {
  await browser.close();
  await server.close();
}

for (const { v, node, where } of seen.values()) {
  console.log(`\n[${v.impact}] ${v.id}: ${v.help}`);
  console.log(`  element: ${node.target.join(" ")}`);
  console.log(`  ${node.failureSummary?.split("\n").slice(1).join(" ").trim()}`);
  console.log(`  seen in: ${where.slice(0, 4).join("; ")}${where.length > 4 ? ` (+${where.length - 4} more)` : ""}`);
}
console.log(`\n${total === 0 ? "No accessibility violations found" : `${total} distinct violation(s)`} across ${SCREENS.length} screens × ${SCHEMES.length} color schemes × ${SIZES.length} sizes.`);
console.log(keyboardFailures.length ? `${keyboardFailures.length} keyboard check(s) failed.` : "All keyboard checks passed.");
process.exit(total === 0 && keyboardFailures.length === 0 ? 0 : 1);
