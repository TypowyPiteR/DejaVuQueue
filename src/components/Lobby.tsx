// Ekran lobby: osoby, które są teraz w lobby klienta League — karty w tej samej lewej kolumnie, w
// której ekran gry pokazuje sojuszników (dymek historii otwiera się w prawo w wolną połowę okna,
// a przy przejściu do kart meczu nic się nie przesuwa); w kolejce karty są rozmyte, a na środku
// jest „Czekam w kolejce”.

import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import type { LobbyPlayer, LobbyView, NowPlayer } from "../types";
import { PlayerCard } from "./PlayerCard";
import { Mark } from "./ui/Mark";

// Dymek ostatnich kart w kolumnie otwiera się do góry, żeby nie wychodzić poza okno.
function tipFor(index: number, count: number) {
  if (index >= count - 2) return "up-right" as const;
  return "right" as const;
}

/** Karta lobby to karta sojusznika z ekranu gry — bez postaci (ikona przywoływacza w jej miejsce). */
function asPlayer(member: LobbyPlayer): NowPlayer {
  return {
    puuid: member.puuid,
    gameName: member.gameName,
    tagLine: member.tagLine,
    championId: 0,
    isAlly: true,
    summary: member.summary,
    lastMatch: member.lastMatch,
    latestNote: member.latestNote,
    recentMatches: member.recentMatches,
  };
}

export function Lobby({ view, searching }: { view: LobbyView; searching: boolean }) {
  const { t } = useTranslation();
  return (
    <div className="lobby" data-searching={searching ? "true" : "false"}>
      {/* Siatka ekranu gry z samą lewą kolumną: tu, gdzie staną karty sojuszników. */}
      <div
        className="cols"
        style={{ "--cards": Math.max(view.members.length, 1) } as CSSProperties}
      >
        <div className="col with">
          <div className="coltitle lobby-title">
            {view.queueName && <span className="lobby-queue">{view.queueName}</span>}
            {/* Bez pojemności od klienta sam „3/0” nic nie mówi. */}
            {view.capacity > 0 && (
              <span className="lobby-count">
                {view.members.length}/{view.capacity}
              </span>
            )}
          </div>
          {view.members.map((member, index) => (
            <PlayerCard
              key={member.puuid}
              player={asPlayer(member)}
              isMe={member.isMe}
              iconId={member.iconId}
              initial={member.gameName.charAt(0).toUpperCase() || "?"}
              tip={tipFor(index, view.members.length)}
            />
          ))}
        </div>
      </div>
      {searching && (
        <div className="lobby-veil" role="status">
          <Mark className="status-mark" />
          <div className="status-caption">{t("now.status.queued")}</div>
        </div>
      )}
    </div>
  );
}
