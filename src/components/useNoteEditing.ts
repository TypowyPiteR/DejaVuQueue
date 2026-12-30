// Wspólny stan notatek pól edycji w „Historii” i na „Koniec gry”: zapis, usunięcie i komunikaty
// błędów przy polu. Dzięki temu oba ekrany zachowują się tak samo, także po nieudanym usunięciu.

import { useState } from "react";
import { message } from "../lib/errors";
import type { NoteRecord } from "../types";

/** Wynik kosza: usunęło zapisaną notatkę, zamknęło nowy wpis albo się nie udało. */
export type TrashOutcome = "deleted" | "empty" | "failed";

export function useNoteEditing<K>({
  initialNotes,
  save,
  remove,
}: {
  initialNotes?: Map<K, NoteRecord>;
  save: (key: K, text: string) => Promise<NoteRecord>;
  remove: (key: K) => Promise<boolean>;
}) {
  // Notatki znane ekranowi: z danych, potem aktualizowane po zapisie i usunięciu.
  const [notes, setNotes] = useState<Map<K, NoteRecord>>(() => initialNotes ?? new Map());
  // Nieudany zapis albo usunięcie: komunikat przy polu.
  const [errors, setErrors] = useState<Map<K, string>>(new Map());

  const clearError = (key: K) =>
    setErrors((current) => {
      if (!current.has(key)) return current;
      const next = new Map(current);
      next.delete(key);
      return next;
    });
  const clearErrors = () => setErrors((current) => (current.size === 0 ? current : new Map()));
  const fail = (key: K, problem: unknown) =>
    setErrors((current) => new Map(current).set(key, message(problem)));

  const commit = async (key: K, text: string): Promise<boolean> => {
    try {
      const record = await save(key, text);
      clearError(key);
      setNotes((current) => new Map(current).set(key, record));
      return true;
    } catch (problem) {
      // Nieudany zapis: komunikat, a tekst zostaje w polu.
      fail(key, problem);
      return false;
    }
  };

  // Kosz: przy zapisanej notatce usuwa ją, przy nowym wpisie tylko zamyka pole.
  const trash = async (key: K): Promise<TrashOutcome> => {
    if (!notes.has(key)) {
      // Nowy wpis: nie ma czego usuwać, stary komunikat błędu też znika.
      clearError(key);
      return "empty";
    }
    try {
      await remove(key);
    } catch (problem) {
      fail(key, problem);
      return "failed";
    }
    // Udane usunięcie czyści stary komunikat błędu [ekrany-standards-2].
    clearError(key);
    setNotes((current) => {
      const next = new Map(current);
      next.delete(key);
      return next;
    });
    return "deleted";
  };

  return { notes, setNotes, errors, clearError, clearErrors, commit, trash };
}
