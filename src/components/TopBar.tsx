// Własny pasek górny okna: znak i nazwa | zakładki „Gra”, „Historia”, „Ustawienia” na środku
// (ikona z podpisem; w wąskim oknie sama ikona) | przyciski okna. Zakładki są rozłączne — aktywna
// jest dokładnie jedna.

import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Problem, Tab } from "../types";
import {
  IconClose,
  IconGear,
  IconHistory,
  IconMax,
  IconMin,
  IconRestart,
  IconSwords,
} from "./ui/Icons";
import { Mark } from "./ui/Mark";

/** Wąskie okno (ten sam próg co w base.css: podpisy zakładek znikają poniżej 860 px). */
const NARROW_QUERY = "(max-width: 859px)";

function useNarrowLayout() {
  const [narrow, setNarrow] = useState(() =>
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(NARROW_QUERY).matches,
  );
  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return;
    const query = window.matchMedia(NARROW_QUERY);
    const update = () => setNarrow(query.matches);
    update();
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);
  return narrow;
}

export function TopBar({
  tab,
  clientConnected,
  demo = false,
  updateVersion = null,
  problem = null,
  onTab,
  onRestart,
  onMinimize,
  onToggleMaximize,
  onClose,
  canMaximize = true,
}: {
  tab: Tab;
  clientConnected: boolean;
  /** Czy okno da się maksymalizować: nie przy stałym rozmiarze okna (zgłoszenie 15, pkt 2). */
  canMaximize?: boolean;
  demo?: boolean;
  /** Numer nowej wersji, gdy jest do pobrania. */
  updateVersion?: string | null;
  /** Problem zgłoszony przez rdzeń; klient niedostępny zmienia kolor kropki stanu. */
  problem?: Problem | null;
  onTab: (tab: Tab) => void;
  /** „Restartuj” — czwarty przycisk od prawej, przed przyciskami okna. */
  onRestart: () => void;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  // Przy widocznym podpisie zakładka nie potrzebuje podpowiedzi; w wąskim oknie zostaje sama ikona.
  const narrow = useNarrowLayout();
  // Stan klienta w podpowiedzi kropki: klient nie odpowiada to coś innego niż klient wyłączony.
  const clientTitle = clientConnected
    ? t("topbar.clientConnected")
    : problem?.kind === "unreachable"
      ? t("topbar.clientUnreachable")
      : t("topbar.clientOff");
  const tabClass = (name: Tab, extra?: string) =>
    ["dqctl", "dqtab", extra, tab === name ? "on" : ""].filter(Boolean).join(" ");
  const tabs: Array<{ name: Tab; label: string; icon: ReactNode; extra?: string; title?: string }> = [
    {
      name: "game",
      label: t("topbar.game"),
      icon: <IconSwords />,
      title: narrow ? t("topbar.game") : undefined,
    },
    {
      name: "history",
      label: t("topbar.history"),
      icon: <IconHistory />,
      title: narrow ? t("topbar.history") : undefined,
    },
    {
      name: "settings",
      label: t("topbar.settings"),
      icon: <IconGear />,
      extra: "dqgear",
      title: updateVersion ? t("topbar.settingsUpdate", { version: updateVersion }) : t("topbar.settings"),
    },
  ];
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
      {/* Środek okna, nie środek wolnego miejsca: zakładki nie podskakują, gdy lewy blok zmienia
          szerokość (kropka stanu, znacznik „Demo”). */}
      <div className="dqtabs">
        {tabs.map(({ name, label, icon, extra, title }) => (
          <button
            key={name}
            type="button"
            className={tabClass(name, extra)}
            aria-label={label}
            aria-pressed={tab === name}
            title={title}
            data-update={name === "settings" ? (updateVersion ? "true" : "false") : undefined}
            onClick={() => onTab(name)}
          >
            {/* Ikona we własnym elemencie: przy niej stoi znacznik nowej wersji, nie przy krawędzi
                zakładki. */}
            <span className="ic">{icon}</span>
            <span className="lbl">{label}</span>
          </button>
        ))}
      </div>
      <div className="dqright">
        {/* „Restartuj” — czwarty przycisk od prawej, przed przyciskami okna [zgłoszenie 9, pkt 1]. */}
        <button
          type="button"
          className="dqctl dqrestart"
          aria-label={t("topbar.restart")}
          title={t("topbar.restart")}
          onClick={onRestart}
        >
          <IconRestart />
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
        {canMaximize && (
          <button
            type="button"
            className="dqctl"
            aria-label={t("topbar.maximize")}
            title={t("topbar.maximize")}
            onClick={onToggleMaximize}
          >
            <IconMax />
          </button>
        )}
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
