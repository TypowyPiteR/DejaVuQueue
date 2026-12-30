// Pomocniki dla graczy na ekranach.

import { fullName } from "./format";
import type { NowPlayer } from "../types";

/** Gracz bez wspólnego meczu ze statystykami — spotkany pierwszy raz. */
export function isFirstMeeting(player: Pick<NowPlayer, "summary">): boolean {
  return player.summary === null;
}

export function playerName(player: { gameName: string; tagLine: string }): string {
  return fullName(player.gameName, player.tagLine);
}
