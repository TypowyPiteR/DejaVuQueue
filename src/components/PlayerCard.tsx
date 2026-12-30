// Karta gracza na ekranie „Teraz”: portret i nick, notatka, dwie grupy pól z historią („Ogółem”,
// „Ostatni mecz”). W układzie szerokim (ekran gry) grupy to rzędy z ikoną i czterema polami obok
// siebie; w układzie wysokim (`layout="tall"`, rząd kart lobby) każda grupa ma widoczną etykietę, a
// jej pola stoją w jednej kolumnie. Dymek wspólnych meczów należy wtedy do rzędu kart.

import { useTranslation } from "react-i18next";
import { formatEncounter, formatKda, formatMatches } from "../lib/format";
import { isFirstMeeting, playerName } from "../lib/players";
import type { NowPlayer } from "../types";
import { Popover } from "./Popover";
import { Chip, relationChip, resultChip } from "./ui/Chip";
import { IconChart, IconClock } from "./ui/Icons";
import { Kda } from "./ui/Kda";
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
      {!isMe && player.latestNote && <span className="note">{t("common.savedNote", { text: player.latestNote })}</span>}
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
  const groups = [
    {
      tip: t("common.tip.total"),
      label: t("common.groupTotal"),
      icon: <IconChart />,
      cells: (
        <>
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
        </>
      ),
    },
    {
      tip: t("common.tip.lastGame"),
      label: t("common.groupLast"),
      icon: <IconClock />,
      cells: (
        <>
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
              <Kda value={last.statsFetched ? formatKda(last) : null} />
            </div>
          </Cell>
          <Cell tip={t("common.tip.lastChampion")} edge="right">
            <div className="val small">
              <Portrait championId={last.championId} size="mini" />
              <span className="qname">{last.queueName}</span>
            </div>
          </Cell>
        </>
      ),
    },
  ];
  const rows =
    layout === "tall" ? (
      // Wysoka karta: grupa z etykietą nad polami w jednej kolumnie — etykiety pól są w dymkach.
      <div className="rows">
        {groups.map((group) => (
          <div className="tgroup" key={group.label}>
            <div className="tlabel">
              {group.icon}
              <span>{group.label}</span>
            </div>
            <div className="cells">{group.cells}</div>
          </div>
        ))}
      </div>
    ) : (
      <div className="rows">
        {groups.map((group, index) => (
          <div className={`row${index === 1 ? " last" : ""}`} key={group.label}>
            <RowTag tip={group.tip} last={index === 1}>
              {group.icon}
            </RowTag>
            <div className="cells">{group.cells}</div>
          </div>
        ))}
      </div>
    );
  return (
    <div className={cls} {...hover}>
      {head}
      {rows}
      {popover && <Popover player={player} />}
    </div>
  );
}
