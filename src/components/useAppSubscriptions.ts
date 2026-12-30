// Nasłuchy zdarzeń rdzenia i stan aktualizacji [D7] — osobno od nawigacji i szkiców notatek,
// żeby App nie zmieniał się z powodu każdej z tych rzeczy naraz.

import { useEffect } from "react";
import type { Dispatch, RefObject, SetStateAction } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import type {
  AppState,
  LobbyView,
  NowView,
  PostgameView,
  UpdateProgress,
  View,
} from "../types";

export function useAppSubscriptions({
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
}: {
  setAppState: Dispatch<SetStateAction<AppState | null>>;
  setNow: Dispatch<SetStateAction<NowView | null>>;
  setPostgame: Dispatch<SetStateAction<PostgameView | null>>;
  setLobby: Dispatch<SetStateAction<LobbyView | null>>;
  setCanMaximize: Dispatch<SetStateAction<boolean>>;
  setSettingsTab: Dispatch<SetStateAction<boolean>>;
  setUpdateVersion: Dispatch<SetStateAction<string | null>>;
  setUpdateProgress: Dispatch<SetStateAction<UpdateProgress | null>>;
  setUpdateFailed: Dispatch<SetStateAction<string | null>>;
  viewRef: RefObject<View>;
}) {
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
    // Puste zdarzenie „now”/„postgame”/„lobby” (np. po imporcie kopii) czyści stary widok.
    api.onNow((view: NowView | null) => setNow(view)).then(keep);
    api.onPostgame((view: PostgameView | null) => setPostgame(view)).then(keep);
    api.onLobby((view: LobbyView | null) => setLobby(view)).then(keep);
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
    api
      .onUpdateFailed((text) => {
        setUpdateFailed(text);
        setUpdateProgress(null);
      })
      .then(keep);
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}
