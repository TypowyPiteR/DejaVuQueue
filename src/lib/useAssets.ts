// Hakia nad pamięcią ikon i nazw: komponent przerysowuje się, gdy ikona albo nazwa przyjdzie.

import { useEffect, useSyncExternalStore } from "react";
import {
  championInitial,
  iconUrl,
  loadChampionNames,
  loadIcon,
  subscribeIcons,
  subscribeNames,
} from "./assets";

/** Adres ikony albo `null`; w tle pobieramy ikonę z klienta League. */
export function useIcon(
  kind: "champion" | "item" | "spell" | "profile",
  id: number,
): string | null {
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
