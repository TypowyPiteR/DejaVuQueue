// Nazwy z list klienta League (przedmioty, zaklęcia, runy) — pobierane raz, trzymane w pamięci.

import { api } from "../api";
import i18n from "../i18n";
import type { ItemMeta } from "../types";

const itemMeta = new Map<number, ItemMeta | null>();
const itemPending = new Set<number>();
const itemListeners = new Set<() => void>();

let spells: ReadonlyMap<number, string> | null = null;
let perks: ReadonlyMap<number, string> | null = null;
let namesLoading: Promise<void> | null = null;
let namesVersion = 0;
// Numer generacji: odpowiedź sprzed zmiany języka nie może nadpisać nazw w nowym języku.
let namesGeneration = 0;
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
      // Brak danych (np. klient League nie działa) nie jest zapamiętywany: następne zamontowanie
      // spróbuje ponownie.
      if (meta) itemMeta.set(id, meta);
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

/** Ładuje nazwy zaklęć i run. Pusta lista (klient League nie działa) nie jest zapamiętywana —
 * następne zamontowanie spróbuje ponownie. */
export function loadGameNames(): Promise<void> {
  namesLoading ??= (async () => {
    const generation = namesGeneration;
    const [spellList, perkList] = await Promise.all([
      api.spellNames().catch(() => null),
      api.perkNames().catch(() => null),
    ]);
    // Zmiana języka w trakcie odczytu: ta odpowiedź jest nieaktualna i niczego nie nadpisuje.
    if (generation !== namesGeneration) return;
    spells = spellList && spellList.size > 0 ? spellList : null;
    perks = perkList && perkList.size > 0 ? perkList : null;
    if (spells === null || perks === null) namesLoading = null;
    namesVersion += 1;
    nameListeners.forEach((listener) => listener());
  })();
  return namesLoading;
}

/** Czyści zapamiętane nazwy i ładuje je od nowa: po zmianie języka (runy mają nazwy
 * w języku interfejsu) albo gdy poprzednie wczytanie nie dało nazw. */
export async function invalidateGameNames(): Promise<void> {
  namesGeneration += 1;
  namesLoading = null;
  spells = null;
  perks = null;
  await loadGameNames();
}

// Zmiana języka interfejsu zmienia nazwy run.
i18n.on("languageChanged", () => {
  void invalidateGameNames();
});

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
  namesGeneration += 1;
}
