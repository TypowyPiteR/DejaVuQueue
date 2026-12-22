import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { resetAssetCache } from "../lib/assets";
import { resetGameCache } from "../lib/game";
import type { MatchPlayerDetail, PlayerStats } from "../types";
import { MatchDetail } from "./MatchDetail";

const matchPlayerDetail = vi.mocked(api.matchPlayerDetail);
const itemMeta = vi.mocked(api.itemMeta);
const spellNames = vi.mocked(api.spellNames);
const perkNames = vi.mocked(api.perkNames);

const stats: PlayerStats = {
  champLevel: 17,
  kills: 14,
  deaths: 5,
  assists: 9,
  goldEarned: 15_333,
  totalDamageDealtToChampions: 32_366,
  magicDamageDealtToChampions: 2_000,
  physicalDamageDealtToChampions: 26_000,
  trueDamageDealtToChampions: 4_366,
  totalDamageTaken: 20_000,
  damageSelfMitigated: 17_552,
  totalHeal: 4_000,
  timeCCingOthers: 12,
  totalMinionsKilled: 12,
  visionScore: 0,
  wardsPlaced: 0,
  wardsKilled: 0,
  turretKills: 0,
  inhibitorKills: 0,
  doubleKills: 2,
  tripleKills: 0,
  quadraKills: 0,
  pentaKills: 0,
  largestKillingSpree: 5,
  longestTimeSpentLiving: 193,
  firstBloodKill: true,
  firstTowerKill: null,
};

const detail: MatchPlayerDetail = {
  // Ostatni slot to przedmiot dodatkowy; dwa środkowe są puste.
  items: [3006, 3031, 3072, 3094, null, null, 3340],
  spells: [4, 21],
  perks: null,
  perkPrimaryStyle: null,
  perkSubStyle: null,
  stats,
  teamKills: 31,
  teamGold: 72_000,
  durationS: 1060,
};

function setup(loaded: MatchPlayerDetail | null = detail) {
  matchPlayerDetail.mockResolvedValue(loaded);
  const { container } = render(<MatchDetail gameId={9} puuid="p1" />);
  return container;
}

describe("MatchDetail", () => {
  beforeEach(() => {
    resetAssetCache();
    resetGameCache();
    matchPlayerDetail.mockReset();
    itemMeta.mockReset().mockResolvedValue(null);
    spellNames.mockReset().mockResolvedValue(new Map());
    perkNames.mockReset().mockResolvedValue(new Map());
  });

  it("pokazuje wyposażenie (3 | dodatkowy / 3), zaklęcia, runy i trzy grupy statystyk", async () => {
    itemMeta.mockImplementation(async (id) =>
      id === 3006 ? { id, name: "Buty berserkera", iconPath: "", priceTotal: 1100 } : null,
    );
    spellNames.mockResolvedValue(
      new Map([
        [4, "Błysk"],
        [21, "Barrera"],
      ]),
    );
    const container = setup();

    expect(screen.getByText("Wczytywanie szczegółów…")).toBeInTheDocument();
    await screen.findByText("Wyposażenie");
    expect(matchPlayerDetail).toHaveBeenCalledWith(9, "p1");

    const items = container.querySelectorAll(".items .it");
    expect(items).toHaveLength(7);
    expect(container.querySelectorAll(".items .it.trinket")).toHaveLength(1);
    expect(container.querySelectorAll(".items .ic.empty")).toHaveLength(2);
    // Dymek z nazwą i ceną przedmiotu; bez danych o przedmiocie sama nazwa rodzaju.
    // Biblioteka testowa spacje niełamiące normalizuje do zwykłych.
    expect(items[0]).toHaveAttribute("data-tip", "Buty berserkera · 1\u00a0100 zł");
    expect(items[1]).toHaveAttribute("data-tip", "Przedmiot");
    expect(items[3]).toHaveAttribute("data-tip", "Przedmiot dodatkowy");
    expect(container.querySelector('.spells .it[data-tip="Błysk"]')).not.toBeNull();
    expect(container.querySelector('.spells .it[data-tip="Barrera"]')).not.toBeNull();
    expect(screen.getByText("Runy: ten tryb ich nie używa")).toBeInTheDocument();

    for (const title of ["Walka", "Obrażenia", "Ekonomia"]) {
      expect(screen.getByText(title)).toBeInTheDocument();
    }
    // Udział w zabójstwach: 14 + 9 z 31 → 74; najdłuższe życie 193 s → 3:13.
    expect(screen.getByText("74%")).toBeInTheDocument();
    expect(screen.getByText("3:13")).toBeInTheDocument();
    expect(screen.getByText("Tak")).toBeInTheDocument();
    expect(screen.getByText("32 366")).toBeInTheDocument();
    expect(screen.getByText("12 s")).toBeInTheDocument();
    expect(screen.getByText("15 333")).toBeInTheDocument();
    // 15 333 zł w 1060 s → 868 na minutę; 15 333 z 72 000 → 21%; 1060 s → 17:40.
    expect(screen.getByText("868")).toBeInTheDocument();
    expect(screen.getByText("21%")).toBeInTheDocument();
    expect(screen.getByText("17:40")).toBeInTheDocument();
  });

  it("mecze z runami pokazują ich nazwy", async () => {
    matchPlayerDetail.mockResolvedValue({ ...detail, perks: [8005, 8008] });
    perkNames.mockResolvedValue(
      new Map([
        [8005, "Błyskotel"],
        [8008, "Skupienie absolutne"],
      ]),
    );
    render(<MatchDetail gameId={9} puuid="p1" />);

    await screen.findByText("Runy: Błyskotel · Skupienie absolutne");
  });

  it("mecze bez szczegółów (szkielet, bot) nie pokazują nic", async () => {
    const container = setup(null);

    await waitFor(() => expect(container.querySelector(".mx")).toBeNull());
  });

  it("bez zabójstw drużyny, bez złota drużyny i bez czasu meczu są myślniki", async () => {
    setup({ ...detail, teamKills: 0, teamGold: 0, durationS: null });

    await screen.findByText("Wyposażenie");
    const dashed = screen.getAllByText("—").map((value) => value.parentElement?.querySelector(".l")?.textContent);
    expect(dashed).toEqual(["Udział w zabójstwach", "Złoto na minutę", "Udział w złocie", "Czas meczu"]);
  });
});
