// Wspólne próbki testów ekranów — jedna kopia zamiast kopiowania między plikami.

import type { MatchLine, PlayerStats, PostgamePlayer, Summary } from "../types";

/** Wspólna historia gracza: 3 mecze, średnie K/D/A 7.3/3.5/9, ostatni mecz gameId 9. */
export const historyFixture: { summary: Summary; lastMatch: MatchLine } = {
  summary: {
    matches: 3,
    allies: 3,
    enemies: 0,
    wins: 2,
    losses: 1,
    avgKda: [7.3, 3.5, 9],
    firstAtMs: 1,
    lastAtMs: 2,
    gamesSinceLast: 0,
    champions: [],
    notesCount: 0,
  },
  lastMatch: {
    gameId: 9,
    createdAtMs: 2,
    gamesSince: 0,
    queueName: "Szybka Gra",
    isAlly: true,
    ownerWin: false,
    championId: 18,
    kills: 7,
    deaths: 9,
    assists: 2,
    statsFetched: true,
    durationS: 1200,
  },
};

/** Pełne statystyki gracza z jednego meczu („Historia” i rozwinięty mecz). */
export const playerStatsFixture: PlayerStats = {
  champLevel: 17,
  kills: 14,
  deaths: 5,
  assists: 9,
  goldEarned: 15_333,
  totalDamageDealtToChampions: 32_366,
  magicDamageDealtToChampions: 2_000,
  physicalDamageDealtToChampions: 26_000,
  trueDamageDealtToChampions: 4_366,
  totalDamageTaken: 20_000,
  damageSelfMitigated: 17_552,
  totalHeal: 4_000,
  timeCCingOthers: 12,
  totalMinionsKilled: 12,
  visionScore: 0,
  wardsPlaced: 0,
  wardsKilled: 0,
  turretKills: 0,
  inhibitorKills: 0,
  doubleKills: 2,
  tripleKills: 0,
  quadraKills: 0,
  pentaKills: 0,
  largestKillingSpree: 5,
  longestTimeSpentLiving: 193,
  firstBloodKill: true,
  firstTowerKill: null,
};

/** Gracz na ekranie „Koniec gry” (i w próbkach App). */
export function postgamePlayer(
  puuid: string,
  isAlly: boolean,
  extra: Partial<PostgamePlayer> = {},
): PostgamePlayer {
  return {
    puuid,
    gameName: `Gracz-${puuid}`,
    tagLine: "EUNE",
    championId: 4,
    isAlly,
    kills: 10,
    deaths: 4,
    assists: 2,
    // Domyślny widok to wygrana użytkownika: znacznik gracza mówi o wyniku jego drużyny.
    win: isAlly,
    matchesAfter: 2,
    note: null,
    olderNotesCount: 0,
    ...extra,
  };
}
