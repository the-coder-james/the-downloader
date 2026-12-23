import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles.css";

// In a plain browser (npm run dev without Tauri), use sample data.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  const { installMock, applyPreviewParams } = await import("./dev/mock");
  installMock();
  await applyPreviewParams();
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
