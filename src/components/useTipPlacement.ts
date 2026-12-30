// Podstawienie dymków strony gracza w „Historii”: dymek elementu przy dolnej krawędzi panelu
// otwiera się do góry. Odległość od krawędzi bywa przy każdym najechaniu inna (panel się
// przewinął, okno zmieniło rozmiar), więc zawsze liczy się od nowa.

import { useRef } from "react";
import type { MouseEvent, UIEvent } from "react";

/** Miejsce potrzebne dymkowi pod elementem: wysokość dymka z odstępem. */
const TIP_SPACE = 34;

export function useTipPlacement() {
  // Element, którego dymek jest teraz otwarty do góry, i ten, na którym stoi wskaźnik.
  const flippedTip = useRef<HTMLElement | null>(null);
  const hoveredTip = useRef<HTMLElement | null>(null);

  const placeTip = (panel: HTMLElement, target: HTMLElement | null) => {
    const roomBelow = target
      ? panel.getBoundingClientRect().bottom - target.getBoundingClientRect().bottom
      : Infinity;
    flippedTip.current?.classList.remove("tip-up");
    flippedTip.current = null;
    if (target && roomBelow < TIP_SPACE) {
      target.classList.add("tip-up");
      flippedTip.current = target;
    }
  };

  const tipOver = (event: MouseEvent<HTMLDivElement>) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-tip]");
    hoveredTip.current = target;
    placeTip(event.currentTarget, target);
  };

  // Wskaźnik stoi na elemencie, a panel się przewija: dolna krawędź zmienia odległość.
  const tipScroll = (event: UIEvent<HTMLDivElement>) => {
    const target = hoveredTip.current;
    if (target?.isConnected) placeTip(event.currentTarget, target);
  };

  const tipLeave = () => {
    hoveredTip.current = null;
  };

  return { tipOver, tipScroll, tipLeave };
}
