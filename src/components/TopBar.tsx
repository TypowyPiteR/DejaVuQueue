// Własny pasek górny okna: znak i nazwa | „Historia” (ikona) | zębatka i przyciski okna.

import type { Problem, View } from "../types";
import { IconClose, IconGear, IconHistory, IconMax, IconMin } from "./ui/Icons";
import { Mark } from "./ui/Mark";

export function TopBar({
  view,
  clientConnected,
  demo = false,
  updateVersion = null,
  settingsOpen = false,
  problem = null,
  onToggleHistory,
  onOpenSettings,
  onMinimize,
  onToggleMaximize,
  onClose,
}: {
  view: View;
  clientConnected: boolean;
  demo?: boolean;
  /** Numer nowej wersji, gdy jest do pobrania. */
  updateVersion?: string | null;
  /** Okno ustawień jest otwarte — zębatka jest wtedy podświetlona jak aktywny przycisk. */
  settingsOpen?: boolean;
  /** Problem zgłoszony przez rdzeń; klient niedostępny zmienia kolor kropki stanu. */
  problem?: Problem | null;
  onToggleHistory: () => void;
  onOpenSettings: () => void;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onClose: () => void;
}) {
  // Stan klienta w podpowiedzi kropki: klient nie odpowiada to coś innego niż klient wyłączony.
  const clientTitle = clientConnected
    ? "Klient League: połączony"
    : problem?.kind === "unreachable"
      ? "Nie można połączyć się z klientem League"
      : "Klient League nie jest uruchomiony";
  return (
    <div className="dqtopbar" data-tauri-drag-region>
      <div className="dqbrand" data-tauri-drag-region>
        <Mark className="dqmark" />
        <span data-tauri-drag-region>Déjà Queue</span>
        <span
          role="status"
          className="dqdot"
          data-connected={clientConnected}
          data-problem={problem?.kind ?? undefined}
          title={clientTitle}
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
          className={`dqctl dqtab${view === "history" ? " on" : ""}`}
          aria-label="Historia"
          title="Historia"
          onClick={onToggleHistory}
        >
          <IconHistory />
        </button>
        <button
          type="button"
          className={`dqctl dqgear${settingsOpen ? " on" : ""}`}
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
