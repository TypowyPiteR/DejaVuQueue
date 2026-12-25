import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { LobbyPlayer, LobbyView, MatchLine, Summary } from "../types";
import { Lobby } from "./Lobby";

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
});
