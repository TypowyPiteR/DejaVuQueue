// Formatowanie tekstów interfejsu w bieżącym języku — teksty i odmiana pochodzą z plików
// tłumaczeń (`src/i18n`), liczby całkowite mają tysiące oddzielone spacją niełamiącą.

import i18n from "../i18n";
import type { RestoreReport } from "../types";

export function formatMatches(count: number): string {
  return i18n.t("common.matches", { count });
}

export function formatPlayers(count: number): string {
  return i18n.t("common.players", { count });
}

export function formatNotes(count: number): string {
  return i18n.t("common.notes", { count });
}

/** Liczba z tysiącami oddzielonymi spacją niełamiącą: „32 366”. */
export function formatNumber(value: number): string {
  return String(Math.round(value)).replace(/\B(?=(\d{3})+(?!\d))/g, "\u00a0");
}

/** Wynik wczytania kopii danych: ile meczów i pod jaką nazwą została poprzednia baza. */
export function formatRestore(report: RestoreReport): string {
  const loaded = i18n.t("settings.restore", { count: report.matches });
  if (report.backupFile === null) return `${loaded}.`;
  return `${loaded}. ${i18n.t("settings.restoreBackup", { backup: report.backupFile })}`;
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
  if (days <= 0) return i18n.t("ago.today");
  if (days === 1) return i18n.t("ago.yesterday");
  if (days < 32) return i18n.t("ago.days", { count: days });

  let months = (now.getFullYear() - date.getFullYear()) * 12 + (now.getMonth() - date.getMonth());
  if (now.getDate() < date.getDate()) months -= 1;
  if (months < 12) return i18n.t("ago.months", { count: months });
  const years = Math.floor(months / 12);
  return i18n.t("ago.years", { count: years });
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
  return i18n.t("common.olderNotes", { count });
}

/** Nazwa z tagiem: „Gracz#EUNE”, a bez tagu sama nazwa; gdy klient nie podał nazwy — napis
 * zastępczy (tak bywa przy kontach anonimowych). */
export function fullName(gameName: string, tagLine: string): string {
  if (!gameName.trim()) return i18n.t("common.unnamedPlayer");
  return tagLine ? `${gameName}#${tagLine}` : gameName;
}
