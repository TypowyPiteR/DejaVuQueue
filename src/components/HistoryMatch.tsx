// Wiersz wspólnego meczu w „Historii”: nagłówek rozwijany, szczegóły meczu i pole notatki.

import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { formatDuration, formatEncounter, formatKda, formatWhen } from "../lib/format";
import type { MatchLine, PlayerMatch } from "../types";
import { MatchDetail } from "./MatchDetail";
import { Chip, relationChip, resultChip } from "./ui/Chip";
import { IconChevron } from "./ui/Icons";
import { Kda } from "./ui/Kda";
import { Portrait } from "./ui/Portrait";

function whenText(line: MatchLine, currentGameId?: number | null): string {
  // Trwająca gra ma godzinę, nie „poprzedni mecz” [zgłoszenie 21].
  return line.gameId === currentGameId
    ? formatWhen(line.createdAtMs)
    : formatEncounter(line.createdAtMs, line.gamesSince);
}

export function HistoryMatch({
  match,
  puuid,
  currentGameId,
  isOpen,
  onToggle,
  children,
}: {
  match: PlayerMatch;
  puuid: string;
  currentGameId?: number | null;
  isOpen: boolean;
  onToggle: () => void;
  /** Pole notatki pod rozwinięciem. */
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const { line } = match;
  const relation = relationChip(line.isAlly);
  const result = line.statsFetched ? resultChip(line.ownerWin) : null;
  // Tryb z czasem meczu w jednym tekście: „ARAM: Chaos (20:00)”; szkielet nie ma czasu.
  const queue =
    line.durationS === null ? line.queueName : `${line.queueName} (${formatDuration(line.durationS)})`;
  const kda = line.statsFetched ? formatKda(line) : null;

  return (
    <div className={isOpen ? "match open" : "match"} data-testid={`match-${line.gameId}`}>
      {/* Każdy wiersz się rozwija [zgłoszenie 5, pkt 9]; mecz bez statystyk ma w miejscu
          szczegółów jedną krótką informację. */}
      <button type="button" className="m-row" aria-expanded={isOpen} onClick={onToggle}>
        <span className="chev" aria-hidden="true">
          <IconChevron />
        </span>
        <span className="m-when">{whenText(line, currentGameId)}</span>
        <span className="m-queue" title={queue}>
          {queue}
        </span>
        <span className="m-rel">
          <Chip kind={relation.kind}>{relation.label}</Chip>
        </span>
        <span className="m-res">
          {result ? <Chip kind={result.kind}>{result.label}</Chip> : <span className="m-none">—</span>}
        </span>
        <span className="m-kda">
          <Kda value={kda} tag={false} />
        </span>
        <Portrait championId={line.championId} size="mini" />
      </button>
      {isOpen &&
        (line.statsFetched ? (
          <MatchDetail gameId={line.gameId} puuid={puuid} />
        ) : (
          <div className="mx">
            <span className="mx-t">{t("history.statsPending")}</span>
          </div>
        ))}
      {children}
    </div>
  );
}
