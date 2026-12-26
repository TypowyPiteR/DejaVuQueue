import { readFileSync } from "node:fs";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { LobbyPlayer, LobbyView, MatchLine, Summary } from "../types";
import { Lobby, tipTop } from "./Lobby";

const history: { summary: Summary; lastMatch: MatchLine } = {
  summary: {
    matches: 3,
    allies: 3,
    enemies: 0,
    wins: 2,
    losses: 1,
    avgKda: [7.3, 3.5, 9],
    firstAtMs: 1,
    lastAtMs: 2,
    gamesSinceLast: 0,
    champions: [],
    notesCount: 0,
  },
  lastMatch: {
    gameId: 9,
    createdAtMs: 2,
    gamesSince: 0,
    queueName: "Szybka Gra",
    isAlly: true,
    ownerWin: false,
    championId: 18,
    kills: 7,
    deaths: 9,
    assists: 2,
    statsFetched: true,
    durationS: 1200,
  },
};

function member(puuid: string, gameName: string, isMe: boolean, known: boolean): LobbyPlayer {
  return {
    puuid,
    gameName,
    tagLine: "EUNE",
    iconId: 29,
    isMe,
    summary: known ? history.summary : null,
    lastMatch: known ? history.lastMatch : null,
    latestNote: known ? "gra agresywnie" : null,
    recentMatches: known ? [history.lastMatch] : [],
  };
}

const view: LobbyView = {
  queueName: "Chaos",
  capacity: 5,
  members: [
    member("ja", "TwojNick", true, false),
    member("p1", "Zębak", false, true),
    member("p2", "Nowy", false, false),
  ],
};

function cards(): HTMLElement[] {
  return Array.from(document.querySelectorAll<HTMLElement>(".lobby .pcard"));
}

