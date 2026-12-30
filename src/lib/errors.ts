// Tekst błędu do pokazania użytkownikowi.

import i18n from "../i18n";

/** Komunikat błędu: rdzeń wysyła gotowy tekst w języku użytkownika, most Tauri — łańcuch albo `Error`.
 *  Wszystko inne (pusty tekst, `null`, obiekt, wartość cykliczna, BigInt) dostaje wspólny komunikat
 *  zamiast surowego JSON-a; obsługa błędu nie może sama rzucić wyjątku. */
export function message(error: unknown): string {
  try {
    if (error instanceof Error && error.message.trim() !== "") return error.message;
    if (typeof error === "string" && error.trim() !== "") return error;
  } catch {
    // Dziwny obiekt błędu (np. rzucający getter `message`) też dostaje wspólny komunikat.
  }
  return i18n.t("common.unknownError");
}
