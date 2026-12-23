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
  it("w spoczynku pokazuje ekran czekania bez tytułów kolumn", () => {
    render(<Now view={null} clientConnected problem={null} />);

    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("Sojusznicy")).toBeNull();
    expect(screen.queryByText("Przeciwnicy")).toBeNull();
    expect(document.querySelector(".status.waiting")).not.toBeNull();
  });

  it("gdy klient nie działa, ekran stanu mówi o tym", () => {
    render(<Now view={null} clientConnected={false} problem={null} />);

    expect(screen.getByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
    expect(document.querySelector(".status.off")).not.toBeNull();
  });

  it("w kolejce mówi o tym zamiast czekać na grę — także przy meczu do zaakceptowania", () => {
    for (const phase of ["Matchmaking", "ReadyCheck"]) {
      const { unmount } = render(<Now view={null} clientConnected problem={null} phase={phase} />);

      expect(screen.getByText("Czekam w kolejce")).toBeInTheDocument();
      expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
      // Klient działa: znak bez przekreślenia, jak przy czekaniu (sama kreska ogona).
      expect(document.querySelectorAll(".status.queued svg path")).toHaveLength(1);
      unmount();
    }
    // Fazy spoza kolejki zostają przy czekaniu.
    render(<Now view={null} clientConnected problem={null} phase="Lobby" />);
    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
  });

  it("błąd działania jest ważniejszy niż kolejka", () => {
    render(
      <Now view={null} clientConnected problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }} phase="Matchmaking" />,
    );

    expect(screen.getByText("Coś poszło nie tak")).toBeInTheDocument();
    expect(screen.queryByText("Czekam w kolejce")).toBeNull();
  });

  it("klient niedostępny: napis i powód", () => {
    render(
      <Now view={null} clientConnected={false} problem={{ kind: "unreachable", text: "Klient League odrzucił poświadczenia" }} />,
    );

    expect(screen.getByText("Nie można połączyć się z klientem League")).toBeInTheDocument();
    expect(screen.getByText("Klient League odrzucił poświadczenia")).toBeInTheDocument();
    expect(document.querySelector(".status.unreachable")).not.toBeNull();
  });

  it("błąd działania: napis i komunikat, ważniejszy niż stan klienta", () => {
    render(
      <Now view={null} clientConnected={false} problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }} />,
    );

    expect(screen.getByText("Coś poszło nie tak")).toBeInTheDocument();
    expect(screen.getByText("Błąd bazy danych: database is locked")).toBeInTheDocument();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
    expect(document.querySelector(".status.failure")).not.toBeNull();
  });

  it("pokazuje karty z nazwami, plakietką „Ty” i historią", () => {
    render(<Now view={view} clientConnected problem={null} />);

    expect(screen.getByText("TwojNick#EUNE")).toBeInTheDocument();
    expect(screen.getByText("Ty")).toBeInTheDocument();
    expect(screen.getAllByText("3 mecze")).toHaveLength(2);
    // Wynik jest z perspektywy użytkownika: w ostatnim meczu przegrana (karta i dymek, po jednym na gracza).
    expect(screen.getAllByText("Porażka")).toHaveLength(4);
    expect(screen.queryByText("Zwycięstwo")).toBeNull();
    expect(screen.getAllByText("7/9/2")).toHaveLength(4);
    expect(screen.getByText("Xanter#EUNE", { selector: ".name" })).toBeInTheDocument();
  });

  it("gracz bez historii ma tylko portret i nick", () => {
    render(<Now view={view} clientConnected problem={null} />);

    const card = screen.getByText("Nowy#EUNE").closest(".pcard");

    expect(card).toHaveClass("center");
    expect(within(card as HTMLElement).queryByText(/mecze|meczów/)).toBeNull();
  });

  it("sojusznicy i przeciwnicy trafiają do swoich kolumn", () => {
    render(<Now view={view} clientConnected problem={null} />);

    const allies = document.querySelector(".col.with");
    const enemies = document.querySelector(".col.vs");
    // Nazwa gracza jest też w dymku karty, więc szukamy jej w polu nazwy.
    expect(within(allies as HTMLElement).getByText("Zębak#EUNE", { selector: ".name" })).toBeInTheDocument();
    expect(within(enemies as HTMLElement).getByText("Xanter#EUNE", { selector: ".name" })).toBeInTheDocument();
    expect(within(enemies as HTMLElement).queryByText("Zębak#EUNE")).toBeNull();
    expect(within(allies as HTMLElement).getByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();
  });
});
