// Wczytanie strony gracza w „Historii” — osobno od notatek i wierszy meczów.
// `refreshKey` to sygnał nowego stanu aplikacji (np. statystyki meczu policzone w tle przy
// otwartej „Historii” [zadanie #47]): zmiana ponawia odczyt tej samej strony, zostawiając
// dotychczasową treść na ekranie aż do odpowiedzi. Strona znika na czas wczytania tylko wtedy,
// gdy zmienia się gracz.

import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { PlayerPage } from "../types";

export function usePlayerPage(
  puuid: string,
  onLoaded: (page: PlayerPage) => void,
  refreshKey?: unknown,
) {
  const [page, setPage] = useState<PlayerPage | null | undefined>(undefined);
  const latestLoaded = useRef(onLoaded);
  latestLoaded.current = onLoaded;
  // Gracz, którego strona jest już na ekranie — zmiana gracza zaczyna stronę od zera.
  const shownPuuid = useRef<string | null>(null);

  useEffect(() => {
    let alive = true;
    if (shownPuuid.current !== puuid) {
      shownPuuid.current = puuid;
      setPage(undefined);
    }
    api
      .playerPage(puuid)
      .then((loaded) => {
        if (!alive) return;
        setPage(loaded);
        latestLoaded.current(loaded);
      })
      .catch(() => {
        // Nieudane odświeżenie zostawia widoczną stronę — gracz nie przepada z ekranu.
        if (alive) setPage((current) => (current === undefined ? null : current));
      });
    return () => {
      alive = false;
    };
  }, [puuid, refreshKey]);

  return page;
}