describe("Lobby", () => {
  it("pokazuje nazwę kolejki, liczbę osób i karty — użytkownik pierwszy", () => {
    render(<Lobby view={view} searching={false} />);

    expect(screen.getByText("Chaos")).toBeInTheDocument();
    expect(screen.getByText("3/5")).toBeInTheDocument();
    const shown = cards();
    expect(shown).toHaveLength(3);
    expect(within(shown[0]).getByText("Ty")).toBeInTheDocument();
    // Nazwa jest i na karcie, i w dymku historii — liczy się ta na karcie.
    expect(shown[1].querySelector(".name")).toHaveTextContent("Zębak#EUNE");
    // Osoba ze wspólną historią ma pola z meczami; ikona przywoływacza zamiast postaci.
    expect(shown[1].querySelector(".rows")).not.toBeNull();
    expect(shown[1].querySelector(".champ")?.getAttribute("data-k")).toBe("Z");
  });

  it("osoba bez nazwy dostaje w portrecie pytajnik", () => {
    const unnamed = { ...view.members[0], gameName: undefined as unknown as string };
    render(<Lobby view={{ ...view, members: [unnamed] }} searching={false} />);

    expect(cards()[0].querySelector(".champ")?.getAttribute("data-k")).toBe("?");
  });

  it("pierwsze spotkanie ma samą nazwę", () => {
    render(<Lobby view={view} searching={false} />);

    const last = cards()[2];
    expect(last).toHaveClass("center");
    expect(last.querySelector(".rows")).toBeNull();
    expect(within(last).getByText("Nowy#EUNE")).toBeInTheDocument();
  });

  it("w kolejce karty są rozmyte, a na środku jest „Czekam w kolejce”", () => {
    const { container } = render(<Lobby view={view} searching />);

    expect(container.querySelector(".lobby")?.getAttribute("data-searching")).toBe("true");
    expect(screen.getByRole("status")).toHaveTextContent("Czekam w kolejce");
  });

  it("bez kolejki nie ma nakładki", () => {
    const { container } = render(<Lobby view={view} searching={false} />);

    expect(container.querySelector(".lobby")?.getAttribute("data-searching")).toBe("false");
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("bez pojemności nie pokazuje liczby osób (sam „3/0” nic nie mówi)", () => {
    render(<Lobby view={{ ...view, capacity: 0 }} searching={false} />);

    expect(document.querySelector(".lobby-count")).toBeNull();
    expect(cards()).toHaveLength(3);
  });

  it("bez nazwy kolejki pokazuje samą liczbę osób", () => {
    render(<Lobby view={{ ...view, queueName: "" }} searching={false} />);

    expect(document.querySelector(".lobby-queue")).toBeNull();
    expect(screen.getByText("3/5")).toBeInTheDocument();
  });

  // [zgłoszenie 12, pkt 6] nieudany zapis: lobby zostaje, a błąd niesie znacznik w linii tytułowej.
  it("bez błędu działania nie ma znacznika błędu", () => {
    render(<Lobby view={view} searching={false} />);

    expect(document.querySelector(".lobby-alert")).toBeNull();
  });

  it("przy błędzie działania znacznik w linii tytułowej niesie komunikat", () => {
    render(
      <Lobby
        view={view}
        searching={false}
        problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }}
      />,
    );

    const alert = document.querySelector<HTMLElement>(".lobby-alert");
    expect(alert).not.toBeNull();
    const message = "Coś poszło nie tak: Błąd bazy danych: database is locked";
    expect(alert).toHaveAttribute("data-tip", message);
    expect(alert?.querySelector("svg")).not.toBeNull();
    // Znacznik jest samą ikoną: czytnik ekranu dostaje komunikat jako nazwę alarmu.
    expect(alert).toHaveAttribute("role", "alert");
    expect(alert).toHaveAttribute("aria-label", message);
  });

  it("w kolejce dymek znika, choć kursor został na karcie", () => {
    const { rerender } = render(<Lobby view={view} searching={false} />);
    fireEvent.mouseEnter(cards()[1]);
    expect(document.querySelector(".lobby-tip")).not.toBeNull();

    rerender(<Lobby view={view} searching />);

    expect(document.querySelector(".lobby-tip")).toBeNull();
  });

  // [zgłoszenie 12, pkt 4] karty lobby w jednym rzędzie wysokich kart — tyle kart, ile osób.
  it("karty stoją w jednym rzędzie jako wysokie karty — tyle, ile osób", () => {
    render(<Lobby view={view} searching={false} />);

    const row = document.querySelector<HTMLElement>(".lobby-row");
    expect(row?.getAttribute("data-count")).toBe("3");
    const shown = cards();
    expect(shown).toHaveLength(3);
    expect(shown.every((card) => card.parentElement === row)).toBe(true);
    expect(shown.every((card) => card.classList.contains("tall"))).toBe(true);
  });

  // Dymek wspólnych meczów należy do rzędu (600 px nie mieści się z boku karty), nie do karty.
  it("dymek wspólnych meczów należy do rzędu i otwiera się po najechaniu na kartę z historią", () => {
    const { container } = render(<Lobby view={view} searching={false} />);
    expect(container.querySelector(".pcard .tip")).toBeNull();
    expect(container.querySelector(".lobby-tip")).toBeNull();

    const card = cards()[1];
    fireEvent.mouseEnter(card);
    const tip = document.querySelector<HTMLElement>(".lobby-row > .lobby-tip");
    expect(tip).not.toBeNull();
    expect(within(tip as HTMLElement).getByText("Zębak#EUNE")).toBeInTheDocument();

    fireEvent.mouseLeave(card);
    expect(document.querySelector(".lobby-tip")).toBeNull();
  });

  it("najechanie na kartę bez historii nie otwiera dymka", () => {
    render(<Lobby view={view} searching={false} />);

    fireEvent.mouseEnter(cards()[2]);

    expect(document.querySelector(".lobby-tip")).toBeNull();
  });

  // Wysoka karta: dwie grupy pól („Ogółem”, „Ostatni mecz”), każda z czterema polami w jednej
  // kolumnie — bez rzędów szerokiej karty, które wychodziłyby poza wąską kartę.
  it("wysoka karta ma etykiety grup i osiem pól w jednej kolumnie", () => {
    render(<Lobby view={view} searching={false} />);

    const card = cards()[1];
    expect(card.querySelector(".row")).toBeNull();
    expect(card.querySelectorAll(".cell")).toHaveLength(8);
    expect(card.querySelectorAll(".tgroup")).toHaveLength(2);
    expect(within(card).getByText("Ogółem")).toBeInTheDocument();
    expect(within(card).getByText("Ostatni mecz")).toBeInTheDocument();
  });

  // Pola wysokości jak na ekranie gry (słowo użytkownika: „wysokość komórek taka sama jak minimalna
  // w trybie „w grze””) — odstęp nad i pod znacznikiem ten sam co w grze.
  it("pola wysokiej karty mają wysokość rzędu pól karty z ekranu gry", () => {
    const lobbyCss = readFileSync("src/styles/lobby.css", "utf8");
    const nowCss = readFileSync("src/styles/now.css", "utf8");
    const gameRow = nowCss.match(/\.now \.row\s*\{[^}]*height:\s*(\d+px)/);
    const tallCell = lobbyCss.match(
      /\.app\.now \.pcard\.tall \.tgroup \.cell\s*\{[^}]*height:\s*(\d+px)/,
    );
    expect(gameRow?.[1]).toBe("38px");
    expect(tallCell?.[1]).toBe(gameRow?.[1]);
    // Niewidoczne etykiety pól (dymki po najechaniu) wystawały poza prawą krawędź wąskiego okna
    // i poszerzały obszar przewijania — ekran lobby nie przewija się w poziomie.
    expect(lobbyCss).toMatch(/\.app\.now \.lobby\s*\{[^}]*overflow-x:\s*clip/);
  });

  // Dymek (do ośmiu wspólnych meczów, ok. 360 px) otwiera się NA kartach — nad podświetloną kartą
  // (słowo użytkownika: „hover historii powinien pojawiać się po prostu na graczach a nie pod
  // nimi”), więc pod rzędem nie ma pustego miejsca; gdyby wychodził dołem poza okno — wyżej.
  it("dymek otwiera się na kartach, a gdy się nie mieści w oknie — wyżej", () => {
    expect(tipTop(97, 361, 1023)).toBe(97);
    expect(tipTop(500, 361, 816)).toBe(447);
    expect(tipTop(97, 361, 300)).toBe(0);
  });
});
