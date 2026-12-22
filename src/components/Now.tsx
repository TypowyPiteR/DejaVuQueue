// Ekran „Teraz”: dwie kolumny — „Sojusznicy” i „Przeciwnicy”; w spoczynku jedna linijka.

import type { NowPlayer, NowView } from "../types";
import { PlayerCard } from "./PlayerCard";
import type { PortraitSource } from "./ui/Portrait";

// Dymek ostatnich kart w kolumnie otwiera się do góry, żeby nie wychodzić poza okno;
// karty prawej kolumny otwierają dymek w lewo.
function tipFor(enemy: boolean, index: number, count: number) {
  if (index >= count - 2) return enemy ? "up-left" : "up-right";
  return enemy ? "left" : "right";
}

export function Now({
  view,
  clientConnected,
  source,
}: {
  view: NowView | null;
  clientConnected: boolean;
  source?: PortraitSource;
}) {
  const cards = (players: NowPlayer[], enemy: boolean) =>
    players.map((player, index) => (
      <PlayerCard key={player.puuid} player={player} tip={tipFor(enemy, index, players.length)} source={source} />
    ));
  const allies = view ? [view.me, ...view.allies] : [];

  return (
    <div className="app now">
      <div className="cols">
        <div className="col with">
          <div className="coltitle">Sojusznicy</div>
          {view && <PlayerCard player={view.me} isMe tip={tipFor(false, 0, allies.length)} source={source} />}
          {view && cards(view.allies, false)}
        </div>
        <div className="col vs">
          <div className="coltitle">Przeciwnicy</div>
          {view && cards(view.enemies, true)}
        </div>
      </div>
      {!view && (
        <p className="idleline">{clientConnected ? "Czekam na rozpoczęcie gry" : "Klient League nie jest uruchomiony"}</p>
      )}
    </div>
  );
}
