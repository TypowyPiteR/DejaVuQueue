// Ikony z dymkiem: przedmioty i zaklęcia w kwadratach, runy w kółkach (dymek zawiera samą
// nazwę). Nazwa jest też etykietą dostępności — dymek widzi tylko ten, kto widzi i ma mysz.
// Pusty slot ma klasę `vacant`, nie `empty`: `.history .empty` to odstęp komunikatów
// „nic nie znaleziono” i slot łapał go zamiast mieć rozmiar ikony.

import { useTranslation } from "react-i18next";
import { useGameIcon, useItemMeta } from "../lib/useGame";

/** Ikona przedmiotu; `id === null` to pusty slot. */
export function ItemIcon({ id, trinket = false }: { id: number | null; trinket?: boolean }) {
  return id === null ? (
    <span className="it">
      <span className="ic vacant" />
    </span>
  ) : (
    <ItemIconImage id={id} trinket={trinket} />
  );
}

function ItemIconImage({ id, trinket }: { id: number; trinket: boolean }) {
  const { t } = useTranslation();
  const src = useGameIcon("item", id);
  const meta = useItemMeta(id);
  const tip = meta?.name ?? (trinket ? t("history.itemTrinket") : t("history.item"));
  return (
    <span className={trinket ? "it trinket" : "it"} data-tip={tip} role="img" aria-label={tip}>
      <span className={trinket ? "ic trinket" : "ic"}>{src ? <img src={src} alt="" /> : null}</span>
    </span>
  );
}

/** Ikona zaklęcia przywoływacza; `id === null` to pusty slot. */
export function SpellIcon({ id, name }: { id: number | null; name?: string | null }) {
  return id === null ? (
    <span className="it">
      <span className="ic vacant" />
    </span>
  ) : (
    <SpellIconImage id={id} name={name} />
  );
}

function SpellIconImage({ id, name }: { id: number; name?: string | null }) {
  const { t } = useTranslation();
  const src = useGameIcon("spell", id);
  return (
    <span className="it" data-tip={name ?? t("history.spell")} role="img" aria-label={name ?? t("history.spell")}>
      <span className="ic">{src ? <img src={src} alt="" /> : null}</span>
    </span>
  );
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
