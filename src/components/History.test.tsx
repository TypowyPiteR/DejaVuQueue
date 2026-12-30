import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { resetAssetCache } from "../lib/assets";
import { resetGameCache } from "../lib/game";
import { playerStatsFixture as stats } from "../test/fixtures";
import type { MatchLine, MatchPlayerDetail, NoteRecord, PlayerListRow, PlayerMatch, PlayerPage } from "../types";
import { History } from "./History";

const searchPlayers = vi.mocked(api.searchPlayers);
const playerPage = vi.mocked(api.playerPage);
const matchPlayerDetail = vi.mocked(api.matchPlayerDetail);

const saveNote = vi.fn(async (puuid: string, gameId: number, text: string): Promise<NoteRecord> => ({
  id: 9,
  puuid,
  gameId,
  text,
  createdAtMs: 1,
  updatedAtMs: 2,
}));
const deleteNote = vi.fn(async () => true);

const NOW = Date.UTC(2026, 11, 22, 15, 0, 0);
const HOUR = 3_600_000;
const DAY = 24 * HOUR;

const rows: PlayerListRow[] = [
  { puuid: "p1", gameName: "KtośInny", tagLine: "123", matches: 4, lastAtMs: NOW - HOUR, lastChampionId: 22 },
  { puuid: "p2", gameName: "Mirel", tagLine: "WR", matches: 3, lastAtMs: NOW - 2 * HOUR, lastChampionId: 86 },
];

function line(gameId: number, extra: Partial<MatchLine> = {}): MatchLine {
  return {
    gameId,
    createdAtMs: NOW - gameId * HOUR,
    gamesSince: gameId - 1,
    queueName: "ARAM: Chaos",
    isAlly: true,
    ownerWin: true,
    championId: 22,
    kills: 14,
    deaths: 5,
    assists: 9,
    statsFetched: true,
    durationS: 1200,
    ...extra,
  };
}

const note: NoteRecord = { id: 4, puuid: "p1", gameId: 7, text: "Dobry Jinx, ale wchodzi za daleko.", createdAtMs: 1, updatedAtMs: 2 };
const olderNote: NoteRecord = { id: 5, puuid: "p1", gameId: 4, text: "Grał Luxą, trzyma dystans.", createdAtMs: 1, updatedAtMs: 2 };

function pageFor(puuid: string, matches: PlayerMatch[] = defaultMatches): PlayerPage {
  return {
    player: { puuid, gameName: puuid === "p1" ? "KtośInny" : "Mirel", tagLine: puuid === "p1" ? "123" : "WR", firstSeenMs: NOW - 20 * DAY, lastSeenMs: NOW - HOUR },
    summary: {
      matches: 4,
      allies: 4,
      enemies: 0,
      wins: 3,
      losses: 1,
      avgKda: [9, 4.8, 7.8],
      firstAtMs: NOW - 20 * DAY,
      lastAtMs: NOW - HOUR,
      gamesSinceLast: 0,
      champions: [
        { championId: 22, count: 3 },
        { championId: 99, count: 1 },
      ],
      notesCount: 2,
    },
    matches,
  };
}

const defaultMatches: PlayerMatch[] = [
  { line: line(9), note: null, myChampionId: 1 },
  { line: line(7, { queueName: "Szybka Gra", ownerWin: false, kills: 7, deaths: 9, assists: 2 }), note, myChampionId: 1 },
  { line: line(8, { kills: 11, deaths: 2, assists: 6 }), note: null, myChampionId: 1 },
  { line: line(4, { championId: 99, kills: 4, deaths: 3, assists: 14, createdAtMs: NOW - 20 * DAY }), note: olderNote, myChampionId: 1 },
];

const detail: MatchPlayerDetail = {
  items: [3006, null, null, null, null, null, null],
  spells: [4, 21],
  perks: null,
  perkPrimaryStyle: null,
  perkSubStyle: null,
  stats,
  durationS: 1060,
};

