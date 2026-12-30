import { readFileSync } from "node:fs";
import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { resetAssetCache } from "../lib/assets";
import { resetGameCache } from "../lib/game";
import { playerStatsFixture as stats } from "../test/fixtures";
import type { MatchPlayerDetail } from "../types";
import { MatchDetail } from "./MatchDetail";

const matchPlayerDetail = vi.mocked(api.matchPlayerDetail);
const itemMeta = vi.mocked(api.itemMeta);
const spellNames = vi.mocked(api.spellNames);
const perkNames = vi.mocked(api.perkNames);

const detail: MatchPlayerDetail = {
  // Ostatni slot to przedmiot dodatkowy; dwa środkowe są puste.
  items: [3006, 3031, 3072, 3094, null, null, 3340],
  spells: [4, 21],
  perks: null,
  perkPrimaryStyle: null,
  perkSubStyle: null,
  stats,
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

  it("pokazuje wyposażenie, zaklęcia i cztery pola; runy tylko gdy tryb ich używa", async () => {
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
    await screen.findByText("Obrażenia");
    expect(matchPlayerDetail).toHaveBeenCalledWith(9, "p1");

    const items = container.querySelectorAll(".items .it");
    expect(items).toHaveLength(7);
    // Dymek przedmiotu to sama nazwa — bez ceny; bez danych o przedmiocie sama nazwa rodzaju.
    expect(items[0]).toHaveAttribute("data-tip", "Buty berserkera");
    expect(items[1]).toHaveAttribute("data-tip", "Przedmiot");
    expect(items[3]).toHaveAttribute("data-tip", "Przedmiot dodatkowy");
    // Zaklęcia w rozmiarze przedmiotów: okrągłe kółka jak runy (kształt sprawdza test niżej).
    const spells = container.querySelectorAll(".mx-spells .it");
    expect(spells).toHaveLength(2);
    expect(container.querySelector('.mx-spells .it[data-tip="Błysk"]')).not.toBeNull();
    expect(container.querySelector('.mx-spells .it[data-tip="Barrera"]')).not.toBeNull();
    expect(container.querySelector(".mx-spells .ic.sm")).toBeNull();
    // Cztery kolumny: wyposażenie w dwóch rzędach, zaklęcia, runy, statystyki 2 × 2.
    expect(container.querySelectorAll(".mx-eq .items")).toHaveLength(2);
    expect(container.querySelectorAll(".mx-eq .items")[1].querySelectorAll(".it")).toHaveLength(3);
    expect(container.querySelector(".mx-runes")).toHaveTextContent("—");
    expect(container.querySelectorAll(".mx-stats .mt")).toHaveLength(4);
    expect(container.querySelector(".mx-stats .mt .l")).toHaveTextContent("Obrażenia");
    expect(screen.queryByText(/Runy:/)).toBeNull();
    // Tryb bez run: myślnik; plakietka pierwszej krwi leży w kolumnie run.
    expect(container.querySelectorAll(".mx-runes .mt.badge")).toHaveLength(1);
    for (const label of ["Obrażenia", "Otrzymane", "Leczenie", "Złoto"]) {
      expect(screen.getByText(label)).toBeInTheDocument();
    }
    for (const value of ["32 366", "20 000", "4 000", "15 333"]) {
      expect(screen.getByText(value)).toBeInTheDocument();
    }
    expect(screen.getByText("Pierwsza krew")).toBeInTheDocument();
    expect(screen.queryByText("Walka")).toBeNull();
  });

  it("krótkie listy wyposażenia i zaklęć dają puste sloty", async () => {
    const container = setup({ ...detail, items: [], spells: [] });

    await screen.findByText("Obrażenia");
    expect(container.querySelectorAll(".mx-eq .it")).toHaveLength(7);
    expect(container.querySelectorAll(".mx-eq .ic.vacant")).toHaveLength(7);
    expect(container.querySelectorAll(".mx-spells .it")).toHaveLength(2);
    expect(container.querySelectorAll(".mx-spells .ic.vacant")).toHaveLength(2);
    expect(vi.mocked(api.assetUrl)).not.toHaveBeenCalledWith("item", undefined);
    expect(vi.mocked(api.assetUrl)).not.toHaveBeenCalledWith("spell", undefined);
  });

  it("brak listy wyposażenia i zaklęć daje puste sloty", async () => {
    const container = setup({
      ...detail,
      items: undefined as unknown as MatchPlayerDetail["items"],
      spells: null as unknown as MatchPlayerDetail["spells"],
    });

    await screen.findByText("Obrażenia");
    expect(container.querySelectorAll(".mx-eq .ic.vacant")).toHaveLength(7);
    expect(container.querySelectorAll(".mx-spells .ic.vacant")).toHaveLength(2);
  });

  it("bez pierwszej krwi nie ma plakietki", async () => {
    setup({ ...detail, stats: { ...stats, firstBloodKill: false } });

    await screen.findByText("Obrażenia");
    expect(screen.queryByText("Pierwsza krew")).not.toBeInTheDocument();
  });

  it("runy to ikony w okrągłej ramce, a nazwy są tylko w dymku", async () => {
    matchPlayerDetail.mockResolvedValue({ ...detail, perks: [8005, 8008] });
    perkNames.mockResolvedValue(
      new Map([
        [8005, "Błyskotel"],
        [8008, "Skupienie absolutne"],
      ]),
    );
    render(<MatchDetail gameId={9} puuid="p1" />);

    const runes = await screen.findByTestId("mx-runes");
    await waitFor(() => expect(runes.querySelectorAll(".it.rune")).toHaveLength(2));
    const tips = Array.from(runes.querySelectorAll(".it.rune")).map((node) => node.getAttribute("data-tip"));
    expect(tips).toEqual(["Błyskotel", "Skupienie absolutne"]);
    // Nazwy nie stoją już wprost w rozwiniętym meczu.
    expect(runes.querySelectorAll(".mx-names")).toHaveLength(0);
    // Runy to kółka z etykietą dostępności (czytnik ekranu nie widzi dymka); pierwsza to kamień szczytowy.
    const circles = Array.from(runes.querySelectorAll(".it.rune"));
    expect(circles).toHaveLength(2);
    expect(circles[0]).toHaveClass("keystone");
    expect(circles[1].classList.contains("keystone")).toBe(false);
    expect(circles[0]).toHaveAttribute("role", "img");
    expect(circles[0]).toHaveAttribute("aria-label", "Błyskotel");
    expect(circles[1]).toHaveAttribute("aria-label", "Skupienie absolutne");
    // Ikona każdej runy jest proszona jako rodzaj „perk”.
    expect(api.assetUrl).toHaveBeenCalledWith("perk", 8005);
    expect(api.assetUrl).toHaveBeenCalledWith("perk", 8008);
  });

  it("bez ikony runy kółko pokazuje literę jej nazwy", async () => {
    matchPlayerDetail.mockResolvedValue({ ...detail, perks: [8005, 99] });
    perkNames.mockResolvedValue(new Map([[8005, "Błyskotel"]]));
    const container = render(<MatchDetail gameId={9} puuid="p1" />).container;

    await waitFor(() => expect(container.querySelectorAll(".mx-runes .it.rune")).toHaveLength(2));
    const letters = Array.from(container.querySelectorAll(".mx-runes .it.rune .ic .k")).map((node) => node.textContent);
    // Znana runa ma literę nazwy; nieznany identyfikator — puste kółko z numerem w dymku.
    expect(letters).toEqual(["B"]);
    const tips = Array.from(container.querySelectorAll(".mx-runes .it.rune")).map((node) => node.getAttribute("data-tip"));
    expect(tips).toEqual(["Błyskotel", "Runa 99"]);
  });

  it("runy leżą w dwóch liniach: cztery ścieżki głównej, potem dwie dodatkowe", async () => {
    matchPlayerDetail.mockResolvedValue({ ...detail, perks: [8112, 8139, 8138, 8106, 8347, 8410] });
    perkNames.mockResolvedValue(
      new Map([
        [8112, "Elektryzacja"],
        [8139, "Zbieracz okruchów"],
        [8138, "Polowanie na trofea"],
        [8106, "Nieustanna łowczyni"],
        [8347, "Wtórne źródło"],
        [8410, "Błyskotliwość"],
      ]),
    );
    const container = render(<MatchDetail gameId={9} puuid="p1" />).container;

    await waitFor(() => expect(container.querySelectorAll(".mx-runes .mx-line")).toHaveLength(2));
    const lines = Array.from(container.querySelectorAll(".mx-runes .mx-line")).map(
      (line) => line.querySelectorAll(".it.rune").length,
    );
    expect(lines).toEqual([4, 2]);
    const tips = Array.from(container.querySelectorAll(".mx-runes .it.rune")).map((node) => node.getAttribute("data-tip"));
    expect(tips).toEqual([
      "Elektryzacja",
      "Zbieracz okruchów",
      "Polowanie na trofea",
      "Nieustanna łowczyni",
      "Wtórne źródło",
      "Błyskotliwość",
    ]);
    // Kamień szczytowy — pierwszy — jest wyróżniony.
    expect(container.querySelector(".mx-runes .it.rune")).toHaveClass("keystone");
    expect(container.querySelectorAll(".mx-runes .it.rune.keystone")).toHaveLength(1);
  });

  it("mecze bez szczegółów (szkielet, bot) nie pokazują nic", async () => {
    const container = setup(null);

    await waitFor(() => expect(container.querySelector(".mx")).toBeNull());
  });

  it("zaklęcia przywoływacza leżą obok siebie w jednej linii", async () => {
    // Prawdziwy arkusz (import `?raw` jest w testach pusty): kolumna zaklęć ma biec w poziomie,
    // a nie układać obu ikon jedną nad drugą.
    const style = document.createElement("style");
    style.textContent = readFileSync("src/styles/history.css", "utf8");
    document.head.append(style);
    try {
      matchPlayerDetail.mockResolvedValue(detail);
      // Jak na ekranie: rozwinięty mecz leży wewnątrz „Historia”.
      const { container } = render(
        <div className="history">
          <MatchDetail gameId={9} puuid="p1" />
        </div>,
      );
      await screen.findByText("Obrażenia");
      const spells = container.querySelector<HTMLElement>(".mx-spells")!;
      expect(getComputedStyle(spells).flexDirection).toBe("row");
      expect(getComputedStyle(spells).gap).toBe("4px");
      expect(spells.querySelectorAll(".it")).toHaveLength(2);
      // Bez arkusza kolumna biegłaby w pionie — reguła jest więc potrzebna i działa.
      expect(getComputedStyle(spells).display).toBe("flex");
      // W poprzek wyśrodkowane jak pozostałe kolumny (w poziomym układzie środek nie robi tego sam).
      expect(getComputedStyle(spells).alignItems).toBe("center");
    } finally {
      style.remove();
    }
  });

  it("pusty slot przedmiotu ma ten sam rozmiar co slot z ikoną", async () => {
    // Prawdziwy arkusz: reguła `.history .empty` daje odstęp komunikatom „nic nie znaleziono”,
    // a slot nie może jej łapać — był przez to węższy i wyższy od ikon.
    const style = document.createElement("style");
    // Arkusz czytany z pliku: import `?raw` zwraca w testach pusty tekst, a wtedy test niczego nie sprawdza.
    const historyCss = readFileSync("src/styles/history.css", "utf8");
    expect(historyCss.length).toBeGreaterThan(1000);
    style.textContent = historyCss;
    document.head.append(style);
    try {
      matchPlayerDetail.mockResolvedValue(detail);
      const { container } = render(
        <div className="history">
          <MatchDetail gameId={9} puuid="p1" />
        </div>,
      );
      await waitFor(() => expect(container.querySelectorAll(".items .ic").length).toBe(7));
      const slots = Array.from(container.querySelectorAll<HTMLElement>(".items .it"));
      const vacant = slots.filter((slot) => !slot.hasAttribute("data-tip"));
      const filled = slots.filter((slot) => slot.hasAttribute("data-tip"));
      expect(vacant).toHaveLength(2);
      expect(filled.length).toBeGreaterThan(0);
      const box = (slot: HTMLElement) => {
        const style = getComputedStyle(slot.querySelector<HTMLElement>(".ic")!);
        return `${style.padding} | ${style.width} | ${style.height}`;
      };
      for (const slot of vacant) expect(box(slot)).toBe(box(filled[0]));
    } finally {
      style.remove();
    }
  });

  it("puste sloty przedmiotów trafiają na koniec, a przedmioty zachowują kolejność", async () => {
    itemMeta.mockImplementation(async (id) =>
      id === 3006 || id === 3072 || id === 3094
        ? { id, name: `Przedmiot ${id}`, iconPath: "", priceTotal: 0 }
        : null,
    );
    const container = setup({ ...detail, items: [3006, null, 3072, null, 3094, null, 3340] });

    await screen.findByText("Obrażenia");
    const slots = Array.from(container.querySelectorAll<HTMLElement>(".mx-eq .it"));
    expect(slots).toHaveLength(7);
    // Domknięte do sześciu: 3006, 3072, 3094 i trzy puste na końcu (bez dziur w środku).
    expect(slots.map((slot) => slot.getAttribute("data-tip"))).toEqual([
      "Przedmiot 3006",
      "Przedmiot 3072",
      "Przedmiot 3094",
      "Przedmiot dodatkowy",
      null,
      null,
      null,
    ]);
    // Puste sloty stoją dopiero na końcu drugiego rzędu.
    expect(container.querySelectorAll(".mx-eq .items")[1].querySelectorAll(".ic.vacant")).toHaveLength(3);
    // Przedmiot dodatkowy (indeks 6) zostaje osobnym slotem w pierwszym rzędzie.
    expect(container.querySelector(".mx-eq .it.trinket")).toHaveAttribute("data-tip", "Przedmiot dodatkowy");
  });

  it("zaklęcia przywoływacza są kółkami, a przedmioty i runy zachowują swoje kształty", async () => {
    const style = document.createElement("style");
    style.textContent = readFileSync("src/styles/history.css", "utf8");
    document.head.append(style);
    try {
      matchPlayerDetail.mockResolvedValue({ ...detail, perks: [8005] });
      const { container } = render(
        <div className="history">
          <MatchDetail gameId={9} puuid="p1" />
        </div>,
      );
      await screen.findByText("Obrażenia");
      const spells = container.querySelectorAll<HTMLElement>(".mx-spells .it .ic");
      expect(spells).toHaveLength(2);
      for (const spell of Array.from(spells)) {
        expect(getComputedStyle(spell).borderRadius).toBe("50%");
      }
      // Rozmiar i układ zaklęć bez zmian: 26 px, w jednym rzędzie.
      const spellColumn = container.querySelector<HTMLElement>(".mx-spells")!;
      expect(getComputedStyle(spellColumn).flexDirection).toBe("row");
      expect(getComputedStyle(container.querySelector<HTMLElement>(".mx-spells .it")!).width).toBe("26px");
      // Przedmioty zostają zaokrąglonymi kwadratami, runy kółkami.
      const itemIcon = container.querySelector<HTMLElement>(".mx-eq .it .ic")!;
      expect(getComputedStyle(itemIcon).borderRadius).toBe("6px");
      expect(getComputedStyle(itemIcon).borderRadius).not.toBe("50%");
      const runeIcon = container.querySelector<HTMLElement>(".mx-runes .it.rune .ic")!;
      expect(getComputedStyle(runeIcon).borderRadius).toBe("50%");
    } finally {
      style.remove();
    }
  });
});
