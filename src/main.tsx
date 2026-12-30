import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import "./styles.css";
import { installErrorLogging } from "./lib/log";

installErrorLogging();

// Preview of the error screen: ?crash=1 in the plain-browser preview, or
// TDL_DEV_SCENARIO=crash in a debug build of the app (saves a real report).
// Checked before the mock below, which defines __TAURI_INTERNALS__.
const crashPreview =
  import.meta.env.DEV &&
  ("__TAURI_INTERNALS__" in window
    ? new URLSearchParams(location.search).get("scenario") === "crash"
    : new URLSearchParams(location.search).has("crash"));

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
    } else if (open && q.get("scenario") === "download" && q.get("dir")) {
      const { runDownloadScenario } = await import("./dev/scenario");
      const dir = q.get("dir")!;
      setTimeout(() => void runDownloadScenario(open, dir), 1500);
    } else if (open && q.get("scenario") === "thumbs") {
      const { runThumbScenario } = await import("./dev/scenario");
      setTimeout(() => void runThumbScenario(open), 1500);
    } else if (open && q.get("scenario") === "lang" && q.get("arg")) {
      const { runLangScenario } = await import("./dev/scenario");
      const bad = q.get("arg")!;
      setTimeout(() => void runLangScenario(open, bad), 1500);
    } else if (q.get("scenario") === "update") {
      const { runUpdateScenario } = await import("./dev/scenario");
      setTimeout(() => void runUpdateScenario(), 1500);
    } else if (open && q.get("scenario") === "places") {
      const { runPlacesScenario } = await import("./dev/scenario");
      setTimeout(() => void runPlacesScenario(open), 1500);
    } else if (open && q.get("scenario") !== "crash") {
      setTimeout(() => void useApp.getState().openBrowser(open), 1500);
    }
  }
}

function Crash(): never {
  throw new Error("Preview of the error screen");
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary>
      {crashPreview ? <Crash /> : <App />}
    </ErrorBoundary>
  </StrictMode>,
);
