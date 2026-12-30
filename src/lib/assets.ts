// Ikony i nazwy z klienta League, trzymane w pamięci na czas działania aplikacji.
// Pobieranie idzie przez `api` (Rust cache'uje pliki na dysku), tu tylko pilnujemy,
// żeby ta sama ikona nie była żądana dwa razy.

import { api } from "../api";

export type AssetKind = "champion" | "item" | "spell" | "perk" | "profile";

const icons = new Map<string, string>();
const pending = new Map<string, Promise<string | null>>();
const iconListeners = new Set<() => void>();

/** Zasób nazw pobierany raz; trzyma licznik generacji, żeby spóźniona odpowiedź po
 *  unieważnieniu nie nadpisała nowszej wartości (np. po zmianie języka interfejsu). */
export interface LazyNames<T> {
  /** Zapamiętana wartość albo `null`. */
  get(): T | null;
  /** Licznik zmian wartości — snapshot dla `useSyncExternalStore`. */
  version(): number;
  /** Ładuje raz; wynik `null` nie jest zapamiętywany, więc następna próba znów zapyta. */
  load(fetch: () => Promise<T | null>): Promise<void>;
  /** Unieważnia zapamiętaną wartość i ładuje od nowa. */
  reload(fetch: () => Promise<T | null>): Promise<void>;
  subscribe(listener: () => void): () => void;
  /** Czyszczenie między testami. */
  reset(): void;
}

/** Wspólny mechanizm pamięci nazw dla `assets.ts` i `game.ts`. */
export function createLazyNames<T>(): LazyNames<T> {
  let value: T | null = null;
  let loading: Promise<void> | null = null;
  // Numer generacji: odpowiedź sprzed unieważnienia nie może nadpisać nowej wartości.
  let generation = 0;
  let changes = 0;
  const listeners = new Set<() => void>();

  function load(fetch: () => Promise<T | null>): Promise<void> {
    if (value !== null) return Promise.resolve();
    loading ??= (async () => {
      const generationAtStart = generation;
      let loaded: T | null = null;
      try {
        loaded = await fetch();
      } catch {
        loaded = null;
      }
      if (generationAtStart !== generation) return;
      if (loaded !== null) {
        value = loaded;
        changes += 1;
      } else {
        loading = null;
      }
      listeners.forEach((listener) => listener());
    })();
    return loading;
  }

  return {
    get: () => value,
    version: () => changes,
    load,
    reload: async (fetch) => {
      generation += 1;
      value = null;
      loading = null;
      await load(fetch);
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    reset: () => {
      generation += 1;
      value = null;
      loading = null;
      changes = 0;
    },
  };
}

const key = (kind: AssetKind, id: number) => `${kind}/${id}`;

/** Ikona już pobrana, albo `null`. */
export function iconUrl(kind: AssetKind, id: number): string | null {
  return icons.get(key(kind, id)) ?? null;
}

/** Pobiera ikonę (raz); `null`, gdy klient League nie działa albo ikony nie ma. */
export function loadIcon(kind: AssetKind, id: number): Promise<string | null> {
  const existing = icons.get(key(kind, id));
  if (existing) return Promise.resolve(existing);
  const running = pending.get(key(kind, id));
  if (running) return running;
  const request = (async () => {
    try {
      const url = await api.assetUrl(kind, id);
      icons.set(key(kind, id), url);
      iconListeners.forEach((listener) => listener());
      return url;
    } catch {
      return null;
    } finally {
      pending.delete(key(kind, id));
    }
  })();
  pending.set(key(kind, id), request);
  return request;
}

export function subscribeIcons(listener: () => void): () => void {
  iconListeners.add(listener);
  return () => {
    iconListeners.delete(listener);
  };
}

// Nazwy postaci przychodzą z klienta League w języku klienta — zmiana języka interfejsu ich nie
// dotyczy (wbudowane w programie są tylko nazwy run i skróty trybów, patrz `game.ts`).
const names = createLazyNames<ReadonlyMap<number, string>>();

const nonEmpty = (loaded: ReadonlyMap<number, string> | null) =>
  loaded && loaded.size > 0 ? loaded : null;

/** Nazwa postaci, jeśli już jest załadowana. */
export function championName(id: number): string | null {
  return names.get()?.get(id) ?? null;
}

/** Ładuje nazwy postaci. Pusta lista (klient League nie działa) nie jest zapamiętywana —
 * następne zamontowanie spróbuje ponownie. */
export function loadChampionNames(): Promise<void> {
  return names.load(() => api.championNames().then(nonEmpty, () => null));
}

/** Czyści nazwy postaci i ładuje je od nowa (np. gdy poprzednia próba nie dała nazw). */
export async function invalidateChampionNames(): Promise<void> {
  await names.reload(() => api.championNames().then(nonEmpty, () => null));
}

export function subscribeNames(listener: () => void): () => void {
  return names.subscribe(listener);
}

/** Pierwsza litera nazwy postaci, wielka; `?`, gdy nazwy nie znamy. */
export function championInitial(id: number): string {
  const name = championName(id);
  return name ? name.charAt(0).toUpperCase() : "?";
}

/** Czyszczenie między testami. */
export function resetAssetCache(): void {
  icons.clear();
  pending.clear();
  names.reset();
}
