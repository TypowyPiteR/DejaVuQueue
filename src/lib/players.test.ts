import { describe, expect, it } from "vitest";
import type { MatchLine, NowPlayer, Summary } from "../types";
import { isFirstMeeting, playerName, splitByRelation } from "./players";

const line: MatchLine = {
  gameId: 1,
  createdAtMs: 1_000,
  gamesSince: 0,
  queueName: "ARAM: Chaos",
  isAlly: true,
  ownerWin: true,
  championId: 4,
  kills: 10,
  deaths: 4,
  assists: 2,
  statsFetched: true,
  durationS: 1200,
};

const summary: Summary = {
  matches: 1,
  allies: 1,
  enemies: 0,
  wins: 1,
  losses: 0,
  avgKda: [10, 4, 2],
  firstAtMs: 1_000,
  lastAtMs: 1_000,
  gamesSinceLast: 0,
  champions: [{ championId: 4, count: 1 }],
  notesCount: 0,
};

function player(puuid: string, isAlly: boolean, withHistory: boolean): NowPlayer {
  return {
    puuid,
    gameName: `Gracz-${puuid}`,
    tagLine: "EUNE",
    championId: 4,
    isAlly,
    summary: withHistory ? summary : null,
    lastMatch: withHistory ? line : null,
    latestNote: null,
    recentMatches: withHistory ? [line] : [],
  };
}

describe("splitByRelation", () => {
  it("grupuje graczy na sojuszników i przeciwników według isAlly", () => {
    const groups = splitByRelation([player("a", true, true), player("e", false, true), player("a2", true, false)]);

    expect(groups.allies.map((player) => player.puuid)).toEqual(["a", "a2"]);
    expect(groups.enemies.map((player) => player.puuid)).toEqual(["e"]);
  });
});

describe("isFirstMeeting", () => {
  it("oznacza gracza bez historii jako spotkanego pierwszy raz", () => {
    expect(isFirstMeeting(player("nowy", true, false))).toBe(true);
    expect(isFirstMeeting(player("stary", true, true))).toBe(false);
  });
});

describe("playerName", () => {
  it("składa nazwę z tagiem, a bez tagu samej nazwy", () => {
    expect(playerName(player("a", true, true))).toBe("Gracz-a#EUNE");
    expect(playerName({ ...player("a", true, true), tagLine: "" })).toBe("Gracz-a");
  });
});
