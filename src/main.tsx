import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { api } from "./api";
import { applyLanguage } from "./i18n";

async function start() {
  // Język z ustawień (wybrany albo język systemu), zanim pojawi się pierwszy ekran.
  const settings = await api.getSettings().catch(() => null);
  await applyLanguage(settings?.language ?? "pl");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App fixedWindow={settings?.windowSize != null} />
    </React.StrictMode>,
  );
}

void start();