const many = (count: number): PlayerListRow[] =>
  Array.from({ length: count }, (_, index) => ({
    puuid: `p${index}`,
    gameName: `Gracz${index}`,
    tagLine: "EUNE",
    matches: count - index,
    lastAtMs: NOW - index * HOUR,
    lastChampionId: 22,
  }));

function detailPanel(): HTMLElement {
  return document.querySelector(".detail") as HTMLElement;
}

function field(gameId: number): HTMLElement {
  return screen.getByTestId(`note-${gameId}`);
}

function addButtons(): HTMLElement[] {
  return screen.getAllByRole("button", { name: "Dodaj notatkę do tego meczu" });
}

describe("History", () => {
  const user = userEvent.setup();

  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
    resetAssetCache();
    resetGameCache();
    searchPlayers.mockReset().mockResolvedValue([]);
    playerPage.mockReset().mockRejectedValue(new Error("brak gracza"));
    matchPlayerDetail.mockReset().mockResolvedValue(null);
    saveNote.mockClear();
    deleteNote.mockClear();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("pokazuje listę graczy z historii, a pierwszy gracz ma od razu swoją stronę", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockImplementation(async (puuid) => pageFor(puuid));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    const first = await screen.findByRole("button", { name: /KtośInny#123/ });
    expect(within(first).getByText("4 mecze")).toBeInTheDocument();
    // Mecz z dziś ma godzinę — w jednym dniu bywa dużo meczów.
    expect(within(first).getByText(/^dziś, \d\d:\d\d$/)).toBeInTheDocument();
    expect(screen.getByText("2 gracze")).toBeInTheDocument();
    // Puste pole wyszukiwania = cała lista.
    expect(searchPlayers).toHaveBeenCalledWith("", 60);

    // Pierwszy gracz jest wybrany i ma od razu swoją stronę.
    await waitFor(() => expect(first).toHaveAttribute("aria-pressed", "true"));
    expect(await within(detailPanel()).findByText("KtośInny#123")).toBeInTheDocument();
    expect(playerPage).toHaveBeenCalledWith("p1");
  });

  it("wiersz trwającej gry ma godzinę, a poprzednia gra — nazwę od liczby gier [zgłoszenie 21]", async () => {
    searchPlayers.mockResolvedValue(rows);
    const matches: PlayerMatch[] = [
      { line: line(9, { gamesSince: 0 }), note: null, myChampionId: 1 },
      { line: line(8, { gamesSince: 1 }), note: null, myChampionId: 1 },
    ];
    playerPage.mockImplementation(async (puuid) => pageFor(puuid, matches));
    render(<History saveNote={saveNote} deleteNote={deleteNote} currentGameId={9} />);

    const first = await screen.findByRole("button", { name: /KtośInny#123/ });
    await waitFor(() => expect(first).toHaveAttribute("aria-pressed", "true"));
    const detail = detailPanel();
    await within(detail).findByText("KtośInny#123");

    // Trwająca gra: godzina, nie „poprzedni mecz”.
    expect(within(detail).getByTestId("match-9").querySelector(".m-when")?.textContent).toMatch(
      /^dziś, \d\d:\d\d$/,
    );
    // Poprzednia gra: nazwa od liczby gier.
    expect(within(detail).getByTestId("match-8").querySelector(".m-when")?.textContent).toBe("2 mecze temu");
  });

  it("po wyszukaniu strona należy do pierwszego gracza z listy wyników", async () => {
    searchPlayers.mockImplementation(async (query) => (query === "" ? rows : query === "mir" ? [rows[1]] : []));
    playerPage.mockImplementation(async (puuid) => pageFor(puuid));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);
    await screen.findByRole("button", { name: /KtośInny#123/ });
    await screen.findAllByText("KtośInny#123");

    await user.type(screen.getByPlaceholderText("Szukaj gracza"), "mir");

    // Panel strony tworzy się od nowa dla każdego gracza, więc szukamy w bieżącym.
    await waitFor(() => expect(within(detailPanel()).getByText("Mirel#WR")).toBeInTheDocument());
    expect(within(detailPanel()).queryByText("KtośInny#123")).toBeNull();
  });

  it("po wyszukaniu niezapisany tekst znikającej strony jest zapisywany", async () => {
    searchPlayers.mockImplementation(async (query) => (query === "" ? rows : query === "mir" ? [rows[1]] : []));
    playerPage.mockImplementation(async (puuid) => pageFor(puuid));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);
    await screen.findByRole("button", { name: /KtośInny#123/ });
    await user.click(
      within(await screen.findByTestId("match-9")).getByRole("button", { name: "Dodaj notatkę do tego meczu" }),
    );
    await user.type(within(field(9)).getByRole("textbox"), "szkic");

    await user.type(screen.getByPlaceholderText("Szukaj gracza"), "mir");

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 9, "szkic"));
  });

  it("nieudany zapis notatki pokazuje komunikat i zostawia pole z tekstem", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    saveNote.mockRejectedValueOnce("Baza jest zajęta");
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);
    await user.click(
      within(await screen.findByTestId("match-9")).getByRole("button", { name: "Dodaj notatkę do tego meczu" }),
    );
    await user.type(within(field(9)).getByRole("textbox"), "tekst");

    await user.click(within(field(9)).getByRole("button", { name: "Zapisz" }));

    expect(await within(detailPanel()).findByRole("alert")).toHaveTextContent("Baza jest zajęta");
    expect(within(field(9)).getByRole("textbox")).toHaveValue("tekst");
  });

  it("dymek elementu przy dolnej krawędzi panelu otwiera się do góry", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);
    await screen.findByRole("button", { name: /KtośInny#123/ });
    await waitFor(() => expect(detailPanel().querySelector(".cell[data-tip]")).not.toBeNull());
    // Panel kończy się 20 px pod polem: dymek w dół byłby ucięty.
    let panelBottom = 500;
    let cellBottom = 480;
    const rects = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: HTMLElement) {
        const bottom = this.classList.contains("detail") ? panelBottom : cellBottom;
        return { bottom, top: bottom - 40, left: 0, right: 100, width: 100, height: 40, x: 0, y: bottom - 40, toJSON: () => ({}) } as DOMRect;
      });
    const cells = () => Array.from(detailPanel().querySelectorAll<HTMLElement>(".cell[data-tip]"));
    try {
      fireEvent.mouseOver(cells()[0]);
      expect(cells()[0].classList.contains("tip-up")).toBe(true);

      // Wystarczająco miejsca pod polem: dymek otwiera się w dół, a poprzedni wraca do normy.
      cellBottom = 400;
      fireEvent.mouseOver(cells()[1]);
      expect(cells()[1].classList.contains("tip-up")).toBe(false);
      expect(cells()[0].classList.contains("tip-up")).toBe(false);

      // Powrót na ten sam element, gdy miejsce pod nim jest już inne (panel przewinięty albo
      // okno zmieniło rozmiar): dymek liczy się od nowa.
      cellBottom = 480;
      fireEvent.mouseOver(cells()[0]);
      expect(cells()[0].classList.contains("tip-up")).toBe(true);
      cellBottom = 300;
      fireEvent.mouseOver(cells()[0]);
      expect(cells()[0].classList.contains("tip-up")).toBe(false);

      // Wskaźnik stoi na polu, a panel się przewija: odległość od dolnej krawędzi się zmienia.
      cellBottom = 480;
      fireEvent.mouseOver(cells()[0]);
      expect(cells()[0].classList.contains("tip-up")).toBe(true);
      cellBottom = 300;
      fireEvent.scroll(detailPanel());
      expect(cells()[0].classList.contains("tip-up")).toBe(false);
      cellBottom = 490;
      fireEvent.scroll(detailPanel());
      expect(cells()[0].classList.contains("tip-up")).toBe(true);
    } finally {
      rects.mockRestore();
    }
  });

  it("kliknięcie wiersza otwiera stronę tego gracza", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockImplementation(async (puuid) => pageFor(puuid));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    const first = await screen.findByRole("button", { name: /KtośInny#123/ });
    await screen.findAllByText("KtośInny#123");
    await user.click(screen.getByRole("button", { name: /Mirel#WR/ }));

    expect(await within(detailPanel()).findByText("Mirel#WR")).toBeInTheDocument();
    expect(playerPage).toHaveBeenLastCalledWith("p2");
    expect(first).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByRole("button", { name: /Mirel#WR/ })).toHaveAttribute("aria-pressed", "true");
  });

  it("szuka po dwóch znakach z opóźnieniem 150 ms; jeden znak nie szuka", async () => {
    searchPlayers.mockImplementation(async (query) => (query === "" ? rows : query === "mir" ? [rows[1]] : []));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);
    await screen.findByRole("button", { name: /KtośInny#123/ });

    await user.type(screen.getByRole("textbox", { name: "Szukaj gracza" }), "mir");

    await waitFor(() => expect(searchPlayers).toHaveBeenLastCalledWith("mir", 60));
    expect(searchPlayers).toHaveBeenCalledTimes(2);
    expect(await screen.findByText("1 gracz")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /KtośInny#123/ })).toBeNull();
  });

  it("jeden znak w polu wyszukiwania prosi o drugi, a nie znaleziony gracz — o poprawienie frazy", async () => {
    searchPlayers.mockResolvedValue(rows);
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);
    await screen.findByRole("button", { name: /KtośInny#123/ });
    const search = screen.getByRole("textbox", { name: "Szukaj gracza" });

    await user.type(search, "m");
    await screen.findByText("Podaj co najmniej 2 znaki");
    expect(searchPlayers).toHaveBeenCalledTimes(1);

    await user.type(search, "zz");
    await screen.findByText("Nie znaleziono gracza");
    expect(screen.getByText("0 graczy")).toBeInTheDocument();
  });

  it("bez meczów w historii lista mówi o tym wprost", async () => {
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    expect(await screen.findByText("Brak zapisanych meczów")).toBeInTheDocument();
    expect(screen.getByText("Wybierz gracza z listy")).toBeInTheDocument();
  });

  it("długa lista ma przycisk „Pokaż więcej”", async () => {
    searchPlayers.mockResolvedValue(many(60));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);
    const more = await screen.findByRole("button", { name: "Pokaż więcej" });
    expect(screen.getByText("60 graczy")).toBeInTheDocument();

    searchPlayers.mockResolvedValue(many(95));
    await user.click(more);

    await waitFor(() => expect(screen.getByText("95 graczy")).toBeInTheDocument());
    expect(searchPlayers).toHaveBeenLastCalledWith("", 120);
    expect(screen.queryByRole("button", { name: "Pokaż więcej" })).toBeNull();
  });

  it("strona gracza pokazuje plakietki i pięć pól podsumowania", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    // Nick jest w wierszu listy i w nagłówku strony gracza.
    await waitFor(() => expect(screen.getAllByText("KtośInny#123")).toHaveLength(2));
    const detail = detailPanel();
    expect(within(detail).getByText("×3")).toBeInTheDocument();
    expect(within(detail).getByText("×1")).toBeInTheDocument();
    expect(within(detail).getByText("📝 2 notatki")).toBeInTheDocument();

    const cell = (tip: string) => detail.querySelector(`[data-tip="${tip}"]`);
    expect(cell("Liczba wspólnych meczów")).toHaveTextContent("4 mecze");
    expect(cell("Mecze jako sojusznik / przeciwnik")).toHaveTextContent("4 / 0");
    expect(cell("Twój bilans zwycięstw i porażek")).toHaveTextContent("3 – 1");
    expect(cell("Średnie K/D/A gracza w meczach z Tobą")).toHaveTextContent("K/D/A9,0 / 4,8 / 7,8");
    // Mecz z dziś ma godzinę (strefa czasu maszyny z testami jest dowolna, więc sama godzina nie jest sprawdzana).
    expect(cell("Ostatni wspólny mecz")).toHaveTextContent(/^dziś, \d\d:\d\d$/);
    expect(within(detail).getByText("Wspólne mecze")).toBeInTheDocument();
    // Mecze od najnowszego; nie ma notatek bez gier — dwa mecze mają ramkę „Dodaj notatkę”.
    expect(addButtons()).toHaveLength(2);
    expect(within(field(7)).getByText("📝 „Dobry Jinx, ale wchodzi za daleko.”")).toBeInTheDocument();
    expect(within(field(4)).getByText("📝 „Grał Luxą, trzyma dystans.”")).toBeInTheDocument();
  });

  it("wiersz meczu pokazuje tryb z czasem meczu, a szkielet bez czasu", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(
      pageFor("p1", [
        defaultMatches[0],
        defaultMatches[3],
        {
          line: line(10, { statsFetched: false, durationS: null, ownerWin: false, kills: 0, deaths: 0, assists: 0 }),
          note: null,
          myChampionId: 1,
        },
      ]),
    );
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    const row = await screen.findByRole("button", { name: /14\/5\/9/ });
    expect(within(row).getByText("ARAM: Chaos (20:00)")).toBeInTheDocument();
    expect(row.querySelector(".chev svg")).not.toBeNull();
    expect(within(screen.getByTestId("match-10")).getByText("ARAM: Chaos")).toBeInTheDocument();
    expect(screen.queryByText(/Pierwszy mecz/)).toBeNull();
  });

  it("nowa notatka zaczyna się od przerywanej ramki „Dodaj notatkę” na miejscu edytora", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    const box = within(await screen.findByTestId("match-9")).getByRole("button", {
      name: "Dodaj notatkę do tego meczu",
    });
    expect(box).toHaveClass("addnote");
    expect(box).toHaveTextContent("Dodaj notatkę");
    expect(within(field(9)).queryByRole("textbox")).toBeNull();

    await user.click(box);

    expect(within(field(9)).getByRole("textbox")).toHaveFocus();
    expect(
      within(field(9)).queryByRole("button", { name: "Dodaj notatkę do tego meczu" }),
    ).toBeNull();
  });

  it("otwarte pole notatki ma od razu „Zapisz” (nieaktywny przy pustym tekście) i „Usuń” zamykające pole", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    await user.click(
      within(await screen.findByTestId("match-9")).getByRole("button", { name: "Dodaj notatkę do tego meczu" }),
    );
    expect(within(field(9)).getByRole("button", { name: "Zapisz" })).toBeDisabled();
    await user.type(within(field(9)).getByRole("textbox"), "tekst");
    expect(within(field(9)).getByRole("button", { name: "Zapisz" })).toBeEnabled();
    await user.click(within(field(9)).getByRole("button", { name: "Usuń" }));

    expect(
      await within(field(9)).findByRole("button", { name: "Dodaj notatkę do tego meczu" }),
    ).toBeInTheDocument();
    expect(saveNote).not.toHaveBeenCalled();
  });

  it("kliknięcie meczu rozwija jego szczegóły, drugie kliknięcie zwija", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    matchPlayerDetail.mockResolvedValue(detail);
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    const row = await screen.findByRole("button", { name: /14\/5\/9/ });
    expect(row).toHaveAttribute("aria-expanded", "false");
    expect(within(row).getByText("Zwycięstwo")).toBeInTheDocument();
    expect(within(row).getByText("Sojusznik")).toBeInTheDocument();
    expect(screen.queryByText("Obrażenia")).toBeNull();

    await user.click(row);

    expect(await screen.findByText("Obrażenia")).toBeInTheDocument();
    expect(matchPlayerDetail).toHaveBeenCalledWith(9, "p1");
    expect(screen.getByRole("button", { name: /14\/5\/9/ })).toHaveAttribute("aria-expanded", "true");

    await user.click(screen.getByRole("button", { name: /14\/5\/9/ }));

    await waitFor(() => expect(screen.queryByText("Obrażenia")).toBeNull());
  });

  it("mecz bez statystyk rozwija się do krótkiej informacji w miejscu szczegółów", async () => {
    const skeleton: PlayerMatch = {
      line: line(10, { statsFetched: false, ownerWin: false, kills: 0, deaths: 0, assists: 0 }),
      note: null,
      myChampionId: 1,
    };
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1", [skeleton, ...defaultMatches]));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    const block = await screen.findByTestId("match-10");
    expect(within(block).getAllByText("—")).toHaveLength(2);
    expect(within(block).getByText("Sojusznik")).toBeInTheDocument();

    const row = within(block).getByRole("button", { name: /Sojusznik/ });
    expect(row).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(row);

    expect(
      await within(block).findByText("Nie pobrano jeszcze statystyk tego meczu"),
    ).toBeInTheDocument();
    expect(row).toHaveAttribute("aria-expanded", "true");
    // Bez statystyk nie ma czego czytać szczegółami.
    expect(matchPlayerDetail).not.toHaveBeenCalled();

    fireEvent.click(row);
    expect(
      within(block).queryByText("Nie pobrano jeszcze statystyk tego meczu"),
    ).toBeNull();
  });

  it("ołówek otwiera edycję zapisanej notatki, a Enter zapisuje nowy tekst", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    await within(await screen.findByTestId("match-7")).findByText(/Dobry Jinx/);
    await user.click(within(field(7)).getByRole("button", { name: "Edytuj" }));
    const input = within(field(7)).getByRole("textbox");
    expect(input).toHaveValue("Dobry Jinx, ale wchodzi za daleko.");
    expect(input).toHaveFocus();

    await user.clear(input);
    await user.type(input, "Wchodzi za daleko{Enter}");

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 7, "Wchodzi za daleko"));
    expect(await within(field(7)).findByText("📝 „Wchodzi za daleko”")).toBeInTheDocument();
    expect(within(field(7)).queryByRole("textbox")).toBeNull();
    // Liczba notatek na plakietce się nie zmienia.
    expect(screen.getByText("📝 2 notatki")).toBeInTheDocument();
  });

  it("ramka „Dodaj notatkę” otwiera pole notatki; Enter zapisuje i liczy notatkę, Esc porzuca", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    await within(await screen.findByTestId("match-9")).findByRole("button", { name: "Dodaj notatkę do tego meczu" });
    expect(within(field(7)).queryByRole("button", { name: "Dodaj notatkę do tego meczu" })).toBeNull();

    await user.click(within(field(9)).getByRole("button", { name: "Dodaj notatkę do tego meczu" }));
    await user.type(within(field(9)).getByRole("textbox"), "Świetna robota{Enter}");

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 9, "Świetna robota"));
    expect(await within(field(9)).findByText("📝 „Świetna robota”")).toBeInTheDocument();
    expect(screen.getByText("📝 3 notatki")).toBeInTheDocument();

    await user.click(within(field(8)).getByRole("button", { name: "Dodaj notatkę do tego meczu" }));
    await user.type(within(field(8)).getByRole("textbox"), "porzucony{Escape}");

    await waitFor(() => expect(within(field(8)).queryByRole("textbox")).toBeNull());
    expect(saveNote).toHaveBeenCalledTimes(1);
    expect(within(field(8)).getByRole("button", { name: "Dodaj notatkę do tego meczu" })).toBeInTheDocument();
  });

  it("kosz podczas edycji usuwa zapisaną notatkę", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    await within(await screen.findByTestId("match-7")).findByRole("button", { name: "Edytuj" });
    await user.click(within(field(7)).getByRole("button", { name: "Edytuj" }));
    await user.click(within(field(7)).getByRole("button", { name: "Usuń" }));

    await waitFor(() => expect(deleteNote).toHaveBeenCalledWith("p1", 7));
    expect(await within(field(7)).findByRole("button", { name: "Dodaj notatkę do tego meczu" })).toBeInTheDocument();
    expect(screen.getByText("📝 1 notatka")).toBeInTheDocument();
  });

  it("po nieudanym usunięciu notatki komunikat znika po udanym ponowieniu", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    deleteNote.mockRejectedValueOnce("Baza jest zajęta");
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    await within(await screen.findByTestId("match-7")).findByRole("button", { name: "Edytuj" });
    await user.click(within(field(7)).getByRole("button", { name: "Edytuj" }));
    await user.click(within(field(7)).getByRole("button", { name: "Usuń" }));
    expect(await within(detailPanel()).findByRole("alert")).toHaveTextContent("Baza jest zajęta");

    await user.click(within(field(7)).getByRole("button", { name: "Usuń" }));

    await waitFor(() => expect(within(detailPanel()).queryByRole("alert")).toBeNull());
    expect(await within(field(7)).findByRole("button", { name: "Dodaj notatkę do tego meczu" })).toBeInTheDocument();
  });

  it("gdy zapis szkicu przy zmianie gracza się nie uda, tekst zostaje i widać komunikat", async () => {
    // D20: nieudany zapis nie gubi tekstu — strona zostaje otwarta z polem i komunikatem.
    const onDraftsChange = vi.fn();
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockImplementation(async (puuid) => pageFor(puuid));
    saveNote.mockRejectedValueOnce("Baza jest zajęta");
    render(<History saveNote={saveNote} deleteNote={deleteNote} onDraftsChange={onDraftsChange} />);
    await screen.findByTestId("note-9");

    await user.click(within(field(9)).getByRole("button", { name: "Dodaj notatkę do tego meczu" }));
    await user.type(within(field(9)).getByRole("textbox"), "Szkic do zachowania");
    await user.click(screen.getByRole("button", { name: /Mirel#WR/ }));

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 9, "Szkic do zachowania"));
    expect(await within(detailPanel()).findByRole("alert")).toHaveTextContent("Baza jest zajęta");
    expect(within(detailPanel()).getByText("KtośInny#123")).toBeInTheDocument();
    expect(within(field(9)).getByRole("textbox")).toHaveValue("Szkic do zachowania");
    expect(playerPage).not.toHaveBeenCalledWith("p2");
    expect(onDraftsChange).not.toHaveBeenLastCalledWith([]);
  });

  it("niezapisany tekst notatki jest zgłaszany nadrzędnemu, a po zapisie — czyszczony", async () => {
    const onDraftsChange = vi.fn();
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} onDraftsChange={onDraftsChange} />);

    await within(await screen.findByTestId("match-9")).findByRole("button", { name: "Dodaj notatkę do tego meczu" });
    await user.click(within(field(9)).getByRole("button", { name: "Dodaj notatkę do tego meczu" }));
    await user.type(within(field(9)).getByRole("textbox"), "abc{Enter}");

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 9, "abc"));
    expect(onDraftsChange).toHaveBeenCalledWith([{ puuid: "p1", gameId: 9, text: "abc" }]);
    await waitFor(() => expect(onDraftsChange).toHaveBeenLastCalledWith([]));
  });

  it("przy zmianie gracza niezapisany tekst notatki jest zapisywany [D20]", async () => {
    const onDraftsChange = vi.fn();
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockImplementation(async (puuid) => pageFor(puuid));
    render(<History saveNote={saveNote} deleteNote={deleteNote} onDraftsChange={onDraftsChange} />);
    // Strona pierwszego gracza (jego pole notatki) już jest wczytana.
    await screen.findByTestId("note-9");

    await user.click(within(field(9)).getByRole("button", { name: "Dodaj notatkę do tego meczu" }));
    await user.type(within(field(9)).getByRole("textbox"), "Szkoda gabinetu");
    expect(saveNote).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: /Mirel#WR/ }));

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 9, "Szkoda gabinetu"));
    await waitFor(() => expect(onDraftsChange).toHaveBeenLastCalledWith([]));
    await waitFor(() => expect(within(detailPanel()).getByText("Mirel#WR")).toBeInTheDocument());
  });

  it("nowy stan aplikacji odświeża listę graczy i stronę wybranego gracza [zadanie #47]", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    const { rerender } = render(
      <History saveNote={saveNote} deleteNote={deleteNote} refreshKey={{ event: 1 }} />,
    );

    const first = await screen.findByRole("button", { name: /KtośInny#123/ });
    expect(within(first).getByText("4 mecze")).toBeInTheDocument();
    await within(detailPanel()).findByText("KtośInny#123");
    expect(searchPlayers).toHaveBeenCalledTimes(1);
    expect(playerPage).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId("match-12")).toBeNull();

    // Rdzeń wysłał nowy stan aplikacji (np. statystyki meczu policzone w tle): nowy obiekt
    // `refreshKey` ponawia zarówno listę graczy, jak i stronę wybranego gracza.
    const updated = pageFor("p1", [
      { line: line(12), note: null, myChampionId: 1 },
      ...defaultMatches,
    ]);
    searchPlayers.mockResolvedValue([{ ...rows[0], matches: 5 }, rows[1]]);
    playerPage.mockResolvedValue({ ...updated, summary: { ...updated.summary, matches: 5 } });
    rerender(<History saveNote={saveNote} deleteNote={deleteNote} refreshKey={{ event: 2 }} />);

    await waitFor(() => expect(searchPlayers).toHaveBeenCalledTimes(2));
    expect(playerPage).toHaveBeenCalledTimes(2);
    expect(playerPage).toHaveBeenLastCalledWith("p1");
    await waitFor(() =>
      expect(
        within(screen.getByRole("button", { name: /KtośInny#123/ })).getByText("5 meczów"),
      ).toBeInTheDocument(),
    );
    expect(await screen.findByTestId("match-12")).toBeInTheDocument();
    expect(detailPanel().querySelector('[data-tip="Liczba wspólnych meczów"]')).toHaveTextContent(
      "5 meczów",
    );
  });

  it("odświeżenie tego samego gracza zostawia widoczną stronę i otwarty szkic notatki [zadanie #47]", async () => {
    searchPlayers.mockResolvedValue(rows);
    let finish!: (page: PlayerPage) => void;
    playerPage
      .mockResolvedValueOnce(pageFor("p1"))
      .mockImplementationOnce(
        () =>
          new Promise<PlayerPage>((resolve) => {
            finish = resolve;
          }),
      );
    const { rerender } = render(
      <History saveNote={saveNote} deleteNote={deleteNote} refreshKey={{ event: 1 }} />,
    );

    await within(await screen.findByTestId("match-9")).findByRole("button", {
      name: "Dodaj notatkę do tego meczu",
    });
    await user.click(within(field(9)).getByRole("button", { name: "Dodaj notatkę do tego meczu" }));
    await user.type(within(field(9)).getByRole("textbox"), "szkic");
    expect(screen.getByText("📝 2 notatki")).toBeInTheDocument();

    // Nowy stan aplikacji w tle, zanim przyszła odpowiedź strony gracza.
    rerender(<History saveNote={saveNote} deleteNote={deleteNote} refreshKey={{ event: 2 }} />);
    await waitFor(() => expect(playerPage).toHaveBeenCalledTimes(2));

    // Strona tego samego gracza nie znika: bez „Wczytywanie…” i z otwartym szkicem notatki.
    expect(within(detailPanel()).getByText("KtośInny#123")).toBeInTheDocument();
    expect(within(detailPanel()).queryByText("Wczytywanie…")).toBeNull();
    expect(within(field(9)).getByRole("textbox")).toHaveValue("szkic");

    // Odpowiedź przychodzi: licznik notatek się aktualizuje, a szkic w polu zostaje.
    const updated = pageFor("p1");
    await act(async () => finish({ ...updated, summary: { ...updated.summary, notesCount: 3 } }));

    await waitFor(() => expect(screen.getByText("📝 3 notatki")).toBeInTheDocument());
    expect(within(field(9)).getByRole("textbox")).toHaveValue("szkic");
  });
});
