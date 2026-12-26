import { readFileSync } from "node:fs";
import { render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { LobbyView, MatchLine, NowPlayer, NowView, Summary } from "../types";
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
  arena: false,
  me: player("ja", "TwojNick", true, false),
  allies: [player("p1", "Zębak", true, true), player("p2", "Nowy", true, false)],
  enemies: [player("e1", "Xanter", false, true)],
};

describe("Now", () => {
  it("w spoczynku pokazuje ekran czekania bez tytułów kolumn", () => {
    render(<Now view={null} clientConnected clientChecked problem={null} />);

    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("Sojusznicy")).toBeNull();
    expect(screen.queryByText("Przeciwnicy")).toBeNull();
    expect(document.querySelector(".status.waiting")).not.toBeNull();
  });

  it("gdy klient nie działa, ekran stanu mówi o tym", () => {
    render(<Now view={null} clientConnected={false} clientChecked problem={null} />);

    expect(screen.getByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
    expect(document.querySelector(".status.off")).not.toBeNull();
  });

  it("przed sprawdzeniem klienta pokazuje czekanie, a nie „klient wyłączony”", () => {
    render(<Now view={null} clientConnected={false} clientChecked={false} problem={null} />);

    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
    expect(document.querySelector(".status.waiting")).not.toBeNull();
    expect(document.querySelector(".status.off")).toBeNull();
    // Bez przekreślenia znaku: klient jeszcze nie jest uznany za wyłączonego.
    expect(document.querySelectorAll(".status.waiting svg path")).toHaveLength(1);
  });

  it("w kolejce mówi o tym zamiast czekać na grę — także przy meczu do zaakceptowania", () => {
    for (const phase of ["Matchmaking", "ReadyCheck"]) {
      const { unmount } = render(<Now view={null} clientConnected clientChecked problem={null} phase={phase} />);

      expect(screen.getByText("Czekam w kolejce")).toBeInTheDocument();
      expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
      // Klient działa: znak bez przekreślenia, jak przy czekaniu (sama kreska ogona).
      expect(document.querySelectorAll(".status.queued svg path")).toHaveLength(1);
      unmount();
    }
    // Fazy spoza kolejki zostają przy czekaniu.
    render(<Now view={null} clientConnected clientChecked problem={null} phase="Lobby" />);
    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
  });

  it("błąd działania jest ważniejszy niż kolejka", () => {
    render(
      <Now view={null} clientConnected clientChecked problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }} phase="Matchmaking" />,
    );

    expect(screen.getByText("Coś poszło nie tak")).toBeInTheDocument();
    expect(screen.queryByText("Czekam w kolejce")).toBeNull();
  });

  it("mecz poza zakresem: mówi, że go nie zapisuje, zamiast czekać na grę", () => {
    // Zgłoszenie 9, pkt 2: trening, mecz bez innych graczy i TFT nie są zapisywane [D17].
    const captions = [
      ["training", "Nie zapisuję treningu"],
      ["alone", "Nie zapisuję gry bez innych graczy"],
      ["tft", "Nie zapisuję Teamfight Tactics"],
    ] as const;
    for (const [outside, caption] of captions) {
      const { unmount } = render(<Now view={null} clientConnected clientChecked problem={null} phase="ChampSelect" outside={outside} />);

      expect(screen.getByText(caption)).toBeInTheDocument();
      expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
      expect(document.querySelector(`.status.outside-${outside}`)).not.toBeNull();
      // Klient działa: znak bez przekreślenia.
      expect(document.querySelectorAll(`.status.outside-${outside} svg path`)).toHaveLength(1);
      unmount();
    }
  });

  it("stan klienta jest ważniejszy niż mecz poza zakresem", () => {
    render(<Now view={null} clientConnected={false} clientChecked problem={null} phase="ChampSelect" outside="training" />);

    expect(screen.getByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    expect(screen.queryByText("Nie zapisuję treningu")).toBeNull();
  });

  it("klient niedostępny: napis i powód", () => {
    render(
      <Now view={null} clientConnected={false} clientChecked problem={{ kind: "unreachable", text: "Klient League odrzucił poświadczenia" }} />,
    );

    expect(screen.getByText("Nie można połączyć się z klientem League")).toBeInTheDocument();
    expect(screen.getByText("Klient League odrzucił poświadczenia")).toBeInTheDocument();
    expect(document.querySelector(".status.unreachable")).not.toBeNull();
  });

  it("błąd działania: napis i komunikat, ważniejszy niż stan klienta", () => {
    render(
      <Now view={null} clientConnected={false} clientChecked problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }} />,
    );

    expect(screen.getByText("Coś poszło nie tak")).toBeInTheDocument();
    expect(screen.getByText("Błąd bazy danych: database is locked")).toBeInTheDocument();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
    expect(document.querySelector(".status.failure")).not.toBeNull();
  });

  it("pokazuje karty z nazwami, plakietką „Ty” i historią", () => {
    render(<Now view={view} clientConnected clientChecked problem={null} />);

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
    render(<Now view={view} clientConnected clientChecked problem={null} />);

    const card = screen.getByText("Nowy#EUNE").closest(".pcard");

    expect(card).toHaveClass("center");
    expect(within(card as HTMLElement).queryByText(/mecze|meczów/)).toBeNull();
  });

  it("sojusznicy i przeciwnicy trafiają do swoich kolumn", () => {
    render(<Now view={view} clientConnected clientChecked problem={null} />);

    const allies = document.querySelector(".col.with");
    const enemies = document.querySelector(".col.vs");
    // Nazwa gracza jest też w dymku karty, więc szukamy jej w polu nazwy.
    expect(within(allies as HTMLElement).getByText("Zębak#EUNE", { selector: ".name" })).toBeInTheDocument();
    expect(within(enemies as HTMLElement).getByText("Xanter#EUNE", { selector: ".name" })).toBeInTheDocument();
    expect(within(enemies as HTMLElement).queryByText("Zębak#EUNE")).toBeNull();
    expect(within(allies as HTMLElement).getByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();
  });

  // [zgłoszenie 12, pkt 8] Arena: klient nie dzieli graczy na drużyny w trakcie meczu, więc wszyscy
  // stoją w dwóch kolumnach po kolei (użytkownik pierwszy), bez tytułów kolumn.
  it("w Arenie wszyscy gracze stoją w dwóch kolumnach po kolei, bez tytułów", () => {
    const arena: NowView = {
      ...view,
      arena: true,
      allies: [],
      enemies: [
        player("a1", "Dwa", false, false),
        player("a2", "Trzy", false, true),
        player("a3", "Cztery", false, false),
      ],
    };
    const { container } = render(<Now view={arena} clientConnected clientChecked problem={null} />);

    const grid = container.querySelector(".cols.arena");
    expect(grid).not.toBeNull();
    expect(container.querySelector(".col.with")).toBeNull();
    expect(container.querySelector(".col.vs")).toBeNull();
    const names = Array.from(grid?.querySelectorAll(".pcard .name") ?? []).map(
      (name) => name.textContent,
    );
    expect(names).toEqual(["TwojNick#EUNE", "Dwa#EUNE", "Trzy#EUNE", "Cztery#EUNE"]);
    expect(screen.queryByText("Sojusznicy")).toBeNull();
    expect(screen.queryByText("Przeciwnicy")).toBeNull();
  });

  it("ostatni mecz: nazwa od liczby gier dla dzisiejszych, godzina dla starszych z dziś, czas dla wcześniejszych dni", () => {
    // Zgłoszenie 21 (doprecyzowanie Zgłoszenia 9, pkt 10): nazwy od liczby gier — „poprzedni
    // mecz”, „2 mecze temu”, „3 mecze temu” — tylko dla dzisiejszych gier (do 3 gier wstecz);
    // starszy mecz z dziś ma godzinę; mecz z wcześniejszego dnia — czas, jaki minął.
    // Karta liczy „dziś” z prawdziwego zegara, więc zegar testu stoi na ustalonej chwili.
    const now = new Date(2026, 11, 23, 20, 0).getTime();
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(now);
    try {
      const day = 86_400_000;
      const met = (name: string, lastAtMs: number, gamesSinceLast: number): NowPlayer => {
        const lastMatch: MatchLine = { ...history.lastMatch, createdAtMs: lastAtMs, gamesSince: gamesSinceLast };
        return {
          ...player(`id-${name}`, name, false, true),
          summary: { ...history.summary, lastAtMs, gamesSinceLast },
          lastMatch,
          recentMatches: [lastMatch],
        };
      };
      const cards: NowView = {
        ...view,
        enemies: [
          met("Dzis1", new Date(2026, 11, 23, 14, 5).getTime(), 0),
          met("Dzis3", new Date(2026, 11, 23, 12, 0).getTime(), 1),
          met("Dzis4", new Date(2026, 11, 23, 10, 0).getTime(), 2),
          met("Dzis2", new Date(2026, 11, 23, 9, 30).getTime(), 6),
          met("Wczoraj1", now - day, 0),
          met("Wczoraj2", now - day, 1),
          met("Przedwczoraj", now - 2 * day, 2),
          met("Stary", now - 9 * day, 12),
        ],
      };

      render(<Now view={cards} clientConnected clientChecked problem={null} />);

      // Ten sam napis ma dymek karty (lista wspólnych meczów), więc szukamy w polu karty.
      const cell = (name: string) =>
        within(screen.getByText(`${name}#EUNE`, { selector: ".name" }).closest(".pcard") as HTMLElement);
      const value = (name: string, text: string) =>
        expect(cell(name).getByText(text, { selector: ".cell .val" })).toBeInTheDocument();
      value("Dzis1", "poprzedni mecz");
      value("Dzis3", "2 mecze temu");
      value("Dzis4", "3 mecze temu");
      value("Dzis2", "dziś, 09:30");
      value("Wczoraj1", "wczoraj");
      value("Wczoraj2", "wczoraj");
      value("Przedwczoraj", "2 dni temu");
      value("Stary", "9 dni temu");
      // Pole mówi o wspólnym meczu, nie o czasie, jaki minął.
      expect(cell("Dzis1").getByText("poprzedni mecz", { selector: ".cell .val" }).closest(".cell")).toHaveAttribute(
        "data-tip",
        "Ostatni wspólny mecz",
      );
      // Samo „dziś” nie mówi, o który z wielu meczów dnia chodzi.
      expect(screen.queryByText("dziś", { exact: true })).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  // Ekran lobby [spec 2026-12-25]: w fazie lobby i w kolejce zamiast czekania, w fazach przedgry
  // meczu dopóki nie ma kart, a poza tym ekrany stanu i karty meczu wygrywają.
  const lobbyView: LobbyView = {
    queueName: "Chaos",
    capacity: 5,
    members: [
      { puuid: "ja", gameName: "TwojNick", tagLine: "EUNE", iconId: 29, isMe: true, summary: null, lastMatch: null, latestNote: null, recentMatches: [] },
      { puuid: "p1", gameName: "Zębak", tagLine: "EUNE", iconId: 29, isMe: false, summary: null, lastMatch: null, latestNote: null, recentMatches: [] },
    ],
  };

  it("w fazie Lobby pokazuje lobby zamiast czekania", () => {
    render(<Now view={null} clientConnected clientChecked problem={null} phase="Lobby" lobby={lobbyView} />);

    expect(document.querySelector(".lobby")).not.toBeNull();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
  });

  it("w kolejce lobby zostaje z nakładką „Czekam w kolejce”", () => {
    render(<Now view={null} clientConnected clientChecked problem={null} phase="Matchmaking" lobby={lobbyView} />);

    expect(document.querySelector(".lobby")?.getAttribute("data-searching")).toBe("true");
    expect(screen.getByText("Czekam w kolejce")).toBeInTheDocument();
  });

  it("lobby zostaje w fazie ChampSelect, dopóki nie ma kart meczu", () => {
    render(<Now view={null} clientConnected clientChecked problem={null} phase="ChampSelect" lobby={lobbyView} />);

    expect(document.querySelector(".lobby")).not.toBeNull();
    expect(document.querySelector(".lobby")?.getAttribute("data-searching")).toBe("false");
  });

  it("karty meczu i ekrany stanu wygrywają z lobby", () => {
    const first = render(<Now view={null} clientConnected={false} clientChecked problem={null} phase="Lobby" lobby={lobbyView} />);
    expect(document.querySelector(".lobby")).toBeNull();
    expect(screen.getByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    first.unmount();

    render(<Now view={view} clientConnected clientChecked problem={null} phase="ChampSelect" lobby={lobbyView} />);
    expect(document.querySelector(".lobby")).toBeNull();
    expect(screen.getByText("Sojusznicy")).toBeInTheDocument();
  });

  // [zgłoszenie 12, pkt 6] nieudany zapis nie zasłania osób w lobby: błąd jest znacznikiem przy
  // nazwie kolejki. Stan klienta (wyłączony, niedostępny) nadal wygrywa z lobby.
  it("błąd działania z lobby na ekranie zostawia lobby ze znacznikiem błędu", () => {
    const { container } = render(
      <Now
        view={null}
        clientConnected clientChecked
        problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }}
        phase="Lobby"
        lobby={lobbyView}
      />,
    );

    expect(container.querySelector(".lobby")).not.toBeNull();
    expect(screen.queryByText("Coś poszło nie tak")).toBeNull();
    const alert = container.querySelector(".lobby-alert");
    expect(alert).not.toBeNull();
    expect(alert).toHaveAttribute(
      "data-tip",
      "Coś poszło nie tak: Błąd bazy danych: database is locked",
    );
  });

  it("błąd działania w kolejce zostawia nakładkę „Czekam w kolejce” na lobby", () => {
    render(
      <Now
        view={null}
        clientConnected clientChecked
        problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }}
        phase="Matchmaking"
        lobby={lobbyView}
      />,
    );

    expect(document.querySelector(".lobby")?.getAttribute("data-searching")).toBe("true");
    expect(screen.getByText("Czekam w kolejce")).toBeInTheDocument();
  });

  it("klient niedostępny nadal wygrywa z lobby", () => {
    render(
      <Now
        view={null}
        clientConnected clientChecked
        problem={{ kind: "unreachable", text: "Klient League nie odpowiada" }}
        phase="Lobby"
        lobby={lobbyView}
      />,
    );

    expect(document.querySelector(".lobby")).toBeNull();
    expect(screen.getByText("Nie można połączyć się z klientem League")).toBeInTheDocument();
  });

  // Mecz poza zakresem (i stan klienta) nie ustępuje lobby nawet przy błędzie działania: jak przed
  // zgłoszeniem 12 zostaje ekran stanu — tu ekran błędu, który zawsze wygrywał z komunikatem o treningu.
  it("mecz poza zakresem nie ustępuje lobby także przy błędzie działania", () => {
    render(
      <Now
        view={null}
        clientConnected clientChecked
        problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }}
        phase="ChampSelect"
        outside="training"
        lobby={lobbyView}
      />,
    );

    expect(document.querySelector(".lobby")).toBeNull();
    expect(screen.getByText("Coś poszło nie tak")).toBeInTheDocument();
  });

  it("bez lobby w fazie Lobby jest czekanie", () => {
    render(<Now view={null} clientConnected clientChecked problem={null} phase="Lobby" lobby={null} />);

    expect(document.querySelector(".lobby")).toBeNull();
    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
  });

  it("przed pierwszym stanem od rdzenia nie pokazuje lobby, choćby rdzeń je pamiętał", () => {
    render(
      <Now view={null} clientConnected={false} clientChecked problem={null} phase="Lobby" lobby={lobbyView} unknown />,
    );

    expect(document.querySelector(".lobby")).toBeNull();
  });

  it("przed pierwszym stanem od rdzenia nie pokazuje żadnego ekranu stanu", () => {
    // Na starcie „klient wyłączony” by mignęło na ułamek sekundy, zanim przyszedł pierwszy stan.
    render(<Now view={null} clientConnected={false} clientChecked problem={null} unknown />);

    expect(document.querySelector(".now .status")).toBeNull();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
  });

  it("pierwszy rząd karty daje polu czasu więcej miejsca, polom liczbowym mniej", () => {
    // Arkusz czytany z pliku: w środowisku testów import arkusza przez `?raw` jest pusty.
    const nowCss = readFileSync("src/styles/now.css", "utf8");
    expect(nowCss.length).toBeGreaterThan(1000);
    const numeric = nowCss.match(
      /\.now \.row:not\(\.last\) \.cell:nth-child\(2\),\s*\.now \.row:not\(\.last\) \.cell:nth-child\(3\)\s*\{([^}]*)\}/,
    );
    const time = nowCss.match(/\.now \.row:not\(\.last\) \.cell:nth-child\(4\)\s*\{([^}]*)\}/);
    expect(numeric?.[1]).toMatch(/grid-column:\s*span 2/);
    expect(time?.[1]).toMatch(/grid-column:\s*span 5/);
    // Drugi rząd karty bez zmian: cztery równe pola.
    expect(nowCss).toMatch(/\.now \.row \.cell\s*\{[^}]*grid-column:\s*span 3/);
  });

  it("karty mają wysokość swojej treści, a blok kart stoi na środku ekranu", () => {
    // Słowo użytkownika: rozciągnięte okno zostawiało puste miejsce pod „Dodaj notatkę”, a przy
    // mniej niż pięciu osobach w drużynie karty „Gra” rosły sztucznie — mają stałą standardową
    // wysokość i stoją wyśrodkowane od góry i od dołu. Karta nie rozciąga się do wysokości
    // kolumny ani sąsiadów (Arena: dwóch sojuszników wobec sześciu przeciwników), blok kart ma
    // wysokość treści, a niższe okno przewija zamiast ściskać treść.
    const cardsCss = readFileSync("src/styles/cards.css", "utf8");
    expect(cardsCss).toMatch(/:is\(\.now, \.post\) \.cols\s*\{[^}]*flex:\s*0 1 auto/);
    expect(cardsCss).toMatch(/:is\(\.now, \.post\) \.pcard\s*\{[^}]*flex:\s*0 1 auto/);
    // Arena: rzędy po wysokości treści, nie po równym podziale wysokości bloku.
    const nowCss = readFileSync("src/styles/now.css", "utf8");
    expect(nowCss).toMatch(/\.now \.cols\.arena\s*\{[^}]*grid-auto-rows:\s*minmax\(var\(--card-min\), auto\)/);
  });

  it("lobby stoi na środku ekranu, karty rzędu są równe, a dymek znacznika nie tworzy scrollbara", () => {
    // Zgłoszenie 16: lobby wyśrodkowane w pionie (pkt 1); karty rzędu równej wysokości — resztka
    // margin-bottom z ekranu gry robiła z nich karty o 6 px różne (pkt 4); dymek znacznika błędu
    // o szerokości podanej wprost — bez niej kurczył się do szerokości znacznika (16 px), owijał
    // na setki pikseli wysokości i wystawał poza okno jako niewidoczny scrollbar (pkt 3).
    const lobbyCss = readFileSync("src/styles/lobby.css", "utf8");
    expect(lobbyCss).toMatch(/\.app\.now \.lobby\s*\{[^}]*justify-content:\s*safe center/);
    expect(lobbyCss).toMatch(/\.app\.now \.lobby-row \.pcard\s*\{[^}]*margin-bottom:\s*0/);
    expect(lobbyCss).toMatch(/\.lobby-alert::after\s*\{[^}]*width:\s*min\(560px, calc\(100vw - 40px\)\)/);
    // Zgłoszenie 18: karta „Ja” sama w lobby ma wysokość pełnej karty z danymi (pomiar 2026-12-26),
    // nie kurczy się do swojej treści — ale tylko w oknie o stałym rozmiarze. W oknie swobodnym
    // (najniżej 540 px) karta o tej wysokości nie mieści się w miejscu na ekran i lobby by się
    // przewijało: wysokość ma tylko reguła ze znacznikiem stałego okna, a reguła karty bez
    // znacznika własnej wysokości nie ma.
    expect(lobbyCss).toMatch(
      /\.app\.now\[data-fixed-window="true"\] \.pcard\.tall\s*\{[^}]*min-height:\s*519px/,
    );
    expect(lobbyCss.match(/\.app\.now \.pcard\.tall\s*\{([^}]*)\}/)?.[1]).not.toMatch(/min-height/);
  });

  it("w oknie o stałym rozmiarze ekran ma znacznik stałego okna, w swobodnym nie ma go", () => {
    // Zgłoszenie 18: znacznik stałego okna na korzeniu ekranu włącza pełną wysokość karty „Ja”.
    // Reguła pełnej wysokości wzięta z arkusza ma trafiać w kartę lobby tylko przy tym znaczniku;
    // w oknie swobodnym karta ma wysokość swojej treści i lobby się nie przewija.
    const lobbyCss = readFileSync("src/styles/lobby.css", "utf8");
    const fullHeight = lobbyCss.match(
      /\.app\.now\[[^\]]+\] \.pcard\.tall(?=\s*\{[^}]*min-height:\s*519px)/,
    )?.[0];
    expect(fullHeight).toBeDefined();

    const shown = (fixedWindow: boolean) => (
      <Now view={null} clientConnected clientChecked problem={null} phase="Lobby" lobby={lobbyView} fixedWindow={fixedWindow} />
    );
    const { container, rerender } = render(shown(false));
    const mark = () => container.querySelector(".app.now")?.getAttribute("data-fixed-window");
    const card = () => document.querySelector(".lobby .pcard");

    expect(mark()).toBe("false");
    expect(card()?.matches(fullHeight as string)).toBe(false);

    rerender(shown(true));
    expect(mark()).toBe("true");
    expect(card()?.matches(fullHeight as string)).toBe(true);

    rerender(shown(false));
    expect(mark()).toBe("false");
    expect(card()?.matches(fullHeight as string)).toBe(false);
  });
});
