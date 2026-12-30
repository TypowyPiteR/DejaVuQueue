// Nazwy z list klienta League (przedmioty, zaklęcia, runy) — pobierane raz, trzymane w pamięci.

import { api } from "../api";
import i18n from "../i18n";
import type { ItemMeta } from "../types";
import { createLazyNames } from "./assets";

const itemMeta = new Map<number, ItemMeta | null>();
const itemPending = new Set<number>();
const itemListeners = new Set<() => void>();

const spells = createLazyNames<ReadonlyMap<number, string>>();
const perks = createLazyNames<ReadonlyMap<number, string>>();

const nonEmpty = (loaded: ReadonlyMap<number, string> | null) =>
  loaded && loaded.size > 0 ? loaded : null;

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
  return spells.get()?.get(id) ?? null;
}

export function perkName(id: number): string | null {
  return perks.get()?.get(id) ?? null;
}

/** Numer zmieniany po załadowaniu nazw — snapshot do przerysowania. */
export function gameNamesVersion(): number {
  return spells.version() + perks.version();
}

const fetchSpells = () => api.spellNames().then(nonEmpty, () => null);
const fetchPerks = () => api.perkNames().then(nonEmpty, () => null);

/** Ładuje nazwy zaklęć i run. Pusta lista (klient League nie działa) nie jest zapamiętywana —
 * następne zamontowanie spróbuje ponownie. */
export function loadGameNames(): Promise<void> {
  return Promise.all([spells.load(fetchSpells), perks.load(fetchPerks)]).then(() => {});
}

/** Czyści zapamiętane nazwy i ładuje je od nowa: po zmianie języka (runy mają nazwy
 * w języku interfejsu) albo gdy poprzednie wczytanie nie dało nazw. */
export function invalidateGameNames(): Promise<void> {
  return Promise.all([spells.reload(fetchSpells), perks.reload(fetchPerks)]).then(() => {});
}

// Zmiana języka interfejsu zmienia nazwy run.
i18n.on("languageChanged", () => {
  void invalidateGameNames();
});

export function subscribeGameNames(listener: () => void): () => void {
  const unsubscribeSpells = spells.subscribe(listener);
  const unsubscribePerks = perks.subscribe(listener);
  return () => {
    unsubscribeSpells();
    unsubscribePerks();
  };
}

/** Czyszczenie między testami. */
export function resetGameCache(): void {
  itemMeta.clear();
  itemPending.clear();
  spells.reset();
  perks.reset();
}
