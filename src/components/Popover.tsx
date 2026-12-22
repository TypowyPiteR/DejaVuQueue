// Dymek po najechaniu na kartę gracza: „Wspólne mecze”, po wierszu na mecz.

import { formatAgo, formatKda } from "../lib/format";
import { playerName } from "../lib/players";
import type { NowPlayer } from "../types";
import { Chip, relationChip, resultChip } from "./ui/Chip";
import { Portrait, type PortraitSource } from "./ui/Portrait";

export function Popover({ player, source }: { player: NowPlayer; source?: PortraitSource }) {
  const relation = (isAlly: boolean) => {
    const chip = relationChip(isAlly);
    return <Chip kind={chip.kind}>{chip.label}</Chip>;
  };
  const result = (ownerWin: boolean) => {
    const chip = resultChip(ownerWin);
    return <Chip kind={chip.kind}>{chip.label}</Chip>;
  };

  return (
    <div className="tip" aria-hidden="true">
      <div className="tip-h">
        {playerName(player)} <span>Wspólne mecze</span>
      </div>
      {player.latestNote && <div className="tip-note">📝 „{player.latestNote}”</div>}
      {player.recentMatches.length > 0 && (
        <div className="m">
          {player.recentMatches.map((match) => (
            <div className="m-row" key={match.gameId}>
              <span className="m-when">{formatAgo(match.createdAtMs)}</span>
              {relation(match.isAlly)}
              {result(match.ownerWin)}
              <span className="m-kda">
                <span className="tag">K/D/A</span>
                {match.statsFetched ? formatKda(match) : "—"}
              </span>
              <span className="m-champ">
                <Portrait championId={match.championId} size="mini" source={source} />
                {match.queueName}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
