import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "./api";
import { History } from "./components/History";
import { Now } from "./components/Now";
import { Postgame } from "./components/Postgame";
import { Settings } from "./components/Settings";
import { Setup } from "./components/Setup";
import { TopBar } from "./components/TopBar";
import { useAppSubscriptions } from "./components/useAppSubscriptions";
import { usePostgameDrafts } from "./components/usePostgameDrafts";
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
  // Błąd odczytu ustawień przy starcie nie może pokazać „Maksymalizuj” na zablokowanym oknie
  // [recenzja pełna]: wtedy przycisk startuje ukryty i ustawienia są pytane jeszcze raz.
  const [canMaximize, setCanMaximize] = useState(fixedWindowKnown ? !fixedWindow : false);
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
  // Widok rdzenia dla słuchaczy zarejestrowanych raz (menu zasobnika).
  const viewRef = useRef<View>("now");

  useAppSubscriptions({
    setAppState,
    setNow,
    setPostgame,
    setLobby,
    setCanMaximize,
    setSettingsTab,
    setUpdateVersion,
    setUpdateProgress,
    setUpdateFailed,
    viewRef,
  });

  // Szkice notatek ekranu „Koniec gry” i „Historia” [D20]; szkice należą do jednego meczu [D3].
  const { drafts, savedOnScreen, historyDrafts, flush: flushDrafts } = usePostgameDrafts(postgame);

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
    // w innym widoku kończy ekran „Koniec gry”: rdzeń pokazuje wtedy oczekujący „Koniec gry”
    // (mecz zakończony przy otwartej Historii bez wzbudzania) albo wraca do „Teraz”
    // [zadanie #47].
    if (picked === "history") void api.openHistory();
    else if (view === "history") void api.closeHistory();
    if (picked === "game" && tab === "settings") leaveSettings();
    else setSettingsTab(picked === "settings");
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
  const saveNote = useCallback(
    async (puuid: string, text: string): Promise<NoteRecord> => {
      const record = await api.saveNote(puuid, gameId ?? 0, text);
      savedOnScreen.current.set(puuid, record.text);
      // Widok „Koniec gry” trzyma zapisaną notatkę, żeby po powrocie z Ustawień karta nie
      // pokazywała starego stanu z chwili wejścia na ekran [ekrany-spec-0].
      setPostgame((current) => {
        if (!current || current.gameId !== gameId) return current;
        return {
          ...current,
          players: current.players.map((player) =>
            player.puuid === puuid ? { ...player, note: record } : player,
          ),
        };
      });
      return record;
    },
    [gameId, savedOnScreen],
  );
  const deleteNote = async (puuid: string): Promise<boolean> => {
    if (gameId === undefined) return false;
    const deleted = await api.deleteNote(puuid, gameId);
    // Usunięta notatka nie jest już „zapisana na ekranie”: ten sam tekst wpisany
    // ponownie ma zostać zapisany przy zmianie ekranu [recenzja pełna].
    savedOnScreen.current.delete(puuid);
    // Widok „Koniec gry” traci usuniętą notatkę, żeby po powrocie z Ustawień nie wróciła jako zapisana.
    setPostgame((current) => {
      if (!current || current.gameId !== gameId) return current;
      return {
        ...current,
        players: current.players.map((player) =>
          player.puuid === puuid ? { ...player, note: null } : player,
        ),
      };
    });
    return deleted;
  };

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
              deleteNote={deleteNote}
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
            currentGameId={appState?.inProgressGameId ?? null}
            // Każde zdarzenie stanu daje nowy obiekt `appState` — Historia odświeża po nim
            // listę i stronę gracza (statystyki meczu policzone w tle) [zadanie #47].
            refreshKey={appState}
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
