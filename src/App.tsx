import { useCallback, useEffect, useRef, useState } from "react";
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
import type { AppState, NoteRecord, NowView, PostgameView, View } from "./types";
import "./styles/base.css";
import "./styles/cards.css";
import "./styles/now.css";
import "./styles/postgame.css";
import "./styles/history.css";
import "./styles/settings.css";

export default function App() {
  const [appState, setAppState] = useState<AppState | null>(null);
  const [now, setNow] = useState<NowView | null>(null);
  const [postgame, setPostgame] = useState<PostgameView | null>(null);
  // Ekran pokazywany z opóźnieniem względem stanu, gdy trzeba najpierw zapisać notatki [D20].
  const [shownView, setShownView] = useState<View>("now");
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [updateVersion, setUpdateVersion] = useState<string | null>(null);
  const drafts = useRef<Map<string, string>>(new Map());
  const historyDrafts = useRef<MatchDraft[]>([]);
  const savedOnScreen = useRef<Map<string, string>>(new Map());
  const latestPostgame = useRef<PostgameView | null>(null);
  latestPostgame.current = postgame;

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
    api.onAppState(setAppState).then(keep);
    api.onNow(setNow).then(keep);
    api.onPostgame(setPostgame).then(keep);
    // „Ustawienia” z menu zasobnika otwierają panel nad bieżącym ekranem.
    api.onOpenSettings(() => setSettingsOpen(true)).then(keep);
    // Sprawdzanie w tle znalazło nową wersję: zębatka dostaje znacznik.
    api.onUpdateAvailable(setUpdateVersion).then(keep);
    api.getPendingUpdate().then((version) => setUpdateVersion((current) => current ?? version));
    // Stan sprzed subskrypcji — zdarzenia mogły przyjść przed uruchomieniem interfejsu.
    api.getAppState().then((state) => setAppState((current) => current ?? state));
    api.getNow().then((view) => setNow((current) => current ?? view));
    api.getPostgame().then((view) => setPostgame((current) => current ?? view));
    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  const view: View = appState?.view ?? "now";

  // Zanim „Koniec gry” zniknie, niezapisany tekst w polach jest zapisywany [D20].
  useEffect(() => {
    if (view === shownView) return;
    let cancelled = false;
    (async () => {
      const game = latestPostgame.current;
      if (game) {
        const dirty = dirtyNotes(drafts.current, savedOnScreen.current, game.gameId);
        await Promise.all(
          dirty.map((note) => api.saveNote(note.puuid, note.gameId, note.text).catch(() => null)),
        );
      }
      // To samo dla niezapisanych notatek na ekranie „Historia”.
      await Promise.all(
        historyDrafts.current
          .filter((note) => note.text.trim() !== "")
          .map((note) => api.saveNote(note.puuid, note.gameId, note.text).catch(() => null)),
      );
      drafts.current = new Map();
      historyDrafts.current = [];
      if (!cancelled) setShownView(view);
    })();
    return () => {
      cancelled = true;
    };
  }, [view, shownView]);

  const gameId = postgame?.gameId;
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
        view={shownView}
        clientConnected={appState?.clientConnected ?? false}
        demo={appState?.demo ?? false}
        settingsOpen={settingsOpen}
        problem={appState?.problem ?? null}
        onToggleHistory={() => (view === "history" ? api.closeHistory() : api.openHistory())}
        onOpenSettings={() => setSettingsOpen(true)}
        updateVersion={updateVersion}
        onMinimize={api.minimize}
        onToggleMaximize={api.toggleMaximize}
        onClose={api.hideWindow}
      />
      <div className="dqcontent">
        {shownView === "now" && (
          <Now view={now} clientConnected={appState?.clientConnected ?? false} problem={appState?.problem ?? null} />
        )}
        {shownView === "postgame" &&
          (postgame ? (
            <Postgame
              key={postgame.gameId}
              view={postgame}
              saveNote={saveNote}
              deleteNote={(puuid) => api.deleteNote(puuid, postgame.gameId)}
              onDraftsChange={(current) => {
                drafts.current = current;
              }}
            />
          ) : (
            <Placeholder title="Koniec gry" />
          ))}
        {shownView === "history" && (
          <History
            saveNote={api.saveNote}
            deleteNote={api.deleteNote}
            onDraftsChange={(current) => {
              historyDrafts.current = current;
            }}
          />
        )}
        {shownView === "setup" && <Setup onComplete={api.completeSetup} />}
      </div>
      {settingsOpen && (
        <Settings
          onClose={() => setSettingsOpen(false)}
          updateVersion={updateVersion}
          onUpdateAvailable={setUpdateVersion}
        />
      )}
    </div>
  );
}

/** Ekran, który powstaje w jednym z kolejnych zadań. */
function Placeholder({ title }: { title: string }) {
  return (
    <div className="app ph">
      <h1>{title}</h1>
      <p>Ten ekran powstaje w kolejnym kroku budowy.</p>
    </div>
  );
}
