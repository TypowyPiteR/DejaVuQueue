import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { SettingsView } from "../types";
import { Setup } from "./Setup";

const getSettings = vi.mocked(api.getSettings);
const chooseDataDir = vi.mocked(api.chooseDataDir);
const completeSetup = vi.fn(async (): Promise<void> => {});

const PROPOSED = "C:\Gry\DejaVuQueue\dane";
const settings: SettingsView = {
  autostart: true,
  checkUpdates: true,
  dataDir: PROPOSED,
  setupDone: false,
  language: "pl",
  wakeOnGame: false,
  soundOnKnownPlayer: false,
  windowSize: null,
  windowSizes: [],
  version: "0.1.0",
};

const save = () => screen.getByRole("button", { name: /Zapisz i zacznij/ });

describe("Setup", () => {
  beforeEach(() => {
    getSettings.mockReset().mockResolvedValue(settings);
    chooseDataDir.mockReset().mockResolvedValue(null);
    completeSetup.mockClear();
  });

  it("pyta tylko o folder danych", async () => {
    render(<Setup onComplete={completeSetup} />);

    expect(await screen.findByText(PROPOSED)).toBeInTheDocument();
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.getByRole("heading", { name: "Gdzie trzymać dane?" })).toBeInTheDocument();
    expect(screen.queryByText(/dwie decyzje|Zaimportuj|Klient League udostępnia/)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("zapisz zostawia proponowany folder", async () => {
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(save());

    expect(completeSetup).toHaveBeenCalledWith(null);
  });

  it("wybrany folder idzie do zapisu, a folder synchronizowany w chmurze ostrzega", async () => {
    const chosen = "C:\Users\ja\OneDrive\DejaVuQueue";
    chooseDataDir.mockResolvedValue(chosen);
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(screen.getByRole("button", { name: "Wybierz inny folder" }));

    expect(await screen.findByText(chosen)).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(/synchronizowany/);
    await userEvent.click(save());
    expect(completeSetup).toHaveBeenCalledWith(chosen);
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
