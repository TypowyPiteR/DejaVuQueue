// Wczytanie strony gracza w „Historii” — osobno od notatek i wierszy meczów.

import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { PlayerPage } from "../types";

export function usePlayerPage(puuid: string, onLoaded: (page: PlayerPage) => void) {
  const [page, setPage] = useState<PlayerPage | null | undefined>(undefined);
  const latestLoaded = useRef(onLoaded);
  latestLoaded.current = onLoaded;

  useEffect(() => {
    let alive = true;
    setPage(undefined);
    api
      .playerPage(puuid)
      .then((loaded) => {
        if (!alive) return;
        setPage(loaded);
        latestLoaded.current(loaded);
      })
      .catch(() => {
        if (alive) setPage(null);
      });
    return () => {
      alive = false;
    };
  }, [puuid]);

  return page;
}
