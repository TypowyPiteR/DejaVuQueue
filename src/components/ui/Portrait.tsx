// Portret postaci w okręgu. Ikona pochodzi z klienta League (Rust cache'uje ją na dysku);
// zanim przyjdzie — albo gdy klienta nie ma — w okręgu widać literę nazwy postaci.

import { useChampionInitial, useIcon } from "../../lib/useAssets";

export function Portrait({
  championId,
  size = "champ",
}: {
  championId: number;
  size?: "champ" | "mini";
}) {
  const src = useIcon("champion", championId);
  const initial = useChampionInitial(championId);
  return (
    <span className={size} data-k={initial}>
      {src && <img src={src} alt="" draggable={false} />}
    </span>
  );
}
