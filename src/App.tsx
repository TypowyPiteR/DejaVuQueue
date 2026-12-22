import { useEffect, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { Now } from "./components/Now";
import { TopBar } from "./components/TopBar";
import type { AppState, NowView, View } from "./types";
import "./styles/base.css";
import "./styles/now.css";

export default function App() {
  const [appState, setAppState] = useState<AppState | null>(null);
  const [now, setNow] = useState<NowView | null>(null);

  useEffect(() => {
    let disposed = false;
    const unlisteners: UnlistenFn[] = [];
    const keep = (unlisten: UnlistenFn) => {
      if (disposed) {
        unlisten();
      } else {
        unlisteners.push(unlisten);
      }
    };
    api.onAppState(setAppState).then(keep);
    api.onNow(setNow).then(keep);
    // Stan sprzed subskrypcji — zdarzenia mogły przyjść przed uruchomieniem interfejsu.
    api.getAppState().then((state) => setAppState((current) => current ?? state));
    api.getNow().then((view) => setNow((current) => current ?? view));
    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  const view: View = appState?.view ?? "now";

  return (
    <div className="dqwin">
      <TopBar
        view={view}
        clientConnected={appState?.clientConnected ?? false}
        demo={appState?.demo ?? false}
        onToggleHistory={() => (view === "history" ? api.closeHistory() : api.openHistory())}
        onMinimize={api.minimize}
        onToggleMaximize={api.toggleMaximize}
        onClose={api.hideWindow}
      />
      <div className="dqcontent">
        {view === "now" && <Now view={now} clientConnected={appState?.clientConnected ?? false} />}
        {view === "history" && <Placeholder title="Historia" />}
        {view === "postgame" && <Placeholder title="Koniec gry" />}
        {view === "setup" && <Placeholder title="Pierwsze uruchomienie" />}
      </div>
    </div>
  );
}

/** Ekran, który powstaje w jednym z kolejnych zadań. */
function Placeholder({ title }: { title: string }) {
  return (
    <div className="app ph">
      <h1>{title}</h1>
      <p>Ten ekran powstaje w kolejnym kroku budowy.</p>
    </div>
  );
}
