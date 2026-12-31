import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { api } from "./api";
import { postgamePlayer as player } from "./test/fixtures";
import type {
  AppState,
  LobbyView,
  NowView,
  NoteRecord,
  PostgameView,
  SettingsView,
  UpdateProgress,
} from "./types";

const getAppState = vi.mocked(api.getAppState);
const getNow = vi.mocked(api.getNow);
const getPostgame = vi.mocked(api.getPostgame);
const openHistory = vi.mocked(api.openHistory);
const closeHistory = vi.mocked(api.closeHistory);
const postgameActivity = vi.mocked(api.postgameActivity);
const postgameEditing = vi.mocked(api.postgameEditing);
const restart = vi.mocked(api.restart);
const getLobby = vi.mocked(api.getLobby);
const saveNote = vi.mocked(api.saveNote);
const deleteNote = vi.mocked(api.deleteNote);
const onWindowSize = vi.mocked(api.onWindowSize);
const getSettings = vi.mocked(api.getSettings);

const idle: AppState = { clientConnected: true, clientChecked: true, phase: "Lobby", view: "now", setupDone: true, demo: true, problem: null, gameId: null, inProgressGameId: null, wakeOnGame: false, outside: null };
const settings: SettingsView = {
  autostart: true,
  checkUpdates: true,
  dataDir: "C:\\Gry\\dane",
  setupDone: true,
  language: "pl",
  wakeOnGame: false,
  soundOnKnownPlayer: false,
  windowSize: null,
  windowSizes: [],
  version: "0.1.0",
};
const nowView: NowView = {
  gameId: 2,
  queueName: "ARAM",
  arena: false,
  me: { puuid: "ja", gameName: "TwojNick", tagLine: "EUNE", championId: 4, isAlly: true, summary: null, lastMatch: null, latestNote: null, recentMatches: [] },
  allies: [],
  enemies: [],
};
const postgameView: PostgameView = {
  gameId: 3,
  queueName: "ARAM",
  ownerWin: true,
  durationS: 1500,
  me: { ...player("ja", true), gameName: "TwojNick", kills: 7, deaths: 4, assists: 22 },
  players: [player("p1", true)],
};

/** Handlery zarejestrowane przez aplikację — testy „wysyłają” nimi zdarzenia rdzenia. */
const emit: {
  state: (state: AppState) => void;
  now: (view: NowView | null) => void;
  postgame: (view: PostgameView | null) => void;
  lobby: (view: LobbyView | null) => void;
  settings: () => void;
  updateProgress: (step: UpdateProgress) => void;
  updateFailed: (text: string) => void;
} = {
  state: () => {},
  now: () => {},
  postgame: () => {},
  lobby: () => {},
  settings: () => {},
  updateProgress: () => {},
  updateFailed: () => {},
};

