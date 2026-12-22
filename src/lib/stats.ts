// Obliczenia statystyk wyświetlane w „Historia”.

export { formatDuration } from "./format";

type Kda = { kills: number | null; deaths: number | null; assists: number | null };

/** Liczba z jednym miejscem po przecinku: „9,0”. */
export function decimal(value: number): string {
  return value.toFixed(1).replace(".", ",");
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
