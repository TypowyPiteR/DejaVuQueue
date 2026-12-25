import { readFileSync } from "node:fs";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { Tab } from "../types";
import { TopBar } from "./TopBar";

function renderBar(tab: Tab) {
  const actions = {
    onRestart: vi.fn(),
    onMinimize: vi.fn(),
    onToggleMaximize: vi.fn(),
    onClose: vi.fn(),
  };
  const onTab = vi.fn();
  render(<TopBar tab={tab} clientConnected onTab={onTab} {...actions} />);
  return { actions, onTab };
}

const noActions = {
  onTab: vi.fn(),
  onRestart: vi.fn(),
  onMinimize: vi.fn(),
  onToggleMaximize: vi.fn(),
  onClose: vi.fn(),
};

describe("TopBar", () => {
  it("pokazuje stan połączenia z klientem", () => {
    const { rerender } = render(<TopBar tab="game" clientConnected {...noActions} />);
    expect(screen.getByRole("status")).toHaveAttribute("data-connected", "true");

    rerender(<TopBar tab="game" clientConnected={false} {...noActions} />);
    expect(screen.getByRole("status")).toHaveAttribute("data-connected", "false");
    expect(screen.getByRole("status")).toHaveAttribute("title", "Klient League nie jest uruchomiony");
  });

  it("znak w pasku to SVG o geometrii ikony aplikacji", () => {
    render(<TopBar tab="game" clientConnected {...noActions} />);

    const mark = document.querySelector(".dqmark");
    expect(mark?.tagName.toLowerCase()).toBe("svg");
    expect(mark).toHaveAttribute("viewBox", "0 0 1024 1024");
    // Geometria ikony wybranej 2026-12-23 (wariant B3a) — te same liczby co w skrypcie, który ją rysuje.
    expect(mark).toHaveAttribute("stroke-width", "150");
    const circle = mark?.querySelector("circle");
    expect(circle).toHaveAttribute("cx", "494.5");
    expect(circle).toHaveAttribute("cy", "494.5");
    expect(circle).toHaveAttribute("r", "235");
    expect(mark?.querySelector("path")).toHaveAttribute("d", "M561.7 561.7L738.4 738.4");
  });

  it("trzy zakładki na środku paska, z ikoną i podpisem, osobno od przycisków okna", async () => {
    const { onTab } = renderBar("game");
    const game = screen.getByRole("button", { name: "Gra" });
    const history = screen.getByRole("button", { name: "Historia" });
    const settings = screen.getByRole("button", { name: "Ustawienia" });
    for (const [button, label] of [
      [game, "Gra"],
      [history, "Historia"],
      [settings, "Ustawienia"],
    ] as const) {
      expect(button.querySelector("svg")).not.toBeNull();
      expect(button.querySelector(".lbl")).toHaveTextContent(label);
      expect(button).toHaveClass("dqtab");
      // Zakładki stoją we własnym bloku pośrodku, nie między przyciskami okna.
      expect(button.closest(".dqtabs")).not.toBeNull();
      expect(button.closest(".dqright")).toBeNull();
    }

    const right = within(document.querySelector(".dqright")!);
    expect(right.queryAllByRole("button", { name: /Gra|Historia|Ustawienia/ })).toHaveLength(0);
    // „Restartuj” i trzy przyciski okna.
    expect(right.getAllByRole("button")).toHaveLength(4);

    await userEvent.click(history);
    await userEvent.click(settings);
    await userEvent.click(game);

    expect(onTab.mock.calls).toEqual([["history"], ["settings"], ["game"]]);
  });

  it("„Restartuj” stoi przed przyciskami okna i woła swoją akcję", async () => {
    // Zgłoszenie 9, pkt 1: czwarty przycisk od prawej, w miejscu dawnych ustawień.
    const { actions } = renderBar("game");
    const buttons = within(document.querySelector(".dqright")!).getAllByRole("button");

    expect(buttons[0]).toHaveAccessibleName("Restartuj");
    expect(buttons.map((button) => button.className)).toEqual([
      "dqctl dqrestart",
      "dqctl",
      "dqctl",
      "dqctl dqclose",
    ]);

    await userEvent.click(buttons[0]);
    expect(actions.onRestart).toHaveBeenCalledTimes(1);
    expect(actions.onMinimize).not.toHaveBeenCalled();
  });

  it("podpowiedź zakładki wraca tylko wtedy, gdy podpis jest ukryty (wąskie okno)", () => {
    const media = vi.fn().mockReturnValue({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() });
    Object.defineProperty(window, "matchMedia", { configurable: true, value: media });
    try {
      // Przy widocznym podpisie nazwa nie potrzebuje podpowiedzi; zębatka ma własną (z wersją).
      const { unmount } = render(<TopBar tab="game" clientConnected {...noActions} />);
      expect(screen.getByRole("button", { name: "Gra" })).not.toHaveAttribute("title");
      expect(screen.getByRole("button", { name: "Historia" })).not.toHaveAttribute("title");
      expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveAttribute("title", "Ustawienia");
      unmount();

      // Poniżej 860 px zostają same ikony — podpowiedź znów je nazywa.
      media.mockReturnValue({ matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn() });
      render(<TopBar tab="game" clientConnected {...noActions} />);
      expect(screen.getByRole("button", { name: "Gra" })).toHaveAttribute("title", "Gra");
      expect(screen.getByRole("button", { name: "Historia" })).toHaveAttribute("title", "Historia");
    } finally {
      Reflect.deleteProperty(window, "matchMedia");
    }
  });

  it("zakładki są szerokie na swoją treść i oddalone o ten sam odstęp", () => {
    // Równe kolumny rozciągałyby każdą zakładkę do najdłuższego podpisu: „Gra” odstawałoby,
    // a „Historia” kleiłoby się do „Ustawień”. jsdom odrzuca cały arkusz paska, więc sprawdzana
    // jest sama reguła zakładek: jej tekst i układ, który z niej wynika.
    const rule = (selector: string) => {
      const escaped = selector.replace(/[.*]/g, "\\$&");
      const match = baseCss.match(new RegExp(`${escaped}\\s*\\{([^}]*)\\}`));
      return match?.[1] ?? "";
    };
    const baseCss = readFileSync("src/styles/base.css", "utf8");
    expect(baseCss.length).toBeGreaterThan(1000);
    const strip = rule(".dqtabs");
    expect(strip).toContain("display: flex;");
    expect(strip).not.toMatch(/grid/);
    expect(strip).toMatch(/--tab-gap:\s*8px;/);
    expect(strip).toContain("gap: var(--tab-gap);");
    expect(rule(".dqctl.dqtab")).not.toMatch(/flex:\s*1/);

    const style = document.createElement("style");
    style.textContent = `.dqtabs {${strip}}`;
    document.head.append(style);
    try {
      render(<TopBar tab="game" clientConnected {...noActions} />);
      expect(getComputedStyle(document.querySelector<HTMLElement>(".dqtabs")!).display).toBe("flex");
    } finally {
      style.remove();
    }

    // W wąskim oknie zostają same ikony po 46 px, stykające się jak przed podpisami.
    const narrow = baseCss.slice(baseCss.indexOf("@media (max-width: 859px)"));
    expect(narrow).toMatch(/\.dqtabs\s*\{\s*--tab-gap:\s*0px;/);
  });

  it("aktywna jest dokładnie jedna zakładka", () => {
    const { rerender } = render(<TopBar tab="history" clientConnected {...noActions} />);
    expect(screen.getByRole("button", { name: "Historia" })).toHaveClass("on");
    expect(screen.getByRole("button", { name: "Historia" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Gra" })).not.toHaveClass("on");

    rerender(<TopBar tab="settings" clientConnected {...noActions} />);
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveClass("on");
    expect(screen.getByRole("button", { name: "Historia" })).not.toHaveClass("on");
  });

  it("w trybie demo pokazuje znacznik przy nazwie", () => {
    render(<TopBar tab="game" clientConnected demo {...noActions} />);
    expect(screen.getByText("Demo")).toBeInTheDocument();
  });

  it("ikony okna wołają podane akcje", async () => {
    const { actions } = renderBar("game");
    await userEvent.click(screen.getByRole("button", { name: "Minimalizuj" }));
    await userEvent.click(screen.getByRole("button", { name: "Maksymalizuj" }));
    await userEvent.click(screen.getByRole("button", { name: "Zamknij" }));
    expect(actions.onMinimize).toHaveBeenCalledTimes(1);
    expect(actions.onToggleMaximize).toHaveBeenCalledTimes(1);
    expect(actions.onClose).toHaveBeenCalledTimes(1);
  });

  it("kropka stanu ma stan klienta niedostępnego", () => {
    render(
      <TopBar tab="game" clientConnected={false} problem={{ kind: "unreachable", text: "x" }} {...noActions} />,
    );

    expect(screen.getByRole("status")).toHaveAttribute("data-problem", "unreachable");
  });

  it("gdy jest nowa wersja, zębatka ma znacznik", () => {
    const { rerender } = render(
      <TopBar tab="game" clientConnected updateVersion="0.1.1" {...noActions} />,
    );
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveAttribute("data-update", "true");
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveAttribute(
      "title",
      "Ustawienia — dostępna wersja 0.1.1",
    );

    rerender(<TopBar tab="game" clientConnected {...noActions} />);
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveAttribute("data-update", "false");
  });
  it("przy stałym rozmiarze okna nie ma przycisku maksymalizacji", () => {
    render(<TopBar tab="game" clientConnected canMaximize={false} {...noActions} />);

    expect(screen.queryByRole("button", { name: "Maksymalizuj" })).toBeNull();
    expect(screen.getByRole("button", { name: "Minimalizuj" })).toBeInTheDocument();
  });
});

