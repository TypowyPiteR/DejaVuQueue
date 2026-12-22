// Rozwinięty mecz w „Historia”: wyposażenie (3 | przedmiot dodatkowy / 3), zaklęcia, runy
// i cztery pola statystyk tego gracza z tego meczu oraz plakietka pierwszej krwi.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "../api";
import { formatNumber } from "../lib/format";
import { perkName, spellName } from "../lib/game";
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

export function MatchDetail({ gameId, puuid }: { gameId: number; puuid: string }) {
  const { t } = useTranslation();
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
        <span className="mx-t">{t("history.loadingDetails")}</span>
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
      : detail.perks.map((perk) => perkName(perk) ?? t("history.rune", { id: perk })).join(" · ");

  return (
    <div className="mx">
      <div className="mx-eq">
        <div className="mx-t">{t("history.equipment")}</div>
        <div className="items">
          {equipment.map((slot, index) =>
            typeof slot === "number" || slot === null ? (
              <ItemIcon key={index} id={slot} />
            ) : (
              <ItemIcon key={index} id={slot.id} trinket />
            ),
          )}
        </div>
        <div className="mx-t">{t("history.spells")}</div>
        <div className="spells">
          {detail.spells.map((id, index) => (
            <SpellIcon key={index} id={id} name={id === null ? null : spellName(id)} />
          ))}
        </div>
        {/* Tryb bez run nie pokazuje linii o runach. */}
        {runes !== null && (
          <div className="runes">
            {t("history.runes")}: {runes}
          </div>
        )}
      </div>
      <div className="mx-stats">
        <div className="mts">
          <Tile value={formatNumber(s.totalDamageDealtToChampions)} label={t("history.stat.damageDealt")} />
          <Tile value={formatNumber(s.totalDamageTaken)} label={t("history.stat.damageTaken")} />
          <Tile value={formatNumber(s.totalHeal)} label={t("history.stat.healing")} />
          <Tile value={formatNumber(s.goldEarned)} label={t("history.stat.gold")} />
          {/* Plakietka tylko wtedy, gdy gracz zdobył pierwszą krew. */}
          {s.firstBloodKill === true && <div className="mt badge">{t("history.stat.firstBlood")}</div>}
        </div>
      </div>
    </div>
  );
}
