// Karta gracza na ekranie „Teraz”: portret i nick, notatka, dwa rzędy pól z historią. W lobby ma
// układ wysoki (`layout="tall"`): to samo pionowo, a dymek wspólnych meczów należy do rzędu kart.

import { useTranslation } from "react-i18next";
import { formatEncounter, formatKda, formatMatches } from "../lib/format";
import { isFirstMeeting, playerName } from "../lib/players";
import type { NowPlayer } from "../types";
import { Popover } from "./Popover";
import { Chip, relationChip, resultChip } from "./ui/Chip";
import { IconChart, IconClock } from "./ui/Icons";
import { Portrait } from "./ui/Portrait";

type Tip = "right" | "left" | "up-right" | "up-left";

const TIP_CLASS: Record<Tip, string> = {
  right: "",
  left: "tip-left",
  "up-right": "tip-up",
  "up-left": "tip-up tip-left",
};

/** Czy karta ma pola z historią: nie „ja”, nie pierwsze spotkanie i historia wczytana. */
export function hasHistory(player: NowPlayer): boolean {
  return !isFirstMeeting(player) && player.summary !== null && player.lastMatch !== null;
}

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
  iconId,
  initial,
  layout = "wide",
  popover = true,
  onHover,
}: {
  player: NowPlayer;
  isMe?: boolean;
  tip?: Tip;
  /** Ikona przywoływacza z klienta — zamiast portretu postaci (karta w lobby). */
  iconId?: number;
  /** Litera w okręgu portretu, dopóki nie ma ikony przywoływacza. */
  initial?: string;
  /** Układ karty: szeroki (ekran gry) albo wysoki (rząd kart lobby). */
  layout?: "wide" | "tall";
  /** Dymek wspólnych meczów w karcie; w rzędzie kart lobby należy do rzędu. */
  popover?: boolean;
  /** Kursor wchodzi na kartę (jej element) albo ją opuszcza (`null`). */
  onHover?: (card: HTMLDivElement | null) => void;
}) {
  const { t } = useTranslation();
  const cls = `pcard${layout === "tall" ? " tall" : ""}${TIP_CLASS[tip] ? ` ${TIP_CLASS[tip]}` : ""}`;
  const hover = onHover
    ? {
        onMouseEnter: (event: React.MouseEvent<HTMLDivElement>) => onHover(event.currentTarget),
        onMouseLeave: () => onHover(null),
      }
    : {};
  const head = (
    <div className="head">
      <Portrait championId={player.championId} iconId={iconId} initial={initial} />
      <span className="name">{playerName(player)}</span>
      {isMe && <span className="me">{t("common.me")}</span>}
      {!isMe && player.latestNote && <span className="note">📝 „{player.latestNote}”</span>}
    </div>
  );
  const summary = player.summary;
  const last = player.lastMatch;
  // Dwa ostatnie warunki powtarzają `hasHistory`, ale tylko one zawężają typy pól poniżej.
  if (isMe || !hasHistory(player) || summary === null || last === null) {
    return (
      <div className={`${cls} center`} {...hover}>
        {head}
      </div>
    );
  }

  const relation = relationChip(last.isAlly);
  const result = resultChip(last.ownerWin);
  return (
    <div className={cls} {...hover}>
      {head}
      <div className="rows">
        <div className="row">
          <RowTag tip={t("common.tip.total")}>
            <IconChart />
          </RowTag>
          <div className="cells">
            <Cell tip={t("common.tip.matches")} edge="left">
              <div className="val">{formatMatches(summary.matches)}</div>
            </Cell>
            <Cell tip={t("common.tip.relation")}>
              <div className="val duo">
                <span className="b">{summary.allies}</span> / <span className="r">{summary.enemies}</span>
              </div>
            </Cell>
            <Cell tip={t("common.tip.balance")}>
              <div className="val">
                <span className="g">{summary.wins}</span> – <span className="r">{summary.losses}</span>
              </div>
            </Cell>
            {/* Pole pokazuje godzinę albo liczbę gier, więc nie mówi o „czasie, jaki minął”. */}
            <Cell tip={t("common.tip.lastSharedGame")} edge="right">
              <div className="val">
                {summary.lastAtMs === null
                  ? "—"
                  : formatEncounter(summary.lastAtMs, summary.gamesSinceLast ?? 0)}
              </div>
            </Cell>
          </div>
        </div>
        <div className="row last">
          <RowTag tip={t("common.tip.lastGame")} last>
            <IconClock />
          </RowTag>
          <div className="cells">
            <Cell tip={t("common.tip.lastRelation")} edge="left">
              <div className="val small">
                <Chip kind={relation.kind}>{relation.label}</Chip>
              </div>
            </Cell>
            <Cell tip={t("common.tip.lastResult")}>
              <div className="val small">
                <Chip kind={result.kind}>{result.label}</Chip>
              </div>
            </Cell>
            <Cell tip={t("common.tip.lastKda")}>
              <div className="val small kda">
                <span className="tag">K/D/A</span>
                {last.statsFetched ? formatKda(last) : "—"}
              </div>
            </Cell>
            <Cell tip={t("common.tip.lastChampion")} edge="right">
              <div className="val small">
                <Portrait championId={last.championId} size="mini" />
                <span className="qname">{last.queueName}</span>
              </div>
            </Cell>
          </div>
        </div>
      </div>
      {popover && <Popover player={player} />}
    </div>
  );
}
