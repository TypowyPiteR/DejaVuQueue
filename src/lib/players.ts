// Pomocniki dla graczy na ekranach.

import { fullName } from "./format";
import type { NowPlayer } from "../types";

/** Gracz bez wspólnego meczu ze statystykami — spotkany pierwszy raz. */
export function isFirstMeeting(player: Pick<NowPlayer, "summary">): boolean {
  return player.summary === null;
}

export function splitByRelation(players: NowPlayer[]): { allies: NowPlayer[]; enemies: NowPlayer[] } {
  return {
    allies: players.filter((player) => player.isAlly),
    enemies: players.filter((player) => !player.isAlly),
  };
}

export function playerName(player: { gameName: string; tagLine: string }): string {
  return fullName(player.gameName, player.tagLine);
}
