import { Component, type ErrorInfo, type ReactNode } from "react";
import { FolderOpen, RotateCw } from "lucide-react";
import { api } from "../lib/api";
import { t } from "../i18n";

type State = { error: Error | null; saved: boolean };

/** If the interface breaks, show a way out instead of a blank window, and
 *  save a local crash report (never sent anywhere). Downloads keep running
 *  in the background while this screen is up. */
export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  state: State = { error: null, saved: false };

  static getDerivedStateFromError(error: Error): Partial<State> {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    const stack = `${error.stack ?? ""}\n\nComponent stack:${info.componentStack ?? ""}`;
    api.reportUiCrash(String(error.message || error), stack).then(
      () => this.setState({ saved: true }),
      () => {},
    );
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <main className="fatal">
        <div role="alert">
          <h1>{t("Something went wrong")}</h1>
          <p>
            {t(
              "The window hit an error and can't carry on. Downloads that were running keep going in the background, and reloading the window brings you back to them.",
            )}
          </p>
        </div>
        {this.state.saved && (
          <p className="muted small">{t("A crash report was saved on this computer. It is never sent anywhere.")}</p>
        )}
        <div className="row">
          <button className="primary" onClick={() => location.reload()} autoFocus>
            <RotateCw size={16} /> {t("Reload window")}
          </button>
          {this.state.saved && (
            <button className="ghost" onClick={() => void api.openCrashFolder().catch(() => {})}>
              <FolderOpen size={16} /> {t("Open crash folder")}
            </button>
          )}
        </div>
      </main>
    );
  }
}
