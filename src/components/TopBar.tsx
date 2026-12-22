// Własny pasek górny okna: znak i nazwa | zakładki „Gra”, „Historia”, „Ustawienia” (same ikony)
// | przyciski okna. Zakładki są rozłączne — aktywna jest dokładnie jedna.

import type { Problem, Tab } from "../types";
import { IconClose, IconGear, IconHistory, IconMax, IconMin, IconSwords } from "./ui/Icons";
import { Mark } from "./ui/Mark";

export function TopBar({
  tab,
  clientConnected,
  demo = false,
  updateVersion = null,
  problem = null,
  onTab,
  onMinimize,
  onToggleMaximize,
  onClose,
}: {
  tab: Tab;
  clientConnected: boolean;
  demo?: boolean;
  /** Numer nowej wersji, gdy jest do pobrania. */
  updateVersion?: string | null;
  /** Problem zgłoszony przez rdzeń; klient niedostępny zmienia kolor kropki stanu. */
  problem?: Problem | null;
  onTab: (tab: Tab) => void;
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
  const tabClass = (name: Tab, extra = "") => `dqctl dqtab ${extra}${tab === name ? "on" : ""}`;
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
          className={tabClass("game")}
          aria-label="Gra"
          aria-pressed={tab === "game"}
          title="Gra"
          onClick={() => onTab("game")}
        >
          <IconSwords />
        </button>
        <button
          type="button"
          className={tabClass("history")}
          aria-label="Historia"
          aria-pressed={tab === "history"}
          title="Historia"
          onClick={() => onTab("history")}
        >
          <IconHistory />
        </button>
        <button
          type="button"
          className={tabClass("settings", "dqgear ")}
          aria-label="Ustawienia"
          aria-pressed={tab === "settings"}
          title={updateVersion ? `Ustawienia — dostępna wersja ${updateVersion}` : "Ustawienia"}
          data-update={updateVersion ? "true" : "false"}
          onClick={() => onTab("settings")}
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
