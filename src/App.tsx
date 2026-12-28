import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { History } from "./components/History";
import { Now } from "./components/Now";
import { Postgame } from "./components/Postgame";
import { Settings } from "./components/Settings";
import { Setup } from "./components/Setup";
import { TopBar } from "./components/TopBar";
import { dirtyNotes } from "./lib/notes";
import type { MatchDraft } from "./lib/notes";
import type {
  AppState,
  LobbyView,
  NoteRecord,
  NowView,
  PostgameView,
  Tab,
  UpdateProgress,
  View,
} from "./types";
import "./styles/base.css";
import "./styles/cards.css";
import "./styles/now.css";
import "./styles/lobby.css";
import "./styles/postgame.css";
import "./styles/history.css";
import "./styles/settings.css";

/** Ekran pokazywany w danym momencie: widok z rdzenia albo zakładka ustawień. */
type Screen = View | "settings";

/** Fazy, w których mecz trwa — te same, co `commands::player_page` wyklucza z „ile gier temu”.
 *  Wiersz Historii dostaje wtedy godzinę zamiast „N mecze temu” [recenzja 0.2.0..0.2.3]. */
const IN_PROGRESS_PHASES = ["ChampSelect", "GameStart", "InProgress", "Reconnect"];

function inProgressGameId(state: AppState | null): number | null {
  return state?.gameId != null && IN_PROGRESS_PHASES.includes(state.phase ?? "")
    ? state.gameId
    : null;
}

/** Tożsamość problemu z rdzenia: nowy Problem odblokowuje „Restartuj”, stary przy pierwszym
 *  zdarzeniu stanu — nie [recenzja przedwydaniowa]. */
function problemKey(problem: AppState["problem"]): string | null {
  return problem ? `${problem.kind}:${problem.text}` : null;
}

