// Ekran „Teraz”: dwie kolumny — „Sojusznicy” i „Przeciwnicy”; w spoczynku ekran stanu.

import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import type { NowPlayer, NowView, Problem } from "../types";
import { PlayerCard } from "./PlayerCard";
import { IconAlert } from "./ui/Icons";
import { Mark } from "./ui/Mark";

type Idle = "waiting" | "queued" | "off" | "unreachable" | "failure";

type StatusKey = "now.status.waiting" | "now.status.queued" | "now.status.off" | "now.status.unreachable" | "now.status.failure";

const CAPTION: Record<Idle, StatusKey> = {
  waiting: "now.status.waiting",
  queued: "now.status.queued",
  off: "now.status.off",
  unreachable: "now.status.unreachable",
  failure: "now.status.failure",
};

/** Klient szuka gry albo czeka na zaakceptowanie znalezionego meczu. */
function inQueue(phase: string | null | undefined): boolean {
  return phase === "Matchmaking" || phase === "ReadyCheck";
}

/** Który ekran stanu pokazać: błąd działania, klient niedostępny, klient wyłączony, kolejka, czekanie. */
function idleState(problem: Problem | null, clientConnected: boolean, phase: string | null | undefined): Idle {
  if (problem?.kind === "failure") return "failure";
  if (problem?.kind === "unreachable") return "unreachable";
  if (!clientConnected) return "off";
  return inQueue(phase) ? "queued" : "waiting";
}

/** Ekran stanu: ikona, duży napis i — przy problemie — jego komunikat. */
function Status({ state, detail }: { state: Idle; detail?: string }) {
  const { t } = useTranslation();
  return (
    <div className={`status ${state}`} role="status">
      {state === "failure" ? (
        <IconAlert className="status-icon" />
      ) : (
        // Przekreślenie — stan „nieczynny”: klient nie działa; w kolejce i na czekaniu klient działa.
        <Mark className="status-mark" strike={state === "off" || state === "unreachable"} />
      )}
      <div className="status-caption">{t(CAPTION[state])}</div>
      {detail && <div className="status-detail">{detail}</div>}
    </div>
  );
}

// Dymek ostatnich kart w kolumnie otwiera się do góry, żeby nie wychodzić poza okno;
// karty prawej kolumny otwierają dymek w lewo.
function tipFor(enemy: boolean, index: number, count: number) {
  if (index >= count - 2) return enemy ? "up-left" : "up-right";
  return enemy ? "left" : "right";
}

export function Now({
  view,
  clientConnected,
  problem,
  phase,
}: {
  view: NowView | null;
  clientConnected: boolean;
  /** Problem zgłoszony przez rdzeń; decyduje, który ekran stanu pokazać w spoczynku. */
  problem: Problem | null;
  /** Faza klienta wg rdzenia: w kolejce spoczynek mówi o tym zamiast o czekaniu na grę. */
  phase?: string | null;
}) {
  const { t } = useTranslation();
  const cards = (players: NowPlayer[], enemy: boolean) =>
    players.map((player, index) => (
      <PlayerCard key={player.puuid} player={player} tip={tipFor(enemy, index, players.length)} />
    ));
  const allies = view ? [view.me, ...view.allies] : [];

  return (
    <div className="app now">
      {view && (
        <div
          className="cols"
          style={{ "--cards": Math.max(allies.length, view.enemies.length) } as CSSProperties}
        >
          <div className="col with">
            <div className="coltitle">{t("common.allies")}</div>
            <PlayerCard player={view.me} isMe tip={tipFor(false, 0, allies.length)} />
            {cards(view.allies, false)}
          </div>
          <div className="col vs">
            <div className="coltitle">{t("common.enemies")}</div>
            {cards(view.enemies, true)}
          </div>
        </div>
      )}
      {!view && (
        <Status
          state={idleState(problem, clientConnected, phase)}
          detail={problem?.kind === "failure" || problem?.kind === "unreachable" ? problem.text : undefined}
        />
      )}
    </div>
  );
}
