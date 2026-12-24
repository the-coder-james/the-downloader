import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles.css";
import { installErrorLogging } from "./lib/log";

installErrorLogging();

// In a plain browser (npm run dev without Tauri), use sample data.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  const { installMock, applyPreviewParams } = await import("./dev/mock");
  installMock();
  await applyPreviewParams();
}

// Debug builds of the app: TDL_DEV_OPEN=<url> opens the Browser view on that
// page at start-up (see lib.rs). Used to test the embedded browser.
if (import.meta.env.DEV && "__TAURI_INTERNALS__" in window) {
  const q = new URLSearchParams(location.search);
  const open = q.get("open");
  if (q.get("view") === "browser") {
    const { useApp } = await import("./store");
    useApp.setState({ view: "browser" });
    if (open && q.get("scenario") === "tabs") {
      const { runTabScenario } = await import("./dev/scenario");
      setTimeout(() => void runTabScenario(open), 1500);
    } else if (open && q.get("scenario") === "live" && q.get("dir")) {
      const { runLiveScenario } = await import("./dev/scenario");
      const dir = q.get("dir")!;
      setTimeout(() => void runLiveScenario(open, dir), 1500);
    } else if (open && q.get("scenario") === "blob" && q.get("dir")) {
      const { runBlobScenario } = await import("./dev/scenario");
      const dir = q.get("dir")!;
      setTimeout(() => void runBlobScenario(open, dir), 1500);
    } else if (open && q.get("scenario") === "mse" && q.get("dir")) {
      const { runMseScenario } = await import("./dev/scenario");
      const dir = q.get("dir")!;
      setTimeout(() => void runMseScenario(open, dir), 1500);
    } else if (open && q.get("scenario") === "nre" && q.get("dir")) {
      const { runNreScenario } = await import("./dev/scenario");
      const dir = q.get("dir")!;
      setTimeout(() => void runNreScenario(open, dir), 1500);
    } else if (open && q.get("scenario") === "cblock") {
      const { runContentBlockerScenario } = await import("./dev/scenario");
      setTimeout(() => void runContentBlockerScenario(open), 1500);
    } else if (open && q.get("scenario") === "danger" && q.get("arg")) {
      const { runDangerScenario } = await import("./dev/scenario");
      const bad = q.get("arg")!;
      setTimeout(() => void runDangerScenario(open, bad), 1500);
    } else if (q.get("scenario") === "lists") {
      const { runListsScenario } = await import("./dev/scenario");
      setTimeout(() => void runListsScenario(), 1500);
    } else if (open && q.get("scenario") === "doh") {
      const { runDohScenario } = await import("./dev/scenario");
      setTimeout(() => void runDohScenario(open), 1500);
    } else if (open && q.get("scenario") === "scriptlets") {
      const { runScriptletScenario } = await import("./dev/scenario");
      setTimeout(() => void runScriptletScenario(open), 1500);
    } else if (open && q.get("scenario") === "safebrowsing") {
      const { runSafeBrowsingScenario } = await import("./dev/scenario");
      setTimeout(() => void runSafeBrowsingScenario(), 1500);
    } else if (open && q.get("scenario") === "schedule" && q.get("dir")) {
      const { runScheduleScenario } = await import("./dev/scenario");
      const dir = q.get("dir")!;
      setTimeout(() => void runScheduleScenario(open, dir), 1500);
    } else if (open && q.get("scenario") === "places") {
      const { runPlacesScenario } = await import("./dev/scenario");
      setTimeout(() => void runPlacesScenario(open), 1500);
    } else if (open) {
      setTimeout(() => void useApp.getState().openBrowser(open), 1500);
    }
  }
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
