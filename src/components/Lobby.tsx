// Ekran lobby: osoby, które są teraz w lobby klienta League, jedna kolumna kart; w kolejce karty
// są rozmyte, a na środku jest „Czekam w kolejce”.

import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import type { LobbyPlayer, LobbyView, NowPlayer } from "../types";
import { PlayerCard } from "./PlayerCard";
import { Mark } from "./ui/Mark";

// Karty w jednej kolumnie otwierają dymek w prawo; ostatnie dwie — do góry, żeby nie wychodzić
// poza okno.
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
      <div
        className="lobby-cards"
        style={{ "--cards": Math.max(view.members.length, 1) } as CSSProperties}
      >
        <div className="lobby-title">
          {view.queueName && <span className="lobby-queue">{view.queueName}</span>}
          <span className="lobby-count">
            {view.members.length}/{view.capacity}
          </span>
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
      {searching && (
        <div className="lobby-veil" role="status">
          <Mark className="status-mark" />
          <div className="status-caption">{t("now.status.queued")}</div>
        </div>
      )}
    </div>
  );
}
