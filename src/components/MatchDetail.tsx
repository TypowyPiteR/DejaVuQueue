// Rozwinięty mecz w „Historia” w czterech kolumnach [zgłoszenie 5, pkt 11]: wyposażenie (dwa rzędy),
// dwa zaklęcia obok siebie, runy w dwóch liniach kółek (ścieżka główna, ścieżka dodatkowa)
// i cztery pola statystyk w układzie 2 × 2; plakietka pierwszej krwi przy drugiej linii run.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "../api";
import { formatNumber } from "../lib/format";
import { perkName, spellName } from "../lib/game";
import { useGameNames } from "../lib/useGame";
import type { MatchPlayerDetail } from "../types";
import { ItemIcon, RuneIcon, SpellIcon } from "./ItemIcon";

/** Pole statystyki: mały podpis nad liczbą. */
function Tile({ value, label }: { value: string; label: string }) {
  return (
    <div className="mt">
      <div className="l">{label}</div>
      <div className="v">{value}</div>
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
    // Wysokość jak wczytany szczegół, żeby wiersz notatki pod nim nie skakał po załadowaniu.
    return (
      <div className="mx loading">
        <span className="mx-t">{t("history.loadingDetails")}</span>
      </div>
    );
  }
  if (detail === null) return null;

  const s = detail.stats;
  // Krótsza albo brakująca lista to puste sloty, żeby `undefined` nie trafiło do ikon ani do rdzenia.
  const items = detail.items ?? [];
  const spells = [detail.spells?.[0] ?? null, detail.spells?.[1] ?? null];
  // Puste sloty idą na koniec (jak w kliencie): pierwsze sześć slotów to przedmioty,
  // niepuste zachowują kolejność, brakujące dopełniamy pustymi; indeks 6 to przedmiot dodatkowy.
  const bag = Array.from({ length: 6 }, (_, index) => items[index] ?? null);
  const compact: (number | null)[] = bag.filter((id): id is number => id !== null);
  while (compact.length < 6) compact.push(null);
  // Wyposażenie jak w grze: trzy przedmioty | przedmiot dodatkowy, pod spodem trzy przedmioty.
  const firstRow = compact.slice(0, 3);
  const secondRow = compact.slice(3, 6);
  // Runy w dwóch liniach kółek: kamień szczytowy z trzema runami ścieżki głównej, potem dwie dodatkowe.
  const runes = detail.perks;
  const firstBlood = s.firstBloodKill === true;

  return (
    <div className="mx">
      <div className="mx-col mx-eq" data-testid="mx-equipment" title={t("history.equipment")}>
        <div className="items">
          {firstRow.map((id, index) => (
            <ItemIcon key={index} id={id} />
          ))}
          <ItemIcon id={items[6] ?? null} trinket />
        </div>
        <div className="items">
          {secondRow.map((id, index) => (
            <ItemIcon key={index} id={id} />
          ))}
        </div>
      </div>
      <div className="mx-col mx-spells" data-testid="mx-spells" title={t("history.spells")}>
        {spells.map((id, index) => (
          <SpellIcon key={index} id={id} name={id === null ? null : spellName(id)} />
        ))}
      </div>
      <div className="mx-col mx-runes" data-testid="mx-runes" title={t("history.runes")}>
        {runes === null ? (
          <>
            {/* Tryb bez run: myślnik w miejsce linii run; plakietka pierwszej krwi zostaje. */}
            <div className="mx-line">
              <span className="mx-names mx-none">—</span>
            </div>
            {firstBlood && (
              <div className="mx-line">
                <span className="mt badge">{t("history.stat.firstBlood")}</span>
              </div>
            )}
          </>
        ) : (
          <>
            <div className="mx-line">
              {runes.slice(0, 4).map((id, index) => (
                <RuneIcon key={index} id={id} name={perkName(id)} keystone={index === 0} />
              ))}
            </div>
            {/* Druga linia tylko wtedy, gdy ma co pokazać: runy dodatkowe albo plakietkę
                pierwszej krwi (ta tylko wtedy, gdy gracz ją zdobył). */}
            {(runes.length > 4 || firstBlood) && (
              <div className="mx-line">
                {runes.slice(4).map((id, index) => (
                  <RuneIcon key={index + 4} id={id} name={perkName(id)} />
                ))}
                {firstBlood && <span className="mt badge">{t("history.stat.firstBlood")}</span>}
              </div>
            )}
          </>
        )}
      </div>
      <div className="mx-col mx-stats" data-testid="mx-stats">
        <Tile value={formatNumber(s.totalDamageDealtToChampions)} label={t("history.stat.damageDealt")} />
        <Tile value={formatNumber(s.totalDamageTaken)} label={t("history.stat.damageTaken")} />
        <Tile value={formatNumber(s.totalHeal)} label={t("history.stat.healing")} />
        <Tile value={formatNumber(s.goldEarned)} label={t("history.stat.gold")} />
      </div>
    </div>
  );
}
