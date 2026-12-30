// Ikony z dymkiem: przedmioty w kwadratach, zaklęcia i runy w kółkach (dymek zawiera samą
// nazwę). Nazwa jest też etykietą dostępności — dymek widzi tylko ten, kto widzi i ma mysz.
// Pusty slot ma klasę `vacant`, nie `empty`: `.history .empty` to odstęp komunikatów
// „nic nie znaleziono” i slot łapał go zamiast mieć rozmiar ikony.

import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useGameIcon, useItemMeta } from "../lib/useGame";

/** Slot ikony w kwadracie: pusty (bez dymka) albo z ikoną i dymkiem/tajnikiem. */
function Slot({
  tip,
  trinket = false,
  children,
}: {
  /** `null` — pusty slot; tekst — nazwa w dymku i etykieta dostępności. */
  tip: string | null;
  trinket?: boolean;
  children?: ReactNode;
}) {
  if (tip === null) {
    return (
      <span className="it">
        <span className="ic vacant" />
      </span>
    );
  }
  return (
    <span className={trinket ? "it trinket" : "it"} data-tip={tip} role="img" aria-label={tip}>
      <span className={trinket ? "ic trinket" : "ic"}>{children}</span>
    </span>
  );
}

/** Ikona przedmiotu; `id === null` to pusty slot. */
export function ItemIcon({ id, trinket = false }: { id: number | null; trinket?: boolean }) {
  if (id === null) return <Slot tip={null} />;
  return <ItemIconImage id={id} trinket={trinket} />;
}

function ItemIconImage({ id, trinket }: { id: number; trinket: boolean }) {
  const { t } = useTranslation();
  const src = useGameIcon("item", id);
  const meta = useItemMeta(id);
  const tip = meta?.name ?? (trinket ? t("history.itemTrinket") : t("history.item"));
  return (
    <Slot tip={tip} trinket={trinket}>
      {src ? <img src={src} alt="" /> : null}
    </Slot>
  );
}

/** Ikona zaklęcia przywoływacza; `id === null` to pusty slot. */
export function SpellIcon({ id, name }: { id: number | null; name?: string | null }) {
  if (id === null) return <Slot tip={null} />;
  return <SpellIconImage id={id} name={name} />;
}

function SpellIconImage({ id, name }: { id: number; name?: string | null }) {
  const { t } = useTranslation();
  const src = useGameIcon("spell", id);
  const tip = name ?? t("history.spell");
  return <Slot tip={tip}>{src ? <img src={src} alt="" /> : null}</Slot>;
}

/** Runa w okrągłej ramce (jak w grze); kamień szczytowy ma złoty pierścień. Nazwa jest tylko
 *  w dymku, a bez ikony kółko pokazuje literę nazwy — jak karta bez portretu. */
export function RuneIcon({ id, name, keystone = false }: { id: number; name: string | null; keystone?: boolean }) {
  const { t } = useTranslation();
  const src = useGameIcon("perk", id);
  const letter = name ? Array.from(name)[0] : null;
  const inside = src ? <img src={src} alt="" /> : (letter ? <span className="k">{letter}</span> : null);
  return (
    <span
      className={keystone ? "it rune keystone" : "it rune"}
      data-tip={name ?? t("history.rune", { id })}
      role="img"
      aria-label={name ?? t("history.rune", { id })}
    >
      <span className="ic">{inside}</span>
    </span>
  );
}
