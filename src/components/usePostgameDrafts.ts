// Szkice notatek, które nie zostały jeszcze zapisane: ekran „Koniec gry” i „Historia” [D20].
// Szkic należy do konkretnego meczu [D3] — nowy mecz czyści stare szkice, zanim „Koniec gry”
// zacznie z nich czytać (initialDrafts), i nie zapisuje ich pod identyfikatorem nowego meczu.

import { useRef } from "react";
import { api } from "../api";
import { dirtyNotes } from "../lib/notes";
import type { MatchDraft } from "../lib/notes";
import type { NoteRecord, PostgameView } from "../types";

export function usePostgameDrafts(postgame: PostgameView | null) {
  const drafts = useRef<Map<string, string>>(new Map());
  const savedOnScreen = useRef<Map<string, string>>(new Map());
  const historyDrafts = useRef<MatchDraft[]>([]);
  // Mecz, do którego należą bieżące szkice i zapisane teksty na ekranie.
  const owner = useRef<number | null>(null);

  const gameId = postgame?.gameId ?? null;
  if (owner.current !== gameId) {
    owner.current = gameId;
    drafts.current = new Map();
    savedOnScreen.current = new Map();
    if (postgame) {
      // Notatki już zapisane na ekranie są znane od razu — otwarcie i zamknięcie pola bez zmian
      // nie zapisuje ich ponownie [recenzja pełna].
      for (const player of postgame.players) {
        if (player.note) savedOnScreen.current.set(player.puuid, player.note.text);
      }
    }
  }

  // Niezapisany tekst w polach notatek [D20]: zapisywany, zanim ekran zniknie albo program się
  // zrestartuje. `show` dostaje odświeżony ekran „Koniec gry” (zapisane notatki w polach).
  const flush = async (show: (view: PostgameView) => void): Promise<boolean> => {
    let ok = true;
    const ownerAtStart = owner.current;
    if (ownerAtStart !== null) {
      const currentDrafts = drafts.current;
      const dirty = dirtyNotes(currentDrafts, savedOnScreen.current, ownerAtStart);
      const results = await Promise.all(
        dirty.map(async (note) => {
          try {
            await api.saveNote(note.puuid, note.gameId, note.text);
            return note;
          } catch {
            ok = false;
            return null;
          }
        }),
      );
      // Nowa mapa: `drafts.current` bywa referencją stanu Postgame — mutowanie jej w miejscu
      // opróżniało otwarte pole po odświeżeniu widoku [recenzja przedwydaniowa].
      const nextDrafts = new Map(drafts.current);
      for (const note of results) {
        // Zapisany tekst znika ze szkiców, chyba że użytkownik zdążył go zmienić w trakcie;
        // nieudany zapis zostaje w szkicach do następnej próby [recenzja pełna].
        if (!note) continue;
        if (owner.current === ownerAtStart) savedOnScreen.current.set(note.puuid, note.text);
        if (nextDrafts.get(note.puuid) === note.text) nextDrafts.delete(note.puuid);
      }
      drafts.current = nextDrafts;
      if (dirty.length > 0) {
        const fresh = await api.getPostgame().catch(() => null);
        // Odświeżony widok może dotyczyć już innego meczu — nie podmienia ekranu starego.
        if (fresh && fresh.gameId === ownerAtStart) {
          if (owner.current === ownerAtStart) {
            savedOnScreen.current = new Map(
              fresh.players
                .filter((player) => player.note)
                .map((player) => [player.puuid, (player.note as NoteRecord).text]),
            );
          }
          show(fresh);
        }
      }
    }
    // To samo dla niezapisanych notatek na ekranie „Historia”.
    const pending = historyDrafts.current.filter((note) => note.text.trim() !== "");
    const saved = new Set<string>();
    await Promise.all(
      pending.map(async (note) => {
        try {
          await api.saveNote(note.puuid, note.gameId, note.text);
          saved.add(`${note.puuid}:${note.gameId}:${note.text}`);
        } catch {
          ok = false;
        }
      }),
    );
    historyDrafts.current = historyDrafts.current.filter((note) => {
      if (note.text.trim() === "") return false;
      // Zostaje nieudany zapis i tekst zmieniony w trakcie; zapisany i niezmieniony znika.
      return !saved.has(`${note.puuid}:${note.gameId}:${note.text}`);
    });
    return ok;
  };

  return { drafts, savedOnScreen, historyDrafts, flush };
}
