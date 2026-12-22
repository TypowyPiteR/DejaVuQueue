// Rozwinięty mecz w „Historia”: wyposażenie (3 | przedmiot dodatkowy / 3), zaklęcia, runy
// i trzy grupy pól z liczbą nad podpisem — wszystkie dane tego gracza z tego meczu.

import { useEffect, useState } from "react";
import { api } from "../api";
import { formatDuration, formatNumber } from "../lib/format";
import { perkName, spellName } from "../lib/game";
import { goldPerMinute, goldShare, killParticipation } from "../lib/stats";
import { useGameNames } from "../lib/useGame";
import type { MatchPlayerDetail } from "../types";
import { ItemIcon, SpellIcon } from "./ItemIcon";

function Tile({ value, label }: { value: string; label: string }) {
  return (
    <div className="mt">
      <div className="v">{value}</div>
      <div className="l">{label}</div>
    </div>
  );
}

const seconds = (total: number) => `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
const percent = (value: number | null) => (value === null ? "—" : `${value}%`);
const yesNo = (value: boolean | null) => (value === null ? "—" : value ? "Tak" : "Nie");

export function MatchDetail({ gameId, puuid }: { gameId: number; puuid: string }) {
  const [detail, setDetail] = useState<MatchPlayerDetail | null | undefined>(undefined);
  useGameNames();

  useEffect(() => {
    let alive = true;
    setDetail(undefined);
    api
      .matchPlayerDetail(gameId, puuid)
      .then((loaded) => {
        if (alive) setDetail(loaded);
      })
      .catch(() => {
        if (alive) setDetail(null);
      });
    return () => {
      alive = false;
    };
  }, [gameId, puuid]);

  if (detail === undefined) {
    return (
      <div className="mx">
        <span className="mx-t">Wczytywanie szczegółów…</span>
      </div>
    );
  }
  if (detail === null) return null;

  const s = detail.stats;
  // Wyposażenie jak w grze: trzy przedmioty | przedmiot dodatkowy, pod spodem trzy przedmioty.
  const equipment = [
    detail.items[0],
    detail.items[1],
    detail.items[2],
    { trinket: true, id: detail.items[6] },
    detail.items[3],
    detail.items[4],
    detail.items[5],
  ];
  const runes =
    detail.perks === null
      ? null
      : detail.perks.map((perk) => perkName(perk) ?? `Runa ${perk}`).join(" · ");

  return (
    <div className="mx">
      <div className="mx-eq">
        <div className="mx-t">Wyposażenie</div>
        <div className="items">
          {equipment.map((slot, index) =>
            typeof slot === "number" || slot === null ? (
              <ItemIcon key={index} id={slot} />
            ) : (
              <ItemIcon key={index} id={slot.id} trinket />
            ),
          )}
        </div>
        <div className="mx-t">Zaklęcia</div>
        <div className="spells">
          {detail.spells.map((id, index) => (
            <SpellIcon key={index} id={id} name={id === null ? null : spellName(id)} />
          ))}
        </div>
        <div className="runes">{runes === null ? "Runy: ten tryb ich nie używa" : `Runy: ${runes}`}</div>
      </div>
      <div className="mx-stats">
        <div className="mx-t">Walka</div>
        <div className="mts">
          <Tile
            value={percent(killParticipation(s.kills, s.assists, detail.teamKills))}
            label="Udział w zabójstwach"
          />
          <Tile value={formatNumber(s.largestKillingSpree)} label="Najdłuższa seria" />
          <Tile value={formatNumber(s.doubleKills)} label="Podwójne zabójstwa" />
          <Tile value={yesNo(s.firstBloodKill)} label="Pierwsza krew" />
          <Tile value={formatNumber(s.champLevel)} label="Poziom postaci" />
          <Tile value={seconds(s.longestTimeSpentLiving)} label="Najdłuższe życie" />
        </div>
        <div className="mx-t">Obrażenia</div>
        <div className="mts">
          <Tile value={formatNumber(s.totalDamageDealtToChampions)} label="Zadane bohaterom" />
          <Tile value={formatNumber(s.magicDamageDealtToChampions)} label="Magiczne" />
          <Tile value={formatNumber(s.physicalDamageDealtToChampions)} label="Fizyczne" />
          <Tile value={formatNumber(s.trueDamageDealtToChampions)} label="Prawdziwe" />
          <Tile value={formatNumber(s.totalDamageTaken)} label="Otrzymane" />
          <Tile value={formatNumber(s.damageSelfMitigated)} label="Zablokowane" />
          <Tile value={formatNumber(s.totalHeal)} label="Leczenie" />
          <Tile value={`${s.timeCCingOthers} s`} label="Unieruchomienie" />
        </div>
        <div className="mx-t">Ekonomia</div>
        <div className="mts">
          <Tile value={formatNumber(s.goldEarned)} label="Złoto" />
          <Tile
            value={detail.durationS === null ? "—" : formatNumber(goldPerMinute(s.goldEarned, detail.durationS) ?? 0)}
            label="Złoto na minutę"
          />
          <Tile value={percent(goldShare(s.goldEarned, detail.teamGold))} label="Udział w złocie" />
          <Tile value={formatNumber(s.totalMinionsKilled)} label="CS" />
          <Tile value={formatNumber(s.wardsPlaced)} label="Wards postawione" />
          <Tile value={detail.durationS === null ? "—" : formatDuration(detail.durationS)} label="Czas meczu" />
        </div>
      </div>
    </div>
  );
}
