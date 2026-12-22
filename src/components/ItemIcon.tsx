// Kwadratowe ikony z dymkiem: przedmioty (z nazwą i ceną) i zaklęcia (z nazwą).

import { formatNumber } from "../lib/format";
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
  const kind = trinket ? " · przedmiot dodatkowy" : "";
  const price = trinket || meta?.priceTotal == null ? "" : ` · ${formatNumber(meta.priceTotal)} zł`;
  const tip = meta ? `${meta.name}${kind}${price}` : trinket ? "Przedmiot dodatkowy" : "Przedmiot";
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
      <span className="ic sm empty" />
    </span>
  ) : (
    <SpellIconImage id={id} name={name} />
  );
}

function SpellIconImage({ id, name }: { id: number; name?: string | null }) {
  const src = useGameIcon("spell", id);
  return (
    <span className="it" data-tip={name ?? "Zaklęcie"}>
      <span className="ic sm">{src ? <img src={src} alt="" /> : null}</span>
    </span>
  );
}
