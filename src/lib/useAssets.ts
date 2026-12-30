// Hakia nad pamięcią ikon i nazw: komponent przerysowuje się, gdy ikona albo nazwa przyjdzie.

import { useEffect, useSyncExternalStore } from "react";
import {
  championInitial,
  iconUrl,
  loadChampionNames,
  loadIcon,
  subscribeIcons,
  subscribeNames,
  type AssetKind,
} from "./assets";

/** Adres ikony (postaci, przedmiotu, zaklęcia, runy albo portretu) albo `null`;
 *  w tle pobieramy ikonę z klienta League. */
export function useIcon(kind: AssetKind, id: number): string | null {
  const url = useSyncExternalStore(subscribeIcons, () => iconUrl(kind, id), () => null);
  useEffect(() => {
    void loadIcon(kind, id);
  }, [kind, id]);
  return url;
}

/** Litera nazwy postaci; najpierw `?`, po załadowaniu nazw — np. `A` dla Annie. */
export function useChampionInitial(id: number): string {
  const initial = useSyncExternalStore(subscribeNames, () => championInitial(id), () => "?");
  useEffect(() => {
    void loadChampionNames();
  }, []);
  return initial;
}
