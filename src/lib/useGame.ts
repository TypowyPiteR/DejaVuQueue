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
import { iconUrl, loadIcon, subscribeIcons } from "./assets";

/** Nazwa i cena przedmiotu albo `null` (jeszcze nie pobrane albo klient nie działa). */
export function useItemMeta(id: number): ReturnType<typeof itemMetaCached> {
  useSyncExternalStore(subscribeItemMeta, () => itemMetaCached(id), () => null);
  useEffect(() => {
    loadItemMeta(id);
  }, [id]);
  return itemMetaCached(id);
}

/** Adres ikony przedmiotu, zaklęcia albo runy, albo `null`. */
export function useGameIcon(kind: "item" | "spell" | "perk", id: number): string | null {
  const url = useSyncExternalStore(subscribeIcons, () => iconUrl(kind, id), () => null);
  useEffect(() => {
    void loadIcon(kind, id);
  }, [kind, id]);
  return url;
}

/** Przerysowuje komponent, gdy nazwy zaklęć i run przyjdą z klienta. */
export function useGameNames(): void {
  useSyncExternalStore(subscribeGameNames, gameNamesVersion, () => 0);
  useEffect(() => {
    void loadGameNames();
  }, []);
}