describe("App", () => {
  beforeEach(() => {
    getSettings.mockReset().mockResolvedValue(settings);
    getAppState.mockReset().mockResolvedValue(idle);
    getNow.mockReset().mockResolvedValue(null);
    getPostgame.mockReset().mockResolvedValue(null);
    getLobby.mockReset().mockResolvedValue(null);
    openHistory.mockReset().mockResolvedValue(undefined);
    closeHistory.mockReset().mockResolvedValue(undefined);
    postgameActivity.mockReset().mockResolvedValue(undefined);
    postgameEditing.mockReset().mockResolvedValue(undefined);
    saveNote.mockReset().mockImplementation(
      async (puuid, gameId, text): Promise<NoteRecord> => ({ id: 1, puuid, gameId, text, createdAtMs: 1, updatedAtMs: 2 }),
    );
    deleteNote.mockReset().mockResolvedValue(true);
    vi.mocked(api.onAppState).mockImplementation(async (handler) => {
      emit.state = handler;
      return () => {};
    });
    vi.mocked(api.onNow).mockImplementation(async (handler) => {
      // Rdzeń wysyła po imporcie kopii puste zdarzenie (null), choć typ w api.ts mówi o widoku.
      emit.now = (view) => handler(view as NowView);
      return () => {};
    });
    vi.mocked(api.onPostgame).mockImplementation(async (handler) => {
      emit.postgame = (view) => handler(view as PostgameView);
      return () => {};
    });
    vi.mocked(api.onLobby).mockImplementation(async (handler) => {
      emit.lobby = handler;
      return () => {};
    });
    vi.mocked(api.onOpenSettings).mockImplementation(async (handler) => {
      emit.settings = handler;
      return () => {};
    });
    vi.mocked(api.onUpdateProgress).mockImplementation(async (handler) => {
      emit.updateProgress = handler;
      return () => {};
    });
    vi.mocked(api.onUpdateFailed).mockImplementation(async (handler) => {
      emit.updateFailed = handler;
      return () => {};
    });
    onWindowSize.mockReset().mockImplementation(async () => () => {});
  });

  it("pasek okna przełącza ekran gry i ustawienia", async () => {
    render(<App />);
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    expect(await screen.findByRole("region", { name: "Ustawienia" })).toBeInTheDocument();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();

    await userEvent.click(screen.getByRole("button", { name: "Gra" }));
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Ustawienia" })).toBeNull();
  });

  it("faza kolejki od rdzenia zamienia czekanie na „Czekam w kolejce”", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");

    emit.state({ ...idle, phase: "Matchmaking" });
    expect(await screen.findByText("Czekam w kolejce")).toBeInTheDocument();

    // Mecz znaleziony i czekający na zaakceptowanie to nadal kolejka.
    emit.state({ ...idle, phase: "ReadyCheck" });
    await waitFor(() => expect(screen.getByText("Czekam w kolejce")).toBeInTheDocument());

    emit.state({ ...idle, phase: "Lobby" });
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
  });

  it("trening u klienta: ekran mówi, że go nie zapisuje, i wraca do czekania po nim", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");

    emit.state({ ...idle, phase: "ChampSelect", outside: "training" });
    expect(await screen.findByText("Nie zapisuję treningu")).toBeInTheDocument();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();

    emit.state({ ...idle, phase: "Lobby" });
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("Nie zapisuję treningu")).toBeNull();
  });

  it("zakładki są rozłączne: z ustawień „Historia” pokazuje historię, ponowne kliknięcie aktywnej nic nie robi", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");

    // Aktywna zakładka nie przełącza się sama sobą.
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    expect(await screen.findByRole("region", { name: "Ustawienia" })).toBeInTheDocument();

    // „Historia” przy otwartych ustawieniach pokazuje historię i zamyka ustawienia.
    await userEvent.click(screen.getByRole("button", { name: "Historia" }));
    expect(openHistory).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByRole("region", { name: "Ustawienia" })).toBeNull());

    // Rdzeń potwierdza otwarcie historii stanem aplikacji.
    await act(async () => {
      emit.state({ ...idle, view: "history" });
    });
    expect(screen.getByRole("button", { name: "Historia" })).toHaveClass("on");
    // Otwarcie ustawień zamknęło historię pod spodem — to było jedyne wcześniejsze wywołanie.
    closeHistory.mockClear();
    await userEvent.click(screen.getByRole("button", { name: "Historia" }));
    expect(closeHistory).not.toHaveBeenCalled();
    expect(openHistory).toHaveBeenCalledTimes(1);

    // „Gra” wraca do ekranu gry.
    await userEvent.click(screen.getByRole("button", { name: "Gra" }));
    expect(closeHistory).toHaveBeenCalledTimes(1);
    await act(async () => {
      emit.state({ ...idle, view: "now" });
    });
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
  });

  it("przy włączonej opcji „Pokaż okno aplikacji po wykryciu gry” start gry zamyka ustawienia i wraca do ekranu gry", async () => {
    getAppState.mockResolvedValue({ ...idle, wakeOnGame: true });
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });

    await act(async () => {
      emit.state({ ...idle, phase: "ChampSelect", gameId: 2, wakeOnGame: true });
      emit.now(nowView);
    });

    await waitFor(() => expect(screen.queryByRole("region", { name: "Ustawienia" })).toBeNull());
    expect(await screen.findByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();
  });

  it("bez opcji „Pokaż okno aplikacji po wykryciu gry” start gry nie zamyka ustawień", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });

    await act(async () => {
      emit.state({ ...idle, phase: "ChampSelect", gameId: 2 });
      emit.now(nowView);
    });

    // Mecz jest znany aplikacji, a użytkownik zostaje tam, gdzie był.
    await waitFor(() => expect(getNow).toHaveBeenCalled());
    expect(screen.getByRole("region", { name: "Ustawienia" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveClass("on");
  });

  it("niezapisana notatka z „Koniec gry” jest zapisywana przy przejściu do ustawień", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame" });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    const input = screen.getByPlaceholderText("Dodaj notatkę do tego meczu");
    await userEvent.type(input, "Notatka przed ustawieniami");
    expect(saveNote).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 3, "Notatka przed ustawieniami"));
    expect(await screen.findByRole("region", { name: "Ustawienia" })).toBeInTheDocument();
  });

  it("wejście do kolejki kończy „Koniec gry”: zostaje ekran „Czekam w kolejce”", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame" });
    render(<App />);
    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();

    await act(async () => {
      emit.state({ ...idle, view: "now", gameId: null, phase: "Matchmaking" });
    });

    expect(await screen.findByText("Czekam w kolejce")).toBeInTheDocument();
    expect(screen.queryByTestId("note-add-p1")).toBeNull();
  });

  it("akcja przy polu notatki na „Koniec gry” zgłasza rdzeniowi aktywność — najwyżej raz na pół sekundy", async () => {
    // Zgłoszenie 9, pkt 8: zegar bezczynności „Koniec gry” startuje od nowa przy akcji gracza
    // (otwarcie pola, wpisywanie). Sygnały idą w gęstym szeregu, więc rdzeń dostaje jeden; zegar
    // dławienia jest zegarem wydajności (nie systemowym), żeby cofnięcie czasu nie wyciszyło sygnałów.
    // Zegar wydajności jak na stronie po chwili działania (nie zero: 0 − 0 < 500 ms zdlawiłoby
    // pierwszy sygnał). Atrapa jest zdejmowana w `finally`, żeby nie przechodzić do kolejnych testów.
    const clock = vi.spyOn(performance, "now").mockReturnValue(10_000);
    try {
      getPostgame.mockResolvedValue(postgameView);
      getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
      render(<App />);
      await userEvent.click(await screen.findByTestId("note-add-p1"));
      await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "Notatka");

      expect(postgameActivity).toHaveBeenCalledTimes(1);

      // Pół sekundy później kolejny wpis przechodzi; krócej — nie.
      clock.mockReturnValue(10_400);
      await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "!");
      expect(postgameActivity).toHaveBeenCalledTimes(1);
      clock.mockReturnValue(10_600);
      await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "?");
      expect(postgameActivity).toHaveBeenCalledTimes(2);
    } finally {
      clock.mockRestore();
    }
  });

  it("otwarte pole notatki wstrzymuje w rdzeniu zegar bezczynności „Koniec gry”, zamknięte puszcza go od nowa", async () => {
    // Słowa użytkownika z 2026-12-23: „gdy otworzono edytor, resetuj zegar i startuj dopiero po
    // zapisaniu” — ktoś otwiera pole i myśli dłużej niż 30 s: ekran zostaje.
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    expect(postgameEditing).toHaveBeenLastCalledWith(true);

    await userEvent.keyboard("{Escape}");
    expect(postgameEditing).toHaveBeenLastCalledWith(false);
  });

  it("powrót z ustawień na „Koniec gry” liczy się jako akcja gracza: zegar startuje od nowa", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await screen.findByTestId("note-add-p1");
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });
    postgameActivity.mockClear();

    await userEvent.click(screen.getByRole("button", { name: "Gra" }));

    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();
    expect(postgameActivity).toHaveBeenCalledTimes(1);
  });

  it("Esc z ustawień nad „Koniec gry” też liczy się jako akcja gracza: zegar startuje od nowa", async () => {
    // Trzecia recenzja: restart był tylko przy kliknięciu zakładki „Gra”, a Esc — druga droga
    // powrotu — wracał bez sygnału i ekran znikał zaraz po powrocie.
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await screen.findByTestId("note-add-p1");
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });
    postgameActivity.mockClear();

    await userEvent.keyboard("{Escape}");

    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();
    expect(postgameActivity).toHaveBeenCalledTimes(1);
    // Zamknięcie ustawień nie zamyka „Historii”, której nie było.
    expect(closeHistory).not.toHaveBeenCalled();
  });

  it("Esc z ustawień otwartych nad „Historią” zamyka tylko ustawienia", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await act(async () => {
      emit.state({ ...idle, view: "history" });
    });
    await screen.findByPlaceholderText("Szukaj gracza");
    // Kliknięcie zakładki „Ustawienia” przy otwartej „Historii” zamyka ją po stronie rdzenia —
    // to jedno wywołanie jest poprawne; samo Esc niczego więcej zamykać nie może.
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });
    const closedByTab = closeHistory.mock.calls.length;

    await userEvent.keyboard("{Escape}");

    expect(screen.queryByRole("region", { name: "Ustawienia" })).toBeNull();
    expect(screen.getByPlaceholderText("Szukaj gracza")).toBeInTheDocument();
    expect(closeHistory.mock.calls.length).toBe(closedByTab);
    expect(postgameActivity).not.toHaveBeenCalled();
  });

  it("pole notatki otwarte w chwili przejścia do ustawień jest zgłaszane rdzeniowi jako zamknięte", async () => {
    // Trzecia recenzja: wstrzymanie zegara nie może przeżyć edytora — pole znika razem z ekranem,
    // więc rdzeń ma liczyć dalej tak jak przy każdej innej wizycie w ustawieniach.
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    expect(postgameEditing).toHaveBeenLastCalledWith(true);

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });

    expect(postgameEditing).toHaveBeenLastCalledWith(false);
  });

  it("pierwsza akcja zaraz po wczytaniu strony też zgłasza aktywność", async () => {
    // Zegar wydajności strony zaczyna się od zera: pierwszy sygnał nie może być przez to zdlawiony.
    const clock = vi.spyOn(performance, "now").mockReturnValue(0);
    try {
      getPostgame.mockResolvedValue(postgameView);
      getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
      render(<App />);
      await userEvent.click(await screen.findByTestId("note-add-p1"));

      expect(postgameActivity).toHaveBeenCalledTimes(1);
    } finally {
      clock.mockRestore();
    }
  });

  it("klient wyłączony na dłużej: „Koniec gry” ustępuje ekranowi klienta, a szkic notatki zostaje zapisany", async () => {
    // Zgłoszenie 9, pkt 15: rdzeń zdejmuje mecz z ekranu dopiero, gdy klienta nie ma od dwóch
    // tyknięć; wcześniej gaśnie tylko kropka.
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "Szkic przed wyłączeniem klienta");

    await act(async () => {
      emit.state({ ...idle, view: "postgame", gameId: 3, clientConnected: false, phase: null });
    });
    expect(screen.getByRole("textbox")).toBeInTheDocument();

    await act(async () => {
      emit.state({ ...idle, view: "now", gameId: null, clientConnected: false, phase: null });
    });

    expect(await screen.findByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 3, "Szkic przed wyłączeniem klienta"));
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("klient wyłączony na dłużej: karty meczu ustępują ekranowi klienta", async () => {
    getAppState.mockResolvedValue({ ...idle, phase: "InProgress", gameId: 2 });
    getNow.mockResolvedValue(nowView);
    render(<App />);
    expect(await screen.findByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();

    // Krótkie zniknięcie klienta: karty zostają.
    await act(async () => {
      emit.state({ ...idle, phase: null, gameId: 2, clientConnected: false });
    });
    expect(screen.getByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();

    // Dłuższe: rdzeń zdejmuje mecz i zostaje ekran stanu.
    await act(async () => {
      emit.state({ ...idle, phase: null, gameId: null, clientConnected: false });
    });

    expect(await screen.findByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    expect(screen.queryByText("TwojNick#EUNE", { selector: ".name" })).toBeNull();
  });

  it("unik meczu w wyborze postaci zbiera karty z ekranu „Teraz”", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await act(async () => {
      emit.state({ ...idle, phase: "ChampSelect", gameId: 2 });
      emit.now(nowView);
    });
    expect(await screen.findByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();

    // Rdzeń zapomina mecz: stan bez bieżącego meczu czyści karty, choć żadne nowe „now” nie przyszło.
    await act(async () => {
      emit.state({ ...idle, phase: "Lobby", gameId: null });
    });
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("TwojNick#EUNE", { selector: ".name" })).toBeNull();
  });

  it("karty zostają, gdy stan bez meczu przyszedł przed widokiem „Teraz”; unik po widoku je zbiera", async () => {
    // Czyszczenie kart zapada w chwili zdarzenia, w kolejności zdarzeń (f99cee9). Sam wyścig —
    // efekt reakcji na stan, który na wolnej maszynie wypada później i zbiera karty z nowszego
    // zdarzenia — nie da się wyrazić w Testing Library, bo render i efekty zawsze idą w jednym
    // `act`; ten test pilnuje zachowania, które po poprawce ma być widoczne.
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");

    await act(async () => {
      emit.state({ ...idle, phase: "Lobby", gameId: null });
      emit.state({ ...idle, phase: "ChampSelect", gameId: 2 });
      emit.now(nowView);
    });
    expect(await screen.findByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();

    // Unik po widoku „Teraz”: nowszy stan bez meczu zbiera karty.
    await act(async () => {
      emit.state({ ...idle, phase: "Lobby", gameId: null });
    });
    await waitFor(() => expect(screen.queryByText("TwojNick#EUNE", { selector: ".name" })).toBeNull());
  });

  it("przed pierwszym stanem od rdzenia nie miga „Klient League nie jest uruchomiony”", () => {
    // Stan od rdzenia nie przyszedł: nie wiadomo jeszcze, czy klient działa, więc żaden ekran
    // stanu nie pasuje (inaczej na starcie mignęłoby „klient wyłączony” z przekreślonym znakiem).
    getAppState.mockReturnValue(new Promise(() => {}));

    render(<App />);

    expect(document.querySelector(".status")).toBeNull();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
  });

  it("stan neutralny na starcie pokazuje czekanie, a po połączeniu przechodzi w stan połączony", async () => {
    getAppState.mockResolvedValue({ ...idle, clientConnected: false, clientChecked: false, phase: null });
    render(<App />);

    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
    expect(document.querySelector(".status.off")).toBeNull();

    await act(async () => {
      emit.state({ ...idle, clientConnected: true, clientChecked: true, phase: "Lobby" });
    });
    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(document.querySelector(".status.waiting")).not.toBeNull();
    expect(document.querySelector(".status.off")).toBeNull();
  });

  it("stan sprzed subskrypcji: bez meczu nie pokazuje zapamiętanych kart, z meczem — pokazuje", async () => {
    // Po uniku rdzeń pamięta ostatni widok „Teraz”, a stan mówi, że meczu nie ma.
    getAppState.mockResolvedValue({ ...idle, gameId: null });
    getNow.mockResolvedValue(nowView);
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await waitFor(() => expect(getNow).toHaveBeenCalled());
    expect(screen.queryByText("TwojNick#EUNE", { selector: ".name" })).toBeNull();

    // Stan z meczem i jego widok sprzed subskrypcji: karty od razu.
    cleanup();
    getAppState.mockResolvedValue({ ...idle, phase: "ChampSelect", gameId: 2 });
    render(<App />);
    expect(await screen.findByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();
  });

  it("zdarzenie lobby pokazuje ekran lobby, puste zdarzenie wraca do czekania", async () => {
    // Spec 2026-12-25: rdzeń wysyła lobby, gdy klient je ma, i pusty obraz, gdy go nie ma.
    const lobby: LobbyView = {
      queueName: "Chaos",
      capacity: 5,
      members: [
        { puuid: "ja", gameName: "TwojNick", tagLine: "EUNE", iconId: 29, isMe: true, summary: null, lastMatch: null, latestNote: null, recentMatches: [] },
        { puuid: "p1", gameName: "Zębak", tagLine: "EUNE", iconId: 29, isMe: false, summary: null, lastMatch: null, latestNote: null, recentMatches: [] },
      ],
    };
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");

    await act(async () => {
      emit.lobby(lobby);
    });
    expect(document.querySelector(".lobby")).not.toBeNull();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();

    await act(async () => {
      emit.lobby(null);
    });
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
  });

  it("„Restartuj” zapisuje niezapisany szkic notatki i restartuje program raz", async () => {
    // Zgłoszenie 9, pkt 1: jak przy każdej zmianie ekranu [D20] — tekst z pola nie przepada.
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "Notatka przed restartem");
    restart.mockClear();

    await userEvent.click(screen.getByRole("button", { name: "Restartuj" }));

    await waitFor(() => expect(restart).toHaveBeenCalledTimes(1));
    // Zapis kończy się, zanim program dostaje polecenie restartu.
    expect(saveNote).toHaveBeenCalledWith("p1", 3, "Notatka przed restartem");
  });

  it("gdy zapis szkicu się nie uda, „Restartuj” nie restartuje i zostawia szkic", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "Szkic do zapisania");
    saveNote.mockRejectedValueOnce("Baza jest zajęta");
    restart.mockClear();

    await userEvent.click(screen.getByRole("button", { name: "Restartuj" }));

    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 3, "Szkic do zapisania"));
    expect(restart).not.toHaveBeenCalled();
    expect(screen.getByPlaceholderText("Dodaj notatkę do tego meczu")).toHaveValue("Szkic do zapisania");
  });

  it("lobby zapamiętane przez rdzeń pokazuje się od razu po starcie interfejsu", async () => {
    // Stan sprzed subskrypcji: rdzeń pamięta lobby, interfejs pyta o nie przy starcie (także po
    // przeładowaniu w budowaniu deweloperskim).
    getLobby.mockResolvedValue({
      queueName: "Chaos",
      capacity: 5,
      members: [
        { puuid: "ja", gameName: "TwojNick", tagLine: "EUNE", iconId: 29, isMe: true, summary: null, lastMatch: null, latestNote: null, recentMatches: [] },
      ],
    });
    render(<App />);

    await waitFor(() => expect(document.querySelector(".lobby")).not.toBeNull());
    expect(screen.getByText("1/5")).toBeInTheDocument();
  });

  it("podwójne kliknięcie „Restartuj” restartuje program raz", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");

    await userEvent.dblClick(screen.getByRole("button", { name: "Restartuj" }));

    await waitFor(() => expect(restart).toHaveBeenCalledTimes(1));
    expect(restart).toHaveBeenCalledTimes(1);
  });

  it("ustawienia nie kończą ekranu „Koniec gry”", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await screen.findByTestId("note-add-p1");

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    expect(await screen.findByRole("region", { name: "Ustawienia" })).toBeInTheDocument();
    // Zamknięcie historii, której nie było, kończyłoby ekran „Koniec gry”.
    expect(closeHistory).not.toHaveBeenCalled();

    await userEvent.keyboard("{Escape}");

    expect(screen.queryByRole("region", { name: "Ustawienia" })).toBeNull();
    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();
  });

  it("po zapisaniu szkicu powrót do „Koniec gry” pokazuje zapisaną notatkę", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "Notatka przed ustawieniami");
    getPostgame.mockResolvedValue({
      ...postgameView,
      players: [
        {
          ...player("p1", true),
          note: { id: 5, puuid: "p1", gameId: 3, text: "Notatka przed ustawieniami", createdAtMs: 1, updatedAtMs: 2 },
        },
      ],
    });

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 3, "Notatka przed ustawieniami"));
    await userEvent.click(screen.getByRole("button", { name: "Gra" }));

    expect(await screen.findByText("📝 „Notatka przed ustawieniami”")).toBeInTheDocument();
  });

  it("„Historia” otwarta z zasobnika jest widoczna, także gdy były otwarte ustawienia", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });

    // Menu zasobnika: rdzeń otwiera historię.
    await act(async () => {
      emit.state({ ...idle, view: "history" });
    });

    expect(await screen.findByPlaceholderText("Szukaj gracza")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Ustawienia" })).toBeNull();
    expect(screen.getByRole("button", { name: "Historia" })).toHaveClass("on");
  });

  it("ustawienia otwarte nad „Historią” zostają przy kolejnym stanie aplikacji", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await act(async () => {
      emit.state({ ...idle, view: "history" });
    });
    await screen.findByPlaceholderText("Szukaj gracza");
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });

    // Nowy mecz przy wyłączonej opcji „Pokaż okno aplikacji po wykryciu gry”: rdzeń zostaje na
    // „Historii” i wysyła nowy stan.
    await act(async () => {
      emit.state({ ...idle, view: "history", phase: "ChampSelect", gameId: 2 });
    });

    expect(screen.getByRole("region", { name: "Ustawienia" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveClass("on");
  });

  it("ekranu pierwszego uruchomienia nie da się opuścić paskiem okna", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await act(async () => {
      emit.state({ ...idle, view: "setup", setupDone: false, gameId: null });
    });

    await userEvent.click(screen.getByRole("button", { name: "Historia" }));
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await act(async () => {
      emit.settings();
    });

    expect(openHistory).not.toHaveBeenCalled();
    expect(closeHistory).not.toHaveBeenCalled();
    expect(screen.queryByRole("region", { name: "Ustawienia" })).toBeNull();
    await act(async () => {
      emit.state({ ...idle, view: "now" });
    });
  });

  it("powrót do pierwszego uruchomienia zbiera karty i ekran „Koniec gry”", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await act(async () => {
      emit.state({ ...idle, phase: "ChampSelect", gameId: 2 });
      emit.now(nowView);
    });
    expect(await screen.findByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();

    // „Usuń wszystkie dane”: baza jest pusta, rdzeń wraca do pierwszego uruchomienia.
    await act(async () => {
      emit.state({ ...idle, view: "setup", setupDone: false, gameId: 2 });
    });

    expect(screen.queryByText("TwojNick#EUNE", { selector: ".name" })).toBeNull();
    await act(async () => {
      emit.state({ ...idle, view: "now" });
    });
  });

  it("„Ustawienia” z zasobnika otwierają zakładkę ustawień", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");

    await act(async () => {
      emit.settings();
    });

    expect(await screen.findByRole("region", { name: "Ustawienia" })).toBeInTheDocument();
  });
  it("przy stałym rozmiarze okna nie ma przycisku maksymalizacji; wraca, gdy okno znów jest swobodne", async () => {
    const { unmount } = render(<App fixedWindow />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Minimalizuj" })).toBeInTheDocument());
    expect(screen.queryByRole("button", { name: "Maksymalizuj" })).toBeNull();
    // Ten sam stan idzie na ekran „Teraz”: znacznik stałego okna włącza pełną wysokość karty lobby.
    const fixedMark = () => document.querySelector(".app.now")?.getAttribute("data-fixed-window");
    expect(fixedMark()).toBe("true");

    await act(async () => {
      onWindowSize.mock.calls[0]?.[0](null);
    });

    expect(screen.getByRole("button", { name: "Maksymalizuj" })).toBeInTheDocument();
    expect(fixedMark()).toBe("false");

    // Rdzeń wybrał rozmiar mieszczący się na monitorze: okno znów jest stałe.
    await act(async () => {
      onWindowSize.mock.calls[0]?.[0]("1344x840");
    });

    expect(fixedMark()).toBe("true");
    unmount();
  });

  it("przy nieznanym stałym oknie przycisk maksymalizacji pojawia się tylko po potwierdzeniu swobodnego okna", async () => {
    // Poprawka 0.2.4: getSettings padło w main.tsx (fixedWindowKnown=false) — przycisk startuje
    // ukryty i nie pojawia się po nieudanym ponownym odczycie ani przy stałym rozmiarze.
    getSettings.mockRejectedValueOnce("brak ustawień");
    const failed = render(<App fixedWindowKnown={false} />);
    await waitFor(() => expect(getSettings).toHaveBeenCalledTimes(1));
    expect(screen.queryByRole("button", { name: "Maksymalizuj" })).toBeNull();
    expect(document.querySelector(".app.now")?.getAttribute("data-fixed-window")).toBe("true");
    failed.unmount();

    getSettings.mockResolvedValueOnce({ ...settings, windowSize: "1344x840" });
    const fixed = render(<App fixedWindowKnown={false} />);
    await waitFor(() => expect(getSettings).toHaveBeenCalledTimes(2));
    expect(screen.queryByRole("button", { name: "Maksymalizuj" })).toBeNull();
    fixed.unmount();

    getSettings.mockResolvedValueOnce({ ...settings, windowSize: null });
    render(<App fixedWindowKnown={false} />);
    expect(await screen.findByRole("button", { name: "Maksymalizuj" })).toBeInTheDocument();
  });

  it("postęp i błąd aktualizacji przychodzą zdarzeniami do App i są widoczne w ustawieniach", async () => {
    render(<App />);
    await screen.findByText("Czekam na rozpoczęcie gry");
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });

    await act(async () => {
      emit.updateProgress({ stage: "downloading", detail: 42 });
    });
    expect(screen.getByText("Pobieranie… 42%")).toBeInTheDocument();

    // Błąd aktualizacji, który przyszedł po wyjściu z ustawień, czeka na ponowne otwarcie.
    await userEvent.keyboard("{Escape}");
    await act(async () => {
      emit.updateFailed("podpis nie pasuje do pobranego pliku");
    });
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("podpis nie pasuje");
  });

  it("puste zdarzenia po imporcie kopii czyszczą widoki „Teraz” i „Koniec gry”", async () => {
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    getPostgame.mockResolvedValue(postgameView);
    render(<App />);
    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();

    await act(async () => {
      emit.state({ ...idle, view: "now", gameId: 2 });
      emit.now(nowView);
    });
    expect(await screen.findByText("TwojNick#EUNE", { selector: ".name" })).toBeInTheDocument();

    // Import kopii: stan bez meczu sam czyści karty „Teraz”, a rdzeń wysyła też puste widoki.
    await act(async () => {
      emit.state({ ...idle, view: "now", gameId: null });
    });
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("TwojNick#EUNE", { selector: ".name" })).toBeNull();

    await act(async () => {
      emit.now(null);
      emit.postgame(null);
      emit.lobby(null);
    });

    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("TwojNick#EUNE", { selector: ".name" })).toBeNull();
    expect(screen.queryByTestId("note-add-p1")).toBeNull();

    // Powrót na „Koniec gry” bez nowych danych nie pokazuje starych kart.
    await act(async () => {
      emit.state({ ...idle, view: "postgame", gameId: null });
    });
    expect(await screen.findByText("Przygotowuję dane meczu…")).toBeInTheDocument();
    expect(screen.queryByTestId("note-add-p1")).toBeNull();
  });

  it("zapisana notatka zostaje na karcie po wejściu w ustawienia i powrocie", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "zapisana");
    await userEvent.click(screen.getByRole("button", { name: "Zapisz" }));
    expect(await screen.findByText("📝 „zapisana”")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });
    await userEvent.click(screen.getByRole("button", { name: "Gra" }));

    expect(await screen.findByText("📝 „zapisana”")).toBeInTheDocument();
    expect(screen.queryByTestId("note-add-p1")).toBeNull();
  });

  it("usunięta notatka nie wraca na karcie po wejściu w ustawienia i powrocie", async () => {
    const withNote: PostgameView = {
      ...postgameView,
      players: [
        player("p1", true, {
          note: { id: 5, puuid: "p1", gameId: 3, text: "stara", createdAtMs: 1, updatedAtMs: 2 },
        }),
      ],
    };
    getPostgame.mockResolvedValue(withNote);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Edytuj" }));
    await userEvent.click(screen.getByRole("button", { name: "Usuń" }));
    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });
    await userEvent.click(screen.getByRole("button", { name: "Gra" }));

    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();
    expect(screen.queryByText("📝 „stara”")).toBeNull();
  });

  it("szkic z nieudanego zapisu starego meczu nie trafia do nowego „Koniec gry” ani pod nowe gameId", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "draft3");
    saveNote.mockClear();
    saveNote.mockRejectedValueOnce("Baza jest zajęta");

    // Wyjście ze starego meczu: nieudany zapis zostawia szkic, ale ekran przechodzi dalej.
    await act(async () => {
      emit.state({ ...idle, view: "now", gameId: null });
    });
    expect(await screen.findByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(saveNote).toHaveBeenCalledWith("p1", 3, "draft3");

    // Nowy mecz (gameId 5) z tym samym graczem: stary szkic nie może się pokazać ani zapisać pod 5.
    const nextGame: PostgameView = { ...postgameView, gameId: 5, players: [player("p1", true)] };
    getPostgame.mockResolvedValue(nextGame);
    await act(async () => {
      emit.state({ ...idle, view: "postgame", gameId: 5 });
      emit.postgame(nextGame);
    });
    expect(await screen.findByTestId("note-add-p1")).toBeInTheDocument();
    await userEvent.click(screen.getByTestId("note-add-p1"));
    expect(screen.getByPlaceholderText("Dodaj notatkę do tego meczu")).toHaveValue("");
    expect(saveNote.mock.calls.some(([, gameId, text]) => gameId === 5 && text === "draft3")).toBe(false);

    // Wyjście z nowego meczu nie zapisuje starego szkicu pod nowym gameId.
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await screen.findByRole("region", { name: "Ustawienia" });
    expect(saveNote.mock.calls.every(([, gameId, text]) => !(gameId === 5 && text === "draft3"))).toBe(true);
  });

  it("po nieudanym zapisie szkicu przy wyjściu do ustawień szkic wraca po powrocie do „Koniec gry”", async () => {
    getPostgame.mockResolvedValue(postgameView);
    getAppState.mockResolvedValue({ ...idle, view: "postgame", gameId: 3 });
    render(<App />);
    await userEvent.click(await screen.findByTestId("note-add-p1"));
    await userEvent.type(screen.getByPlaceholderText("Dodaj notatkę do tego meczu"), "szkic do zachowania");
    saveNote.mockRejectedValue("Baza jest zajęta");

    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    await waitFor(() => expect(saveNote).toHaveBeenCalledWith("p1", 3, "szkic do zachowania"));
    await userEvent.click(screen.getByRole("button", { name: "Gra" }));

    await userEvent.click(await screen.findByTestId("note-add-p1"));
    expect(screen.getByPlaceholderText("Dodaj notatkę do tego meczu")).toHaveValue("szkic do zachowania");
  });
});

