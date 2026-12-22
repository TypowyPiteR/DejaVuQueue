// Nazwy z list klienta League (przedmioty, zaklęcia, runy) — pobierane raz, trzymane w pamięci.

import { api } from "../api";
import type { ItemMeta } from "../types";

const itemMeta = new Map<number, ItemMeta | null>();
const itemPending = new Set<number>();
const itemListeners = new Set<() => void>();

let spells: ReadonlyMap<number, string> | null = null;
let perks: ReadonlyMap<number, string> | null = null;
let namesLoading: Promise<void> | null = null;
let namesVersion = 0;
const nameListeners = new Set<() => void>();

/** Metadane przedmiotu, jeśli już pobrane. */
export function itemMetaCached(id: number): ItemMeta | null {
  return itemMeta.get(id) ?? null;
}

/** Pobiera nazwę i cenę przedmiotu (raz); `null`, gdy klienta nie ma. */
export function loadItemMeta(id: number): void {
  if (itemMeta.has(id) || itemPending.has(id)) return;
  itemPending.add(id);
  void api
    .itemMeta(id)
    .catch(() => null)
    .then((meta) => {
      itemMeta.set(id, meta);
      itemPending.delete(id);
      itemListeners.forEach((listener) => listener());
    });
}

export function subscribeItemMeta(listener: () => void): () => void {
  itemListeners.add(listener);
  return () => {
    itemListeners.delete(listener);
  };
}

export function spellName(id: number): string | null {
  return spells?.get(id) ?? null;
}

export function perkName(id: number): string | null {
  return perks?.get(id) ?? null;
}

/** Numer zmieniany po załadowaniu nazw — snapshot do przerysowania. */
export function gameNamesVersion(): number {
  return namesVersion;
}

/** Ładuje nazwy zaklęć i run (raz na działanie aplikacji). */
export function loadGameNames(): Promise<void> {
  namesLoading ??= (async () => {
    const [spellList, perkList] = await Promise.all([
      api.spellNames().catch(() => new Map<number, string>()),
      api.perkNames().catch(() => new Map<number, string>()),
    ]);
    spells = spellList;
    perks = perkList;
    namesVersion += 1;
    nameListeners.forEach((listener) => listener());
  })();
  return namesLoading;
}

export function subscribeGameNames(listener: () => void): () => void {
  nameListeners.add(listener);
  return () => {
    nameListeners.delete(listener);
  };
}

/** Czyszczenie między testami. */
export function resetGameCache(): void {
  itemMeta.clear();
  itemPending.clear();
  spells = null;
  perks = null;
  namesLoading = null;
  namesVersion = 0;
}
