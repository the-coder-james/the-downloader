import { useEffect } from "react";
import { PickDialog } from "./components/PickDialog";
import { Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { useApp } from "./store";
import { useLang } from "./i18n/react";
import { BrowserView } from "./views/BrowserView";
import { DownloadView } from "./views/DownloadView";
import { QueueView } from "./views/QueueView";
import { SettingsView } from "./views/SettingsView";

export default function App() {
  const view = useApp((s) => s.view);
  const ready = useApp((s) => s.ready);
  const init = useApp((s) => s.init);
  // While the dialog is open, the rest of the app can't be reached or read.
  const modal = useApp((s) => !!s.picked);
  // The whole interface is drawn again when the language changes.
  useLang();

  useEffect(() => {
    void init();
  }, [init]);

  return (
    <div className="app">
      <Sidebar inert={modal} />
      <main className={view === "browser" ? "content flush" : "content"} inert={modal}>
        {!ready ? null : view === "download" ? (
          <DownloadView />
        ) : view === "browser" ? (
          <BrowserView />
        ) : view === "queue" ? (
          <QueueView />
        ) : (
          <SettingsView />
        )}
      </main>
      <PickDialog />
      <Toasts />
    </div>
  );
}
