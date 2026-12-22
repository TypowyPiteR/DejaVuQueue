// Obliczenia statystyk wyświetlane w „Historia”.

import i18n from "../i18n";

export { formatDuration } from "./format";

type Kda = { kills: number | null; deaths: number | null; assists: number | null };

/** Liczba z jednym miejscem po przecinku w bieżącym języku: „9,0”, po angielsku „9.0”. */
export function decimal(value: number): string {
  return new Intl.NumberFormat(i18n.language === "en" ? "en-US" : "pl-PL", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  }).format(value);
}

/** Średnie K/D/A z jednym miejscem po przecinku („9,0”); `null` bez meczów ze statystykami. */
export function averageKda(lines: Kda[]): [string, string, string] | null {
  const withStats = lines.filter(
    (line): line is { kills: number; deaths: number; assists: number } =>
      line.kills !== null && line.deaths !== null && line.assists !== null,
  );
  if (withStats.length === 0) return null;
  const mean = (pick: (line: Kda) => number | null) =>
    withStats.reduce((sum, line) => sum + (pick(line) ?? 0), 0) / withStats.length;
  return [
    decimal(mean((line) => line.kills)),
    decimal(mean((line) => line.deaths)),
    decimal(mean((line) => line.assists)),
  ];
}
