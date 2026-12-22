// Karta gracza na ekranie „Teraz”: portret i nick, notatka, dwa rzędy pól z historią.

import { formatAgo, formatKda, formatMatches } from "../lib/format";
import { isFirstMeeting, playerName } from "../lib/players";
import type { NowPlayer } from "../types";
import { Popover } from "./Popover";
import { Chip, relationChip, resultChip } from "./ui/Chip";
import { IconChart, IconClock } from "./ui/Icons";
import { Portrait, type PortraitSource } from "./ui/Portrait";

type Tip = "right" | "left" | "up-right" | "up-left";

const TIP_CLASS: Record<Tip, string> = {
  right: "",
  left: "tip-left",
  "up-right": "tip-up",
  "up-left": "tip-up tip-left",
};

function RowTag({ tip, last, children }: { tip: string; last?: boolean; children: React.ReactNode }) {
  return (
    <div className={`rowtag${last ? " last" : ""}`} data-tip={tip}>
      {children}
    </div>
  );
}

function Cell({
  tip,
  edge,
  children,
}: {
  tip: string;
  edge?: "left" | "right";
  children: React.ReactNode;
}) {
  const cls = edge === "left" ? "cell el" : edge === "right" ? "cell er" : "cell";
  return (
    <div className={cls} data-tip={tip}>
      {children}
    </div>
  );
}

export function PlayerCard({
  player,
  isMe = false,
  tip = "right",
  source,
}: {
  player: NowPlayer;
  isMe?: boolean;
  tip?: Tip;
  source?: PortraitSource;
}) {
  const head = (
    <div className="head">
      <Portrait championId={player.championId} source={source} />
      <span className="name">{playerName(player)}</span>
      {isMe && <span className="me">Ty</span>}
      {!isMe && player.latestNote && <span className="note">📝 „{player.latestNote}”</span>}
    </div>
  );
  const summary = player.summary;
  const last = player.lastMatch;
  if (isMe || isFirstMeeting(player) || !summary || !last) {
    return <div className={`pcard center ${TIP_CLASS[tip]}`}>{head}</div>;
  }

  const relation = relationChip(last.isAlly);
  const result = resultChip(last.ownerWin);
  return (
    <div className={`pcard ${TIP_CLASS[tip]}`}>
      {head}
      <div className="rows">
        <div className="row">
          <RowTag tip="Ogółem">
            <IconChart />
          </RowTag>
          <div className="cells">
            <Cell tip="Liczba wspólnych meczów" edge="left">
              <div className="val">{formatMatches(summary.matches)}</div>
            </Cell>
            <Cell tip="Mecze jako sojusznik / przeciwnik">
              <div className="val duo">
                <span className="b">{summary.allies}</span> / <span className="r">{summary.enemies}</span>
              </div>
            </Cell>
            <Cell tip="Twój bilans zwycięstw i porażek">
              <div className="val">
                <span className="g">{summary.wins}</span> – <span className="r">{summary.losses}</span>
              </div>
            </Cell>
            <Cell tip="Czas od ostatniego meczu" edge="right">
              <div className="val">{summary.lastAtMs === null ? "—" : formatAgo(summary.lastAtMs)}</div>
            </Cell>
          </div>
        </div>
        <div className="row last">
          <RowTag tip="Ostatni mecz" last>
            <IconClock />
          </RowTag>
          <div className="cells">
            <Cell tip="Relacja w ostatnim meczu" edge="left">
              <div className="val small">
                <Chip kind={relation.kind}>{relation.label}</Chip>
              </div>
            </Cell>
            <Cell tip="Twój wynik w ostatnim meczu">
              <div className="val small">
                <Chip kind={result.kind}>{result.label}</Chip>
              </div>
            </Cell>
            <Cell tip="Statystyki gracza w ostatnim meczu">
              <div className="val small kda">
                <span className="tag">K/D/A</span>
                {last.statsFetched ? formatKda(last) : "—"}
              </div>
            </Cell>
            <Cell tip="Postać i tryb w ostatnim meczu" edge="right">
              <div className="val small">
                <Portrait championId={last.championId} size="mini" source={source} />
                {last.queueName}
              </div>
            </Cell>
          </div>
        </div>
      </div>
      <Popover player={player} source={source} />
    </div>
  );
}
