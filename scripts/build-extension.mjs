// Builds dist-extension/chrome and dist-extension/firefox from extension/
// (same files; Firefox gets manifest.firefox.json as its manifest).
import { cpSync, rmSync, renameSync, existsSync } from "node:fs";

for (const target of ["chrome", "firefox"]) {
  const out = `dist-extension/${target}`;
  if (existsSync(out)) rmSync(out, { recursive: true });
  cpSync("extension", out, { recursive: true, filter: (src) => !src.endsWith("README.md") });
  if (target === "firefox") {
    rmSync(`${out}/manifest.json`);
    renameSync(`${out}/manifest.firefox.json`, `${out}/manifest.json`);
  } else {
    rmSync(`${out}/manifest.firefox.json`);
  }
  console.log(`built ${out}`);
}
