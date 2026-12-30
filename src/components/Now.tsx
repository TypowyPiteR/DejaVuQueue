// Ekran „Teraz”: dwie kolumny — „Sojusznicy” i „Przeciwnicy”; w spoczynku ekran stanu.

import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import type { LobbyView, NowPlayer, NowView, Outside, Problem } from "../types";
import { Lobby } from "./Lobby";
import { PlayerCard } from "./PlayerCard";
import { IconAlert } from "./ui/Icons";
import { Mark } from "./ui/Mark";

type Idle = "waiting" | "queued" | "off" | "unreachable" | "failure" | `outside-${Outside}`;

const CAPTION: Record<Idle, string> = {
  waiting: "now.status.waiting",
  queued: "now.status.queued",
  off: "now.status.off",
  unreachable: "now.status.unreachable",
  failure: "now.status.failure",
  "outside-training": "now.status.outsideTraining",
  "outside-alone": "now.status.outsideAlone",
  "outside-tft": "now.status.outsideTft",
};

/** Klient szuka gry albo czeka na zaakceptowanie znalezionego meczu. */
function inQueue(phase: string | null | undefined): boolean {
  return phase === "Matchmaking" || phase === "ReadyCheck";
}

/** Który ekran stanu pokazać i co mówi: błąd działania, klient niedostępny, klient wyłączony,
 *  mecz poza zakresem, kolejka, czekanie. Jedno miejsce decyduje o priorytecie stanów —
 *  `hideLobby` mówi, czy stan klienta albo mecz poza zakresem wygrywa z lobby (błąd działania
 *  nie zasłania lobby). */
function screenState(
  problem: Problem | null,
  clientChecked: boolean,
  clientConnected: boolean,
  phase: string | null | undefined,
  outside: Outside | null | undefined,
): { state: Idle; detail?: string; hideLobby: boolean } {
  // Stany klienta (niedostępny, wyłączony) i mecz poza zakresem wygrywają z lobby.
  const hideLobby =
    Boolean(outside) || (clientChecked && (problem?.kind === "unreachable" || !clientConnected));
  if (problem?.kind === "failure") return { state: "failure", detail: problem.text, hideLobby };
  // Klient jeszcze nie sprawdzony: stan neutralny to czekanie, bez „klienta wyłączonego”
  // i bez „niedostępnego” (inaczej na starcie mignąłby brak klienta).
  if (!clientChecked) return { state: "waiting", hideLobby };
  if (problem?.kind === "unreachable") return { state: "unreachable", detail: problem.text, hideLobby };
  if (!clientConnected) return { state: "off", hideLobby };
  if (outside) return { state: `outside-${outside}`, hideLobby };
  return { state: inQueue(phase) ? "queued" : "waiting", hideLobby };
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
  clientChecked,
  problem,
  phase,
  outside,
  unknown,
  lobby,
  fixedWindow = false,
}: {
  view: NowView | null;
  clientConnected: boolean;
  /** Czy wynik sprawdzenia klienta jest już znany; `false` — stan neutralny na starcie. */
  clientChecked: boolean;
  /** Problem zgłoszony przez rdzeń; decyduje, który ekran stanu pokazać w spoczynku. */
  problem: Problem | null;
  /** Faza klienta wg rdzenia: w kolejce spoczynek mówi o tym zamiast o czekaniu na grę. */
  phase?: string | null;
  /** Mecz poza zakresem u klienta (trening, mecz bez innych graczy, TFT): spoczynek mówi, że go
   *  nie zapisuje. */
  outside?: Outside | null;
  /** Pierwszy stan od rdzenia jeszcze nie przyszedł: żaden ekran stanu nie pasuje, więc nic nie
   *  pokazujemy (inaczej na starcie mignęłoby „Klient League nie jest uruchomiony”). */
  unknown?: boolean;
  /** Lobby klienta wg rdzenia [spec 2026-12-25]: pokazywane w miejscu czekania, gdy klient nie ma
   *  meczu na ekranie — także w fazach przedgry meczu, dopóki nie przyjdą karty. */
  lobby?: LobbyView | null;
  /** Okno o stałym rozmiarze [zgłoszenie 15, pkt 2]: znacznik `data-fixed-window` na korzeniu
   *  ekranu. Tylko w takim oknie karty lobby mają pełną wysokość (karta „Ja” sama w lobby) — okno
   *  swobodne bywa od takiej karty niższe i lobby przewijałoby się. */
  fixedWindow?: boolean;
}) {
  const { t } = useTranslation();
  const cards = (players: NowPlayer[], enemy: boolean) =>
    players.map((player, index) => (
      <PlayerCard key={player.puuid} player={player} tip={tipFor(enemy, index, players.length)} />
    ));
  const allies = view ? [view.me, ...view.allies] : [];
  // Arena [zgłoszenie 12, pkt 8]: klient nie dzieli graczy na drużyny w trakcie meczu — wszyscy
  // w dwóch kolumnach po kolei (użytkownik pierwszy), bez tytułów kolumn. Po meczu „Koniec gry”
  // pokazuje już partnera z pary wśród sojuszników.
  const arena = view?.arena ? [view.me, ...view.allies, ...view.enemies] : [];
  const arenaRows = Math.ceil(arena.length / 2);
  // Lobby [spec 2026-12-25] jest treścią spoczynku: zamiast czekania, z nakładką w kolejce. Rdzeń
  // zostawia je także w fazach przedgry meczu, więc karty meczu zastępują je bez mignięcia
  // czekania. Stan klienta (wyłączony, niedostępny) i mecz poza zakresem wygrywają z lobby;
  // błąd działania nie zasłania go [zgłoszenie 12, pkt 6] — zostaje znacznikiem w linii tytułowej.
  const info = screenState(problem, clientChecked, clientConnected, phase, outside);
  const shownLobby = !view && !unknown && !info.hideLobby && lobby ? lobby : null;
  const failure = problem?.kind === "failure" ? problem : null;

  return (
    <div className="app now" data-fixed-window={fixedWindow ? "true" : "false"}>
      {view && view.arena && (
        <div
          className="cols arena"
          style={{ "--cards": arenaRows } as CSSProperties}
        >
          {arena.map((player, index) => (
            <PlayerCard
              key={player.puuid}
              player={player}
              isMe={index === 0}
              tip={tipFor(index % 2 === 1, Math.floor(index / 2), arenaRows)}
            />
          ))}
        </div>
      )}
      {view && !view.arena && (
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
      {shownLobby && (
        <Lobby view={shownLobby} searching={inQueue(phase)} problem={failure} />
      )}
      {!view && !unknown && !shownLobby && <Status state={info.state} detail={info.detail} />}
    </div>
  );
}
