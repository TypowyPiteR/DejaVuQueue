import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { MatchLine, NowPlayer, NowView, Summary } from "../types";
import { Now } from "./Now";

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
    champions: [],
    notesCount: 0,
  },
  lastMatch: {
    gameId: 9,
    createdAtMs: 2,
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

function player(puuid: string, gameName: string, isAlly: boolean, known: boolean): NowPlayer {
  return {
    puuid,
    gameName,
    tagLine: "EUNE",
    championId: 4,
    isAlly,
    summary: known ? history.summary : null,
    lastMatch: known ? history.lastMatch : null,
    latestNote: null,
    recentMatches: known ? [history.lastMatch] : [],
  };
}

const view: NowView = {
  gameId: 2,
  queueName: "ARAM: Chaos",
  me: player("ja", "TwojNick", true, false),
  allies: [player("p1", "Zębak", true, true), player("p2", "Nowy", true, false)],
  enemies: [player("e1", "Xanter", false, true)],
};

describe("Now", () => {
  it("w spoczynku pokazuje tytuły kolumn i jedną linijkę", () => {
    render(<Now view={null} clientConnected />);

    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.getByText("Sojusznicy")).toBeInTheDocument();
    expect(screen.getByText("Przeciwnicy")).toBeInTheDocument();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
  });

  it("gdy klient nie działa, mówi o tym", () => {
    render(<Now view={null} clientConnected={false} />);

    expect(screen.getByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
  });

  it("pokazuje karty z nazwami, plakietką „Ty” i historią", () => {
    render(<Now view={view} clientConnected />);

    expect(screen.getByText("TwojNick#EUNE")).toBeInTheDocument();
    expect(screen.getByText("Ty")).toBeInTheDocument();
    expect(screen.getAllByText("3 mecze")).toHaveLength(2);
    // Wynik jest z perspektywy użytkownika: w ostatnim meczu przegrana (karta i dymek, po jednym na gracza).
    expect(screen.getAllByText("Przegrana")).toHaveLength(4);
    expect(screen.queryByText("Wygrana")).toBeNull();
    expect(screen.getAllByText("7/9/2")).toHaveLength(4);
    expect(screen.getByText("Xanter#EUNE", { selector: ".name" })).toBeInTheDocument();
  });

  it("gracz bez historii ma tylko portret i nick", () => {
    render(<Now view={view} clientConnected />);

    const card = screen.getByText("Nowy#EUNE").closest(".pcard");

    expect(card).toHaveClass("center");
    expect(within(card as HTMLElement).queryByText(/mecze|meczów/)).toBeNull();
  });

  it("sojusznicy i przeciwnicy trafiają do swoich kolumn", () => {
    render(<Now view={view} clientConnected />);

    const allies = document.querySelector(".col.with");
    const enemies = document.querySelector(".col.vs");
    // Nazwa gracza jest też w dymku karty, więc szukamy jej w polu nazwy.
    expect(within(allies as HTMLElement).getByText("Zębak#EUNE", { selector: ".name" })).toBeInTheDocument();
    expect(within(enemies as HTMLElement).getByText("Xanter#EUNE", { selector: ".name" })).toBeInTheDocument();
    expect(within(enemies as HTMLElement).queryByText("Zębak#EUNE")).toBeNull();
    expect(within(allies as HTMLElement).getByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();
  });
});
