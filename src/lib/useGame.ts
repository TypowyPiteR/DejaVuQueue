// Hakia nad pamięcią nazw gry i ikon przedmiotów.

import { useEffect, useSyncExternalStore } from "react";
import {
  gameNamesVersion,
  itemMetaCached,
  loadGameNames,
  loadItemMeta,
  subscribeGameNames,
  subscribeItemMeta,
} from "./game";

/** Nazwa i cena przedmiotu albo `null` (jeszcze nie pobrane albo klient nie działa). */
export function useItemMeta(id: number): ReturnType<typeof itemMetaCached> {
  useSyncExternalStore(subscribeItemMeta, () => itemMetaCached(id), () => null);
  useEffect(() => {
    loadItemMeta(id);
  }, [id]);
  return itemMetaCached(id);
}

/** Ikony przedmiotu, zaklęcia i runy — ten sam hak co ikony postaci (`useAssets.ts`). */
export { useIcon as useGameIcon } from "./useAssets";

/** Przerysowuje komponent, gdy nazwy zaklęć i run przyjdą z klienta. */
export function useGameNames(): void {
  useSyncExternalStore(subscribeGameNames, gameNamesVersion, () => 0);
  useEffect(() => {
    void loadGameNames();
  }, []);
}
