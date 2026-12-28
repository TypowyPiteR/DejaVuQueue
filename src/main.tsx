import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { api } from "./api";
import { applyLanguage } from "./i18n";

async function start() {
  // Język z ustawień (wybrany albo język systemu), zanim pojawi się pierwszy ekran.
  const settings = await api.getSettings().catch(() => null);
  const lang = settings?.language ?? "pl";
  try {
    await applyLanguage(lang);
  } catch {
    // Język z ustawień się nie przyjął: okno i tak ma się pokazać, w języku zapasowym.
    if (lang !== "pl") await applyLanguage("pl").catch(() => {});
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App fixedWindow={settings?.windowSize != null} fixedWindowKnown={settings !== null} />
    </React.StrictMode>,
  );
}

void start();
