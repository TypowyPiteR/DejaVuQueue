import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { View } from "../types";
import { TopBar } from "./TopBar";

function renderBar(view: View, clientConnected: boolean, onToggleHistory = vi.fn()) {
  const actions = {
    onMinimize: vi.fn(),
    onToggleMaximize: vi.fn(),
    onClose: vi.fn(),
    onOpenSettings: vi.fn(),
  };
  render(<TopBar view={view} clientConnected={clientConnected} onToggleHistory={onToggleHistory} {...actions} />);
  return { actions, onToggleHistory };
}

const noActions = {
  onToggleHistory: vi.fn(),
  onMinimize: vi.fn(),
  onToggleMaximize: vi.fn(),
  onClose: vi.fn(),
  onOpenSettings: vi.fn(),
};

describe("TopBar", () => {
  it("pokazuje stan połączenia z klientem", () => {
    const { rerender } = render(<TopBar view="now" clientConnected {...noActions} />);
    expect(screen.getByRole("status")).toHaveAttribute("data-connected", "true");

    rerender(<TopBar view="now" clientConnected={false} {...noActions} />);
    expect(screen.getByRole("status")).toHaveAttribute("data-connected", "false");
    expect(screen.getByRole("status")).toHaveAttribute("title", "Klient League nie jest uruchomiony");
  });

  it("przycisk „Historia” przełącza widok", async () => {
    const { onToggleHistory } = renderBar("now", true);
    await userEvent.click(screen.getByRole("button", { name: "Historia" }));
    expect(onToggleHistory).toHaveBeenCalledTimes(1);
  });

  it("podświetla przycisk, gdy „Historia” jest otwarta", () => {
    renderBar("history", true);
    expect(screen.getByRole("button", { name: "Historia" })).toHaveClass("on");
  });

  it("w trybie demo pokazuje znacznik przy nazwie", () => {
    render(<TopBar view="now" clientConnected demo {...noActions} />);
    expect(screen.getByText("Demo")).toBeInTheDocument();
  });

  it("ikony okna wołają podane akcje", async () => {
    const { actions } = renderBar("now", true);
    await userEvent.click(screen.getByRole("button", { name: "Minimalizuj" }));
    await userEvent.click(screen.getByRole("button", { name: "Maksymalizuj" }));
    await userEvent.click(screen.getByRole("button", { name: "Zamknij" }));
    expect(actions.onMinimize).toHaveBeenCalledTimes(1);
    expect(actions.onToggleMaximize).toHaveBeenCalledTimes(1);
    expect(actions.onClose).toHaveBeenCalledTimes(1);
  });

  it("zębatka otwiera ustawienia", async () => {
    const { actions } = renderBar("now", true);
    await userEvent.click(screen.getByRole("button", { name: "Ustawienia" }));
    expect(actions.onOpenSettings).toHaveBeenCalledTimes(1);
  });

  it("znak w pasku to SVG o geometrii ikony aplikacji", () => {
    render(<TopBar view="now" clientConnected {...noActions} />);

    const mark = document.querySelector(".dqmark");
    expect(mark?.tagName.toLowerCase()).toBe("svg");
    expect(mark).toHaveAttribute("viewBox", "0 0 1024 1024");
    expect(mark?.querySelector("circle")).toHaveAttribute("r", "300");
    expect(mark?.querySelector("path")).toHaveAttribute("d", "M668 668L812 812");
  });

  it("„Historia” to sama ikona z etykietą dostępną", () => {
    renderBar("now", true);

    const button = screen.getByRole("button", { name: "Historia" });
    expect(button).toHaveTextContent("");
    expect(button).toHaveClass("dqctl");
    expect(button.querySelector("svg")).not.toBeNull();
  });

  it("zębatka jest podświetlona, gdy ustawienia są otwarte", () => {
    render(<TopBar view="now" clientConnected settingsOpen {...noActions} />);

    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveClass("on");
  });

  it("kropka stanu ma stan klienta niedostępnego", () => {
    render(
      <TopBar view="now" clientConnected={false} problem={{ kind: "unreachable", text: "x" }} {...noActions} />,
    );

    expect(screen.getByRole("status")).toHaveAttribute("data-problem", "unreachable");
  });

  it("gdy jest nowa wersja, zębatka ma znacznik", () => {
    const { rerender } = render(<TopBar view="now" clientConnected updateVersion="0.1.1" {...noActions} />);
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveAttribute("data-update", "true");
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveAttribute(
      "title",
      "Ustawienia — dostępna wersja 0.1.1",
    );

    rerender(<TopBar view="now" clientConnected {...noActions} />);
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveAttribute("data-update", "false");
  });
});
