// Ekran lobby: osoby, które są teraz w lobby klienta League — rząd wysokich kart na całej szerokości
// okna, użytkownik pierwszy [zgłoszenie 12, pkt 4]; w kolejce karty są rozmyte, a na środku jest
// „Czekam w kolejce”. Błąd działania (np. nieudany zapis) nie zasłania lobby [zgłoszenie 12, pkt 6]
// — zostaje znacznikiem w linii tytułowej, z komunikatem w dymku. Dymek wspólnych meczów jest jeden na
// rząd i otwiera się pod nim, poziomo przycięty do karty (600 px nie mieści się z boku żadnej karty),
// a gdyby wychodził dołem poza okno — wyżej, nad dolną krawędzią.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { LobbyPlayer, LobbyView, NowPlayer, Problem } from "../types";
import { PlayerCard, hasHistory } from "./PlayerCard";
import { Popover } from "./Popover";
import { IconAlert } from "./ui/Icons";
import { Mark } from "./ui/Mark";

/** Szerokość dymka ze wspólnymi meczami — jak na ekranie gry (`.now .tip`). */
const TIP_WIDTH = 600;
/** Odstęp dymka od dolnej krawędzi okna. */
const TIP_GAP = 8;

/** Górna krawędź dymka rzędu: na kartach, od góry najechanej karty (pod rzędem nie ma pustego
 *  miejsca), a gdyby dołem wychodził poza okno — wyżej, nad dolną krawędzią. */
export function tipTop(cardTop: number, tipHeight: number, viewHeight: number): number {
  return Math.max(0, Math.min(cardTop, viewHeight - tipHeight - TIP_GAP));
}

/** Karta lobby to karta gracza z ekranu gry — bez postaci (ikona przywoływacza w jej miejsce). */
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

export function Lobby({
  view,
  searching,
  problem = null,
}: {
  view: LobbyView;
  searching: boolean;
  /** Nieudana operacja zgłoszona przez rdzeń: znacznik w linii tytułowej, nie ekran błędu. */
  problem?: Problem | null;
}) {
  const { t } = useTranslation();
  const row = useRef<HTMLDivElement>(null);
  const tipElement = useRef<HTMLDivElement>(null);
  // Dymek rzędu: osoba, której dotyczy, i jego miejsce — na kartach, poziomo przycięty do karty.
  const [tip, setTip] = useState<{ player: NowPlayer; left: number; cardTop: number } | null>(null);
  // Wysokość dymka bywa znana dopiero po dociążeniu jego treści (pierwszy układ bywa niższy):
  // pozycja jest poprawiana przy pierwszym układzie i przy każdej zmianie rozmiaru dymka.
  useLayoutEffect(() => {
    const element = tipElement.current;
    if (!element || !tip) return;
    const place = () => {
      // `cardTop` jest liczony od rzędu, więc i wysokość okna liczymy od górnej krawędzi rzędu
      // — inaczej drugi rząd lobby wychodził dołem poza okno [recenzja pełna].
      const rowTop = row.current?.getBoundingClientRect().top ?? 0;
      element.style.top = `${tipTop(tip.cardTop, element.offsetHeight, window.innerHeight - rowTop)}px`;
    };
    place();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(place);
    observer.observe(element);
    return () => observer.disconnect();
  }, [tip]);

  // Dymek znika, gdy zmieni się lobby albo ekran wejdzie w kolejkę: karta mogła zostać
  // odmontowana bez mouseleave i dymek wracałby bez najechania [recenzja pełna].
  useEffect(() => {
    setTip(null);
  }, [view, searching]);

  const showTip = (player: NowPlayer) => (card: HTMLDivElement | null) => {
    const host = row.current;
    if (!card || !host) {
      setTip(null);
      return;
    }
    const width = Math.min(TIP_WIDTH, host.clientWidth);
    setTip({
      player,
      left: Math.max(0, Math.min(card.offsetLeft, host.clientWidth - width)),
      cardTop: card.offsetTop,
    });
  };

  return (
    <div className="lobby" data-searching={searching ? "true" : "false"}>
      <div className="lobby-row" data-count={view.members.length} ref={row}>
        <div className="coltitle lobby-title">
          {view.queueName && <span className="lobby-queue">{view.queueName}</span>}
          {/* Bez pojemności od klienta sam „3/0” nic nie mówi. */}
          {view.capacity > 0 && (
            <span className="lobby-count">
              {view.members.length}/{view.capacity}
            </span>
          )}
          {problem && (
            <span
              className="lobby-alert"
              role="alert"
              aria-label={`${t("now.status.failure")}: ${problem.text}`}
              data-tip={`${t("now.status.failure")}: ${problem.text}`}
            >
              <IconAlert />
            </span>
          )}
        </div>
        {view.members.map((member) => {
          const player = asPlayer(member);
          return (
            <PlayerCard
              key={member.puuid}
              layout="tall"
              popover={false}
              player={player}
              isMe={member.isMe}
              iconId={member.iconId}
              initial={(member.gameName ?? "").charAt(0).toUpperCase() || "?"}
              onHover={hasHistory(player) ? showTip(player) : undefined}
            />
          );
        })}
        {/* W kolejce karty są rozmyte i nie przyjmują kursora — dymek nie zostaje nad nakładką. */}
        {tip && !searching && (
          <Popover
            ref={tipElement}
            className="lobby-tip"
            style={{ left: tip.left }}
            player={tip.player}
          />
        )}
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