export default function App({
  fixedWindow = false,
  fixedWindowKnown = true,
}: {
  fixedWindow?: boolean;
  /** `false`, gdy ustawienia nie wczytały się przy starcie — okno jest wtedy pytane od nowa. */
  fixedWindowKnown?: boolean;
}) {
  const [appState, setAppState] = useState<AppState | null>(null);
  // Stały rozmiar okna [zgłoszenie 15, pkt 2]: wtedy nie ma przycisku maksymalizacji. Stan startowy
  // pochodzi z ustawień wczytanych przed pierwszym ekranem, zmiany zgłasza rdzeń zdarzeniem.
  const [canMaximize, setCanMaximize] = useState(!fixedWindow);
  // Błąd odczytu ustawień przy starcie nie może pokazać „Maksymalizuj” na zablokowanym oknie
  // [recenzja pełna]: wtedy pytamy ustawienia jeszcze raz.
  useEffect(() => {
    if (fixedWindowKnown) return;
    api
      .getSettings()
      .then((settings) => setCanMaximize(settings.windowSize === null))
      .catch(() => {});
  }, [fixedWindowKnown]);
  const [now, setNow] = useState<NowView | null>(null);
  const [postgame, setPostgame] = useState<PostgameView | null>(null);
  // Lobby klienta [spec 2026-12-25]: rdzeń wysyła jego obraz, gdy klient lobby ma, i pusty, gdy go nie ma.
  const [lobby, setLobby] = useState<LobbyView | null>(null);
  // Ekran pokazywany z opóźnieniem względem stanu, gdy trzeba najpierw zapisać notatki [D20].
  const [shown, setShown] = useState<Screen>("now");
  // Zakładka ustawień istnieje tylko w interfejsie; pozostałe ekrany wyznacza rdzeń.
  const [settingsTab, setSettingsTab] = useState(false);
  const [updateVersion, setUpdateVersion] = useState<string | null>(null);
  // Postęp i błąd aktualizacji żyją w App, nie tylko w otwartych ustawieniach — po wyjściu
  // z nich komunikat nie ginie [recenzja pełna].
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(null);
  const [updateFailed, setUpdateFailed] = useState<string | null>(null);
  const drafts = useRef<Map<string, string>>(new Map());
  const historyDrafts = useRef<MatchDraft[]>([]);
  const savedOnScreen = useRef<Map<string, string>>(new Map());
  const latestPostgame = useRef<PostgameView | null>(null);
  latestPostgame.current = postgame;
  // Widok rdzenia dla słuchaczy zarejestrowanych raz (menu zasobnika).
  const viewRef = useRef<View>("now");

  useEffect(() => {
    let disposed = false;
    const unlisteners: UnlistenFn[] = [];
    const keep = (unlisten: UnlistenFn) => {
      if (disposed) {
        unlisten();
      } else {
        unlisteners.push(unlisten);
      }
    };
    // Reakcja na stan zapada w chwili zdarzenia, w kolejności zdarzeń. Stan „bez bieżącego meczu”
    // zbiera karty tylko wtedy, gdy przyszedł po widoku „Teraz”; efekt reakcji na zmianę stanu
    // działałby z opóźnieniem i na wolnej maszynie zbierał karty z nowszego zdarzenia.
    let events = 0;
    api.onAppState((state) => {
      events += 1;
      setAppState(state);
      if (state.gameId === null) setNow(null);
      if (state.view === "setup") {
        setNow(null);
        setPostgame(null);
        setLobby(null);
      }
    }).then(keep);
    api.onNow(setNow).then(keep);
    api.onPostgame(setPostgame).then(keep);
    api.onLobby(setLobby).then(keep);
    api.onWindowSize((size) => setCanMaximize(size === null)).then(keep);
    // „Ustawienia” z menu zasobnika otwierają zakładkę ustawień.
    api
      .onOpenSettings(() => {
        // Jak kliknięcie zębatki: zamyka historię tylko wtedy, gdy była otwarta, i nic nie robi
        // na ekranie pierwszego uruchomienia.
        if (viewRef.current === "history") void api.closeHistory();
        if (viewRef.current !== "setup") setSettingsTab(true);
      })
      .then(keep);
    // Sprawdzanie w tle znalazło nową wersję: zębatka dostaje znacznik.
    api
      .onUpdateAvailable((version) => {
        setUpdateVersion(version);
        setUpdateFailed(null);
      })
      .then(keep);
    api.onUpdateProgress(setUpdateProgress).then(keep);
    api.onUpdateFailed((text) => {
      setUpdateFailed(text);
      setUpdateProgress(null);
    }).then(keep);
    api.getPendingUpdate().then((version) => setUpdateVersion((current) => current ?? version));
    // Stan sprzed subskrypcji — zdarzenia mogły przyjść przed uruchomieniem interfejsu. Widok
    // „Teraz” bierze się tylko do stanu z meczem: po uniku rdzeń nie wysyła pustego widoku, choć
    // pamięta ostatni. Gdy po subskrypcji przyszedł już stan od rdzenia, odczyt nic nie zmienia.
    api.getAppState().then(async (state) => {
      const view = await api.getNow();
      const outdated = events > 0;
      setAppState((current) => current ?? state);
      setNow((current) => current ?? (outdated || state?.gameId === null ? null : view));
    });
    api.getPostgame().then((view) => setPostgame((current) => current ?? view));
    api.getLobby().then((view) => setLobby((current) => current ?? view));
    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  // Aktywna zakładka ustawień zależy tylko od widoku w stanie (czyszczenie kart i „Koniec gry”
  // odbywa się w chwili zdarzenia, wyżej).
  const previousView = useRef<View | null>(null);
  useEffect(() => {
    // „Historia” otwarta z menu zasobnika jest widoczna, także gdy były otwarte ustawienia —
    // przy wejściu do „Historii”, nie przy każdym stanie z tym samym widokiem (nowy mecz,
    // zmiana fazy): ustawienia otwarte nad „Historią” zostają.
    if (appState?.view === "history" && previousView.current !== "history") setSettingsTab(false);
    previousView.current = appState?.view ?? null;
  }, [appState]);

  const view: View = appState?.view ?? "now";
  viewRef.current = view;
  // Aktywna zakładka: ustawienia, gdy są otwarte; inaczej ta, którą pokazuje rdzeń.
  const tab: Tab = settingsTab && view !== "setup" ? "settings" : view === "history" ? "history" : "game";
  const screen: Screen = tab === "settings" ? "settings" : view;
  // Okno o stałym rozmiarze nie da się maksymalizować, więc ten sam stan mówi, że okno jest stałe:
  // ekran „Teraz” zaznacza to na swoim korzeniu (pełna wysokość kart lobby tylko w takim oknie).
  const fixedWindowSize = !canMaximize;

  // Nowy mecz albo właśnie zakończony wraca do zakładki „Gra” — także z ustawień [D2] — ale tylko
  // przy włączonej opcji „Pokaż okno aplikacji po wykryciu gry”. Bez niej aplikacja nie ściąga użytkownika
  // z miejsca, w którym jest; rdzeń zostawia wtedy także otwartą „Historię”.
  const wakeOnGame = appState?.wakeOnGame ?? false;
  const seen = useRef<{ now: number | null; postgame: number | null }>({ now: null, postgame: null });
  useEffect(() => {
    const current = { now: now?.gameId ?? null, postgame: postgame?.gameId ?? null };
    const gameStarted = current.now !== null && current.now !== seen.current.now;
    const gameEnded = current.postgame !== null && current.postgame !== seen.current.postgame;
    seen.current = current;
    if ((gameStarted || gameEnded) && wakeOnGame) setSettingsTab(false);
  }, [now, postgame, wakeOnGame]);

  // Akcja przy polu notatki na „Koniec gry” podtrzymuje ekran [zgłoszenie 9, pkt 8]: rdzeń liczy
  // czas bezczynności od nowa. Sygnały idą najwyżej raz na pół sekundy — zegar ma 30 s, więc
  // gęsty wpis niczego nie zmienia. Mierzone zegarem wydajności: zegar systemowy bywa cofany
  // (i wtedy gęsty wpis traciłby sygnały, aż minie pół sekundy od zapisanego czasu).
  // Początek bez ograniczenia: zegar wydajności strony zaczyna się od zera, więc zapisane zero
  // zdlawiłoby pierwszy sygnał zaraz po wczytaniu.
  const lastActivity = useRef(Number.NEGATIVE_INFINITY);
  const postgameActivity = useCallback(() => {
    const now = performance.now();
    if (now - lastActivity.current < 500) return;
    lastActivity.current = now;
    void api.postgameActivity();
  }, []);

  // Zamknięcie ustawień nad „Koniec gry” to akcja gracza: zegar bezczynności startuje od nowa,
  // żeby ekran nie zniknął zaraz po powrocie (pod ustawieniami bowiem biegł dalej). Obie drogi
  // powrotu idą tędy — zakładka „Gra” i Esc. Nie przez zakładkę „Gra”: to zamykałoby „Historię”
  // otwartą pod ustawieniami.
  const leaveSettings = () => {
    if (view === "postgame") postgameActivity();
    setSettingsTab(false);
  };

  const selectTab = (picked: Tab) => {
    // Aktywna zakładka nie przełącza się sama sobą.
    if (picked === tab) return;
    // Ekranu pierwszego uruchomienia nie da się opuścić paskiem okna.
    if (view === "setup") return;
    // Historię zamykają „Gra” i „Ustawienia” tylko wtedy, gdy była otwarta — zamknięcie jej
    // w innym widoku kończy ekran „Koniec gry”, bo rdzeń wraca wtedy do „Teraz”.
    if (picked === "history") void api.openHistory();
    else if (view === "history") void api.closeHistory();
    if (picked === "game" && tab === "settings") leaveSettings();
    else setSettingsTab(picked === "settings");
  };

  // Niezapisany tekst w polach notatek [D20]: zapisywany, zanim ekran zniknie albo program się
  // zrestartuje. `show` dostaje odświeżony ekran „Koniec gry” (zapisane notatki w złotych polach).
  const flushDrafts = async (show: (view: PostgameView) => void): Promise<boolean> => {
    let ok = true;
    const game = latestPostgame.current;
    if (game) {
      const dirty = dirtyNotes(drafts.current, savedOnScreen.current, game.gameId);
      const results = await Promise.all(
        dirty.map(async (note) => {
          try {
            await api.saveNote(note.puuid, note.gameId, note.text);
            return note;
          } catch {
            ok = false;
            return null;
          }
        }),
      );
      // Nowa mapa: `drafts.current` bywa referencją stanu Postgame — mutowanie jej w miejscu
      // opróżniało otwarte pole po odświeżeniu widoku [recenzja przedwydaniowa].
      const nextDrafts = new Map(drafts.current);
      for (const note of results) {
        // Zapisany tekst znika ze szkiców, chyba że użytkownik zdążył go zmienić w trakcie;
        // nieudany zapis zostaje w szkicach do następnej próby [recenzja pełna].
        if (note && nextDrafts.get(note.puuid) === note.text) nextDrafts.delete(note.puuid);
      }
      drafts.current = nextDrafts;
      if (dirty.length > 0) {
        const fresh = await api.getPostgame().catch(() => null);
        if (fresh) show(fresh);
      }
    }
    // To samo dla niezapisanych notatek na ekranie „Historia”.
    const pending = historyDrafts.current.filter((note) => note.text.trim() !== "");
    const saved = new Set<string>();
    await Promise.all(
      pending.map(async (note) => {
        try {
          await api.saveNote(note.puuid, note.gameId, note.text);
          saved.add(`${note.puuid}:${note.gameId}:${note.text}`);
        } catch {
          ok = false;
        }
      }),
    );
    historyDrafts.current = historyDrafts.current.filter((note) => {
      if (note.text.trim() === "") return false;
      // Zostaje nieudany zapis i tekst zmieniony w trakcie; zapisany i niezmieniony znika.
      return !saved.has(`${note.puuid}:${note.gameId}:${note.text}`);
    });
    return ok;
  };

  // Zanim ekran zniknie, niezapisany tekst w polach notatek jest zapisywany.
  useEffect(() => {
    if (screen === shown) return;
    let cancelled = false;
    (async () => {
      await flushDrafts((view) => {
        if (!cancelled) setPostgame(view);
      });
      if (!cancelled) setShown(screen);
    })();
    return () => {
      cancelled = true;
    };
    // `flushDrafts` czyta tylko bieżące wartości przez refy — nie zależy od renderu.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [screen, shown]);

  // „Restartuj” [zgłoszenie 9, pkt 1]: najpierw zapis niezapisanych notatek jak przy zmianie ekranu,
  // dopiero potem restart programu. Drugie kliknięcie nic nie robi: program i tak zaraz się
  // kończy (w budowaniu deweloperskim interfejs przeładowuje się od nowa); gdy polecenie się nie
  // udało, przycisk znów działa.
  const restarting = useRef(false);
  const restartProblem = useRef<string | null>(null);
  const restart = async () => {
    if (restarting.current) return;
    restarting.current = true;
    restartProblem.current = problemKey(appState?.problem ?? null);
    try {
      // Nieudany zapis szkicu nie może zniknąć razem z restartem — przycisk wraca, tekst zostaje.
      if (!(await flushDrafts(() => {}))) {
        restarting.current = false;
        return;
      }
      await api.restart();
      // Rdzeń zgłasza nieudany start nowego procesu `Problem`-em (niżej); gdyby nie zgłosił,
      // po 10 s przycisk i tak wraca [recenzja pełna].
      window.setTimeout(() => {
        restarting.current = false;
      }, 10_000);
    } catch {
      restarting.current = false;
    }
  };

  // Nieudany restart (rdzeń nie wystartował nowego procesu) odblokowuje „Restartuj” — ale tylko
  // nowy Problem, nie stary sprzed kliknięcia ani powtórzone zdarzenie stanu.
  useEffect(() => {
    if (restarting.current && problemKey(appState?.problem ?? null) !== restartProblem.current) {
      restarting.current = false;
    }
  }, [appState]);

  const gameId = postgame?.gameId;
  // Zapamiętane zapisane teksty dotyczą jednego meczu: w następnym ten sam gracz może chcieć
  // zapisać ten sam tekst jako nową notatkę. Notatki już zapisane na ekranie są znane od razu —
  // otwarcie i zamknięcie pola bez zmian nie zapisuje ich ponownie [recenzja pełna].
  useEffect(() => {
    savedOnScreen.current.clear();
    drafts.current = new Map();
    const game = latestPostgame.current;
    if (gameId != null && game?.gameId === gameId) {
      for (const player of game.players) {
        if (player.note) savedOnScreen.current.set(player.puuid, player.note.text);
      }
    }
  }, [gameId]);
  const saveNote = useCallback(
    async (puuid: string, text: string): Promise<NoteRecord> => {
      const record = await api.saveNote(puuid, gameId ?? 0, text);
      savedOnScreen.current.set(puuid, record.text);
      return record;
    },
    [gameId],
  );

  return (
    <div className="dqwin">
      <TopBar
        tab={tab}
        clientConnected={appState?.clientConnected ?? false}
        demo={appState?.demo ?? false}
        problem={appState?.problem ?? null}
        onTab={selectTab}
        updateVersion={updateVersion}
        onRestart={restart}
        onMinimize={api.minimize}
        onToggleMaximize={api.toggleMaximize}
        onClose={api.hideWindow}
        canMaximize={canMaximize}
      />
      <div className="dqcontent">
        {shown === "now" && (
          <Now view={now} clientConnected={appState?.clientConnected ?? false} clientChecked={appState?.clientChecked ?? false} problem={appState?.problem ?? null} phase={appState?.phase ?? null} outside={appState?.outside ?? null} unknown={appState === null} lobby={lobby} fixedWindow={fixedWindowSize} />
        )}
        {shown === "postgame" &&
          (postgame ? (
            <Postgame
              key={postgame.gameId}
              view={postgame}
              saveNote={saveNote}
              deleteNote={async (puuid) => {
                const deleted = await api.deleteNote(puuid, postgame.gameId);
                // Usunięta notatka nie jest już „zapisana na ekranie”: ten sam tekst wpisany
                // ponownie ma zostać zapisany przy zmianie ekranu [recenzja pełna].
                savedOnScreen.current.delete(puuid);
                return deleted;
              }}
              onDraftsChange={(current) => {
                drafts.current = current;
              }}
              initialDrafts={drafts.current}
              onActivity={postgameActivity}
              // Stan „pole otwarte” nie przechodzi przez dławienie: nie wolno go zgubić.
              onEditingChange={(open) => void api.postgameEditing(open)}
            />
          ) : (
            <Placeholder />
          ))}
        {shown === "history" && (
          <History
            saveNote={api.saveNote}
            deleteNote={api.deleteNote}
            currentGameId={inProgressGameId(appState)}
            onDraftsChange={(current) => {
              historyDrafts.current = current;
            }}
          />
        )}
        {shown === "setup" && <Setup onComplete={api.completeSetup} />}
        {shown === "settings" && (
            <Settings onClose={leaveSettings}
            updateVersion={updateVersion}
            onUpdateAvailable={setUpdateVersion}
            updateProgress={updateProgress}
            updateFailed={updateFailed}
            onUpdateFailureSeen={() => setUpdateFailed(null)}
          />
        )}
      </div>
    </div>
  );
}

/** Ekran „Koniec gry”, zanim rdzeń przyśle dane meczu. */
function Placeholder() {
  const { t } = useTranslation();
  return (
    <div className="app ph">
      <h1>{t("postgame.title")}</h1>
      <p>{t("postgame.placeholder")}</p>
    </div>
  );
}
