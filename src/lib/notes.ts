// Pomocniki pól notatek na ekranie „Koniec gry”.

/** Indeks następnego obecnego pola w danym kierunku; `null`, gdy takiego nie ma. */
export function nextFieldIndex(current: number, present: number[], direction: 1 | -1): number | null {
  const candidates =
    direction === 1
      ? present.filter((index) => index > current)
      : present.filter((index) => index < current).reverse();
  return candidates[0] ?? null;
}

/** Niezapisany tekst notatki do meczu gracza. */
export interface MatchDraft {
  puuid: string;
  gameId: number;
  text: string;
}

/** Pola, których tekst różni się od zapisanego i nie jest pusty. */
export function dirtyNotes(drafts: Map<string, string>, saved: Map<string, string>, gameId: number): MatchDraft[] {
  return [...drafts]
    .filter(([puuid, text]) => text.trim() !== "" && text !== (saved.get(puuid) ?? ""))
    .map(([puuid, text]) => ({ puuid, gameId, text }));
}
