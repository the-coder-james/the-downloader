import { useEffect } from "react";
import { PickDialog } from "./components/PickDialog";
import { Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { useApp } from "./store";
import { BrowserView } from "./views/BrowserView";
import { DownloadView } from "./views/DownloadView";
import { QueueView } from "./views/QueueView";
import { SettingsView } from "./views/SettingsView";

export default function App() {
  const view = useApp((s) => s.view);
  const ready = useApp((s) => s.ready);
  const init = useApp((s) => s.init);

  useEffect(() => {
    void init();
  }, [init]);

  return (
    <div className="app">
      <Sidebar />
      <main className="content">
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
