// Własny pasek górny okna: znak i nazwa | zakładki „Gra”, „Historia”, „Ustawienia” (same ikony)
// | przyciski okna. Zakładki są rozłączne — aktywna jest dokładnie jedna.

import { useTranslation } from "react-i18next";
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
  const { t } = useTranslation();
  // Stan klienta w podpowiedzi kropki: klient nie odpowiada to coś innego niż klient wyłączony.
  const clientTitle = clientConnected
    ? t("topbar.clientConnected")
    : problem?.kind === "unreachable"
      ? t("topbar.clientUnreachable")
      : t("topbar.clientOff");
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
          <span className="dqdemo" title={t("topbar.demoTitle")}>
            {t("topbar.demo")}
          </span>
        )}
      </div>
      <div className="dqright">
        <button
          type="button"
          className={tabClass("game")}
          aria-label={t("topbar.game")}
          aria-pressed={tab === "game"}
          title={t("topbar.game")}
          onClick={() => onTab("game")}
        >
          <IconSwords />
        </button>
        <button
          type="button"
          className={tabClass("history")}
          aria-label={t("topbar.history")}
          aria-pressed={tab === "history"}
          title={t("topbar.history")}
          onClick={() => onTab("history")}
        >
          <IconHistory />
        </button>
        <button
          type="button"
          className={tabClass("settings", "dqgear ")}
          aria-label={t("topbar.settings")}
          aria-pressed={tab === "settings"}
          title={updateVersion ? t("topbar.settingsUpdate", { version: updateVersion }) : t("topbar.settings")}
          data-update={updateVersion ? "true" : "false"}
          onClick={() => onTab("settings")}
        >
          <IconGear />
        </button>
        <button
          type="button"
          className="dqctl"
          aria-label={t("topbar.minimize")}
          title={t("topbar.minimize")}
          onClick={onMinimize}
        >
          <IconMin />
        </button>
        <button
          type="button"
          className="dqctl"
          aria-label={t("topbar.maximize")}
          title={t("topbar.maximize")}
          onClick={onToggleMaximize}
        >
          <IconMax />
        </button>
        <button
          type="button"
          className="dqctl dqclose"
          aria-label={t("topbar.close")}
          title={t("topbar.close")}
          onClick={onClose}
        >
          <IconClose />
        </button>
      </div>
    </div>
  );
}
