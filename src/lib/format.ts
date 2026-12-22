// Formatowanie tekstów interfejsu po polsku.

import type { ImportReport, RestoreReport } from "../types";

type Forms = [one: string, few: string, many: string];

/** Polska odmiana liczby: 1 mecz, 2 mecze, 5 meczów (12–14 → „meczów”, 22 → „mecze”). */
export function plural(count: number, forms: Forms): string {
  const last = Math.abs(count) % 10;
  const tens = Math.floor((Math.abs(count) % 100) / 10);
  const form =
    count === 1 ? 0 : tens === 1 || last === 0 || last >= 5 ? 2 : last >= 2 ? 1 : 2;
  return `${count} ${forms[form]}`;
}

export function formatMatches(count: number): string {
  return plural(count, ["mecz", "mecze", "meczów"]);
}

export function formatPlayers(count: number): string {
  return plural(count, ["gracz", "gracze", "graczy"]);
}

export function formatNotes(count: number): string {
  return plural(count, ["notatka", "notatki", "notatek"]);
}

/** Liczba z tysiącami oddzielonymi spacją niełamiącą: „32 366”. */
export function formatNumber(value: number): string {
  return String(Math.round(value)).replace(/\B(?=(\d{3})+(?!\d))/g, "\u00a0");
}

/** Wynik importu historii jednym zdaniem; części z zerem są pomijane. */
export function formatImportReport(report: ImportReport): string {
  const parts: string[] = [];
  if (report.fetched === 0) parts.push("Żadnych nowych meczów");
  else parts.push(`Pobrano ${formatMatches(report.fetched)}`);
  if (report.newPlayers > 0) {
    parts.push(plural(report.newPlayers, ["nowy gracz", "nowych graczy", "nowych graczy"]));
  }
  if (report.skippedExisting > 0) {
    parts.push(plural(report.skippedExisting, ["już był", "już były", "już było"]));
  }
  if (report.skippedFiltered > 0) {
    parts.push(plural(report.skippedFiltered, ["pominięty", "pominięte", "pominiętych"]));
  }
  if (report.failed > 0) parts.push(`${report.failed} nie udało się pobrać`);
  return parts.join(", ");
}

/** Wynik wczytania kopii danych: ile meczów i pod jaką nazwą została poprzednia baza. */
export function formatRestore(report: RestoreReport): string {
  const loaded = `Wczytano ${formatMatches(report.matches)}`;
  return report.backupFile === null
    ? `${loaded}.`
    : `${loaded}. Poprzednia baza: ${report.backupFile}`;
}

const DAY = 86_400_000;

function startOfDay(date: Date): number {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** Czas, jaki minął od daty: dziś, wczoraj, 3 dni temu, 2 miesiące temu, 1 rok temu. */
export function formatAgo(atMs: number, nowMs: number = Date.now()): string {
  const date = new Date(atMs);
  const now = new Date(nowMs);
  const days = Math.round((startOfDay(now) - startOfDay(date)) / DAY);
  if (days <= 0) return "dziś";
  if (days === 1) return "wczoraj";
  if (days < 32) return `${days} dni temu`;

  let months = (now.getFullYear() - date.getFullYear()) * 12 + (now.getMonth() - date.getMonth());
  if (now.getDate() < date.getDate()) months -= 1;
  if (months < 12) return `${plural(months, ["miesiąc", "miesiące", "miesięcy"])} temu`;
  const years = Math.floor(months / 12);
  return `${plural(years, ["rok", "lata", "lat"])} temu`;
}

export function formatKda(kda: { kills: number; deaths: number; assists: number }): string {
  return `${kda.kills}/${kda.deaths}/${kda.assists}`;
}

/** Czas meczu w minutach i sekundach: „25:00”. */
export function formatDuration(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  return `${minutes}:${String(rest).padStart(2, "0")}`;
}

/** Liczba wcześniejszych notatek: „1 wcześniejsza”, „2 wcześniejsze”, „5 wcześniejszych”. */
export function formatOlderNotes(count: number): string {
  return plural(count, ["wcześniejsza", "wcześniejsze", "wcześniejszych"]);
}

/** Nazwa z tagiem: „Zębak#EUNE”, a bez tagu sama nazwa. */
export function fullName(gameName: string, tagLine: string): string {
  return tagLine ? `${gameName}#${tagLine}` : gameName;
}
