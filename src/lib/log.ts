// Sends UI errors to the app's log file (Settings → Help → Open log folder),
// so problems in the interface show up in bug reports too.
import { error as logError, info as logInfo } from "@tauri-apps/plugin-log";

const inTauri = "__TAURI_INTERNALS__" in window;

export function installErrorLogging() {
  if (!inTauri) return;
  window.addEventListener("error", (e) => {
    void logError(`UI error: ${e.message} at ${e.filename}:${e.lineno}`).catch(() => {});
  });
  window.addEventListener("unhandledrejection", (e) => {
    const reason = e.reason instanceof Error ? e.reason.message : String(e.reason);
    void logError(`UI unhandled rejection: ${reason}`).catch(() => {});
  });
}

/** Debug builds only: a line in the app log from the UI. */
export function debugLog(message: string) {
  if (inTauri && import.meta.env.DEV) void logInfo(`UI: ${message}`).catch(() => {});
}
