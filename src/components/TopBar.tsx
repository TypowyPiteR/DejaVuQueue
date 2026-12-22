// Własny pasek górny okna: znak i nazwa | przycisk „Historia” | zębatka i przyciski okna.

import type { View } from "../types";
import { IconClose, IconGear, IconHistory, IconMax, IconMin } from "./ui/Icons";

export function TopBar({
  view,
  clientConnected,
  demo = false,
  updateVersion = null,
  onToggleHistory,
  onOpenSettings,
  onMinimize,
  onToggleMaximize,
  onClose,
}: {
  view: View;
  clientConnected: boolean;
  demo?: boolean;
  /** Numer nowszej wersji, gdy jest do pobrania. */
  updateVersion?: string | null;
  onToggleHistory: () => void;
  onOpenSettings: () => void;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onClose: () => void;
}) {
  return (
    <div className="dqtopbar" data-tauri-drag-region>
      <div className="dqbrand" data-tauri-drag-region>
        <span className="dqmark" data-tauri-drag-region />
        <span data-tauri-drag-region>Déjà Queue</span>
        <span
          role="status"
          className="dqdot"
          data-connected={clientConnected}
          title={clientConnected ? "Klient League: połączony" : "Klient League nie jest uruchomiony"}
        />
        {demo && (
          <span className="dqdemo" title="Tryb demo — dane przykładowe, nie z prawdziwego klienta League">
            Demo
          </span>
        )}
      </div>
      <div className="dqright">
        <button
          type="button"
          className={`dqhist${view === "history" ? " on" : ""}`}
          onClick={onToggleHistory}
        >
          <IconHistory />
          <span>Historia</span>
        </button>
        <button
          type="button"
          className="dqctl dqgear"
          aria-label="Ustawienia"
          title={updateVersion ? `Ustawienia — dostępna wersja ${updateVersion}` : "Ustawienia"}
          data-update={updateVersion ? "true" : "false"}
          onClick={onOpenSettings}
        >
          <IconGear />
        </button>
        <button type="button" className="dqctl" aria-label="Minimalizuj" title="Minimalizuj" onClick={onMinimize}>
          <IconMin />
        </button>
        <button type="button" className="dqctl" aria-label="Maksymalizuj" title="Maksymalizuj" onClick={onToggleMaximize}>
          <IconMax />
        </button>
        <button type="button" className="dqctl dqclose" aria-label="Zamknij" title="Zamknij" onClick={onClose}>
          <IconClose />
        </button>
      </div>
    </div>
  );
}
