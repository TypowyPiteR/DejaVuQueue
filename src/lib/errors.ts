// Tekst błędu do pokazania użytkownikowi.

import i18n from "../i18n";

/** Komunikat błędu: rdzeń wysyła gotowy tekst w języku użytkownika, most Tauri — łańcuch albo `Error`. */
export function message(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  return JSON.stringify(error) ?? i18n.t("common.unknownError");
}
