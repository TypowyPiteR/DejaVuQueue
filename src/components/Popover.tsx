// Dymek po najechaniu na kartę gracza: wspólne mecze, po wierszu na mecz. W karcie otwiera się
// z jej boku; rząd kart lobby stawia go pod rzędem (`className`, `style`).

import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { formatEncounter, formatKda } from "../lib/format";
import { playerName } from "../lib/players";
import type { NowPlayer } from "../types";
import { Chip, relationChip, resultChip } from "./ui/Chip";
import { Kda } from "./ui/Kda";
import { Portrait } from "./ui/Portrait";

export function Popover({
  player,
  className,
  style,
  ref,
}: {
  player: NowPlayer;
  className?: string;
  style?: CSSProperties;
  /** Element dymka — rząd kart lobby mierzy jego wysokość, by zmieścić go w oknie. */
  ref?: React.Ref<HTMLDivElement>;
}) {
  const { t } = useTranslation();
  const relation = (isAlly: boolean) => {
    const chip = relationChip(isAlly);
    return <Chip kind={chip.kind}>{chip.label}</Chip>;
  };
  const result = (ownerWin: boolean) => {
    const chip = resultChip(ownerWin);
    return <Chip kind={chip.kind}>{chip.label}</Chip>;
  };

  return (
    <div
      ref={ref}
      className={className ? `tip ${className}` : "tip"}
      style={style}
      aria-hidden="true"
    >
      <div className="tip-h">
        {playerName(player)} <span>{t("common.sharedGames")}</span>
      </div>
      {player.latestNote && <div className="tip-note">{t("common.savedNote", { text: player.latestNote })}</div>}
      {player.recentMatches.length > 0 && (
        <div className="m">
          {player.recentMatches.map((match) => (
            <div className="m-row" key={match.gameId}>
              <span className="m-when">{formatEncounter(match.createdAtMs, match.gamesSince)}</span>
              {relation(match.isAlly)}
              {result(match.ownerWin)}
              <span className="m-kda">
                <Kda value={match.statsFetched ? formatKda(match) : null} />
              </span>
              <span className="m-champ">
                <Portrait championId={match.championId} size="mini" />
                <span className="qname">{match.queueName}</span>
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
