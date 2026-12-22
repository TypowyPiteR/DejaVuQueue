// Ikony i nazwy z klienta League, trzymane w pamięci na czas działania aplikacji.
// Pobieranie idzie przez `api` (Rust cache'uje pliki na dysku), tu tylko pilnujemy,
// żeby ta sama ikona nie była żądana dwa razy.

import { api } from "../api";

export type AssetKind = "champion" | "item" | "spell";

const icons = new Map<string, string>();
const pending = new Map<string, Promise<string | null>>();
const iconListeners = new Set<() => void>();

let names: ReadonlyMap<number, string> | null = null;
let namesLoading: Promise<void> | null = null;
const nameListeners = new Set<() => void>();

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

/** Nazwa postaci, jeśli już jest załadowana. */
export function championName(id: number): string | null {
  return names?.get(id) ?? null;
}

/** Ładuje nazwy postaci (raz na działanie aplikacji). */
export function loadChampionNames(): Promise<void> {
  if (names) return Promise.resolve();
  namesLoading ??= (async () => {
    try {
      names = await api.championNames();
    } catch {
      names = new Map();
    }
    nameListeners.forEach((listener) => listener());
  })();
  return namesLoading;
}

export function subscribeNames(listener: () => void): () => void {
  nameListeners.add(listener);
  return () => {
    nameListeners.delete(listener);
  };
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
  names = null;
  namesLoading = null;
}
