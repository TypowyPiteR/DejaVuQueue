// Portret w okręgu: postaci (karta na ekranie gry) albo ikona przywoływacza (karta w lobby).
// Ikona pochodzi z klienta League (Rust cache'uje ją na dysku); zanim przyjdzie — albo gdy klienta
// nie ma — w okręgu widać literę nazwy.

import { useChampionInitial, useIcon } from "../../lib/useAssets";

export function Portrait({
  championId,
  iconId,
  initial,
  size = "champ",
}: {
  championId?: number;
  /** Ikona przywoływacza z klienta — zamiast portretu postaci (w lobby nie ma jeszcze postaci). */
  iconId?: number;
  /** Litera w okręgu, dopóki nie ma ikony przywoływacza; domyślnie `?`. */
  initial?: string;
  size?: "champ" | "mini";
}) {
  const withIcon = iconId !== undefined;
  const src = useIcon(withIcon ? "profile" : "champion", (withIcon ? iconId : championId) ?? 0);
  const championInitial = useChampionInitial(withIcon ? 0 : (championId ?? 0));
  return (
    <span className={size} data-k={withIcon ? (initial ?? "?") : championInitial}>
      {src && <img src={src} alt="" draggable={false} />}
    </span>
  );
}
