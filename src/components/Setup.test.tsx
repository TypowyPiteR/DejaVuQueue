import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { SettingsView } from "../types";
import { Setup } from "./Setup";

const getSettings = vi.mocked(api.getSettings);
const chooseDataDir = vi.mocked(api.chooseDataDir);
const completeSetup = vi.fn(async (): Promise<void> => {});

const PROPOSED = "C:\\Gry\\DejaVuQueue\\dane";
const settings: SettingsView = {
  autostart: true,
  checkUpdates: true,
  dataDir: PROPOSED,
  setupDone: false,
  githubTokenSet: false,
  version: "0.1.0",
};

const save = () => screen.getByRole("button", { name: /Zapisz i zacznij/ });

describe("Setup", () => {
  beforeEach(() => {
    getSettings.mockReset().mockResolvedValue(settings);
    chooseDataDir.mockReset().mockResolvedValue(null);
    completeSetup.mockClear();
  });

  it("pokazuje proponowany folder danych i domyślnie 50 meczów", async () => {
    render(<Setup onComplete={completeSetup} />);

    expect(await screen.findByText(PROPOSED)).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "50" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Wszystkie" })).not.toBeChecked();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("zapisz wysyła wybraną liczbę meczów i zostawia proponowany folder", async () => {
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(screen.getByRole("radio", { name: "Wszystkie" }));
    await userEvent.click(save());

    expect(completeSetup).toHaveBeenCalledWith(null, null);
  });

  it("zero meczów też jest wyborem", async () => {
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(screen.getByRole("radio", { name: "0" }));
    await userEvent.click(save());

    expect(completeSetup).toHaveBeenCalledWith(null, 0);
  });

  it("wybrany folder idzie do zapisu, a folder synchronizowany w chmurze ostrzega", async () => {
    const chosen = "C:\\Users\\ja\\OneDrive\\DejaVuQueue";
    chooseDataDir.mockResolvedValue(chosen);
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(screen.getByRole("button", { name: "Wybierz inny folder" }));

    expect(await screen.findByText(chosen)).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(/synchronizowany/);
    await userEvent.click(save());
    expect(completeSetup).toHaveBeenCalledWith(chosen, 50);
  });

  it("zamknięte okno wyboru zostawia proponowany folder", async () => {
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(screen.getByRole("button", { name: "Wybierz inny folder" }));

    expect(await screen.findByText(PROPOSED)).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("błąd zapisu pokazuje komunikat", async () => {
    completeSetup.mockRejectedValueOnce("Nieprawidłowe dane: wybrany folder zawiera już bazę Déjà Queue");
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(save());

    expect(await screen.findByRole("alert")).toHaveTextContent("wybrany folder zawiera już bazę Déjà Queue");
    expect(screen.getByRole("button", { name: /Zapisz i zacznij/ })).toBeInTheDocument();
  });
});
