// Tekst błędu do pokazania użytkownikowi.

/** Komunikat błędu: rdzeń wysyła gotowy tekst po polsku, most Tauri — łańcuch albo `Error`. */
export function message(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === "string" ? error : JSON.stringify(error) ?? "Nieznany błąd";
}
