// Kwadratowe ikony z dymkiem: przedmioty i zaklęcia (dymek zawiera samą nazwę).

import { useGameIcon, useItemMeta } from "../lib/useGame";

/** Ikona przedmiotu; `id === null` to pusty slot. */
export function ItemIcon({ id, trinket = false }: { id: number | null; trinket?: boolean }) {
  return id === null ? (
    <span className="it">
      <span className="ic empty" />
    </span>
  ) : (
    <ItemIconImage id={id} trinket={trinket} />
  );
}

function ItemIconImage({ id, trinket }: { id: number; trinket: boolean }) {
  const src = useGameIcon("item", id);
  const meta = useItemMeta(id);
  const tip = meta?.name ?? (trinket ? "Przedmiot dodatkowy" : "Przedmiot");
  return (
    <span className={trinket ? "it trinket" : "it"} data-tip={tip}>
      <span className={trinket ? "ic trinket" : "ic"}>{src ? <img src={src} alt="" /> : null}</span>
    </span>
  );
}

/** Ikona zaklęcia przywoływacza; `id === null` to pusty slot. */
export function SpellIcon({ id, name }: { id: number | null; name?: string | null }) {
  return id === null ? (
    <span className="it">
      <span className="ic empty" />
    </span>
  ) : (
    <SpellIconImage id={id} name={name} />
  );
}

function SpellIconImage({ id, name }: { id: number; name?: string | null }) {
  const src = useGameIcon("spell", id);
  return (
    <span className="it" data-tip={name ?? "Zaklęcie"}>
      <span className="ic">{src ? <img src={src} alt="" /> : null}</span>
    </span>
  );
}
