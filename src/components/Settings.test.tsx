import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { ImportReport, SettingsView } from "../types";
import { Settings } from "./Settings";

const getSettings = vi.mocked(api.getSettings);
const setSettings = vi.mocked(api.setSettings);
const chooseDataDir = vi.mocked(api.chooseDataDir);
const moveDataDir = vi.mocked(api.moveDataDir);
const runImport = vi.mocked(api.runImport);
const deleteAllData = vi.mocked(api.deleteAllData);

const settings: SettingsView = {
  autostart: true,
  checkUpdates: true,
  dataDir: "C:\\Gry\\DejaVuQueue\\dane",
  setupDone: true,
  githubTokenSet: false,
};
const report: ImportReport = {
  fetched: 20,
  skippedExisting: 5,
  skippedFiltered: 1,
  newPlayers: 166,
  failed: 0,
};

function panel() {
  return screen.getByRole("dialog", { name: "Ustawienia" });
}

describe("Settings", () => {
  const onClose = vi.fn();

  beforeEach(() => {
    onClose.mockClear();
    getSettings.mockReset().mockResolvedValue(settings);
    setSettings.mockReset().mockImplementation(async (changes) => ({ ...settings, ...changes }));
    chooseDataDir.mockReset().mockResolvedValue(null);
    moveDataDir.mockReset().mockImplementation(async (dataDir) => ({ ...settings, dataDir }));
    runImport.mockReset().mockResolvedValue(report);
    deleteAllData.mockReset().mockResolvedValue(undefined);
  });

  it("pokazuje ustawienia, a przełącznik autostartu zapisuje zmianę", async () => {
    render(<Settings onClose={onClose} />);
    const autostart = await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });
    expect(autostart).toBeChecked();
    expect(screen.getByRole("switch", { name: "Sprawdzaj aktualizacje" })).toBeChecked();
    expect(panel()).toHaveTextContent(settings.dataDir);

    await userEvent.click(autostart);

    expect(setSettings).toHaveBeenCalledWith({ autostart: false });
    await waitFor(() => expect(autostart).not.toBeChecked());
  });

  it("import historii pokazuje wynik", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: /Importuj historię/ }));

    expect(runImport).toHaveBeenCalledWith(50);
    expect(await screen.findByText(/Pobrano 20 meczów/)).toHaveTextContent("166 nowych graczy");
  });

  it("bez klienta League import pokazuje jego komunikat", async () => {
    runImport.mockRejectedValue("Klient League nie jest uruchomiony — uruchom go i zaimportuj historię w ustawieniach.");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: /Importuj historię/ }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Klient League nie jest uruchomiony");
  });

  it("usuwanie danych wymaga potwierdzenia", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Usuń wszystkie dane" }));
    expect(deleteAllData).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Tak, usuń wszystko" }));

    await waitFor(() => expect(deleteAllData).toHaveBeenCalledTimes(1));
  });

  it("zamknięcie potwierdzenia nie usuwa niczego", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Usuń wszystkie dane" }));
    await userEvent.click(screen.getByRole("button", { name: "Anuluj" }));

    expect(deleteAllData).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Usuń wszystkie dane" })).toBeInTheDocument();
  });

  it("wybrany folder przenosi dane i pokazuje nową ścieżkę", async () => {
    chooseDataDir.mockResolvedValue("D:\\Dane DejaVuQueue");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Zmień…" }));

    expect(moveDataDir).toHaveBeenCalledWith("D:\\Dane DejaVuQueue");
    expect(await screen.findByText("D:\\Dane DejaVuQueue")).toBeInTheDocument();
  });

  it("zamknięcie panelu woła podaną akcję", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Zamknij ustawienia" }));

    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
