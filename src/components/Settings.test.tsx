import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { ImportReport, SettingsView, UpdateProgress } from "../types";
import { Settings } from "./Settings";

const getSettings = vi.mocked(api.getSettings);
const setSettings = vi.mocked(api.setSettings);
const chooseDataDir = vi.mocked(api.chooseDataDir);
const moveDataDir = vi.mocked(api.moveDataDir);
const runImport = vi.mocked(api.runImport);
const deleteAllData = vi.mocked(api.deleteAllData);
const exportZip = vi.mocked(api.exportZip);
const importZip = vi.mocked(api.importZip);
const checkUpdate = vi.mocked(api.checkUpdate);
const installUpdate = vi.mocked(api.installUpdate);
const setGithubToken = vi.mocked(api.setGithubToken);
const clearGithubToken = vi.mocked(api.clearGithubToken);
const onUpdateProgress = vi.mocked(api.onUpdateProgress);
const onUpdateFailed = vi.mocked(api.onUpdateFailed);

const settings: SettingsView = {
  autostart: true,
  checkUpdates: true,
  dataDir: "C:\\Gry\\DejaVuQueue\\dane",
  setupDone: true,
  githubTokenSet: false,
  version: "0.1.0",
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
    exportZip.mockReset().mockResolvedValue(null);
    importZip.mockReset().mockResolvedValue(null);
    checkUpdate.mockReset().mockResolvedValue(null);
    installUpdate.mockReset().mockResolvedValue(undefined);
    setGithubToken.mockReset().mockImplementation(async () => ({ ...settings, githubTokenSet: true }));
    clearGithubToken.mockReset().mockImplementation(async () => ({ ...settings, githubTokenSet: false }));
    onUpdateProgress.mockReset().mockResolvedValue(() => {});
    onUpdateFailed.mockReset().mockResolvedValue(() => {});
  });

  it("pokazuje wersję programu, a sprawdzenie znajduje nowszą", async () => {
    checkUpdate.mockResolvedValue("0.1.1");
    const onUpdateAvailable = vi.fn();
    render(<Settings onClose={onClose} onUpdateAvailable={onUpdateAvailable} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });
    expect(panel()).toHaveTextContent("Wersja 0.1.0");

    await userEvent.click(screen.getByRole("button", { name: "Sprawdź teraz" }));

    expect(await screen.findByText("Dostępna wersja 0.1.1")).toBeInTheDocument();
    expect(onUpdateAvailable).toHaveBeenLastCalledWith("0.1.1");
    expect(screen.getByRole("button", { name: "Pobierz i zainstaluj" })).toBeInTheDocument();
  });

  it("gdy nowej wersji nie ma, panel to mówi", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Sprawdź teraz" }));

    expect(await screen.findByText("Masz najnowszą wersję")).toBeInTheDocument();
  });

  it("błąd sprawdzania pokazuje komunikat", async () => {
    checkUpdate.mockRejectedValue("serwer aktualizacji odpowiedział kodem 404");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Sprawdź teraz" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("odpowiedział kodem 404");
  });

  it("instalacja pokazuje postęp pobierania, a błąd — komunikat", async () => {
    let progress: ((step: UpdateProgress) => void) | null = null;
    onUpdateProgress.mockImplementation(async (handler) => {
      progress = handler;
      return () => {};
    });
    render(<Settings onClose={onClose} updateVersion="0.1.1" />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Pobierz i zainstaluj" }));

    expect(installUpdate).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(progress).not.toBeNull());
    await act(async () => {
      progress?.({ stage: "downloading", detail: 42 });
    });
    expect(screen.getByText("Pobieranie… 42%")).toBeInTheDocument();

    await act(async () => {
      onUpdateFailed.mock.calls[0][0]("podpis nie pasuje do pobranego pliku");
    });
    expect(screen.getByRole("alert")).toHaveTextContent("podpis nie pasuje");
  });

  it("token GitHuba da się zapisać i usunąć", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.type(screen.getByLabelText("Token GitHuba"), "ghp_sekret");
    await userEvent.click(screen.getByRole("button", { name: "Zapisz token" }));

    expect(setGithubToken).toHaveBeenCalledWith("ghp_sekret");
    await userEvent.click(await screen.findByRole("button", { name: "Usuń token" }));
    expect(clearGithubToken).toHaveBeenCalledTimes(1);
    expect(await screen.findByLabelText("Token GitHuba")).toBeInTheDocument();
  });

  it("eksport zapisuje kopię danych i pokazuje, gdzie", async () => {
    exportZip.mockResolvedValue("D:\\kopie\\deja-queue-dane.zip");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Eksportuj dane do pliku ZIP" }));

    expect(await screen.findByText(/Kopię zapisano/)).toHaveTextContent("deja-queue-dane.zip");
  });

  it("zamknięte okno eksportu nic nie zmienia", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Eksportuj dane do pliku ZIP" }));
    await waitFor(() => expect(exportZip).toHaveBeenCalledTimes(1));

    expect(screen.queryByText(/Kopię zapisano/)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("import wczytuje kopię i pokazuje wynik oraz kopię poprzedniej bazy", async () => {
    importZip.mockResolvedValue({ matches: 20, backupFile: "backup-20261222-161548.sqlite" });
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj z Windows" });

    await userEvent.click(screen.getByRole("button", { name: "Importuj dane z pliku ZIP" }));

    expect(await screen.findByText(/Wczytano 20 meczów/)).toHaveTextContent(
      "Poprzednia baza: backup-20261222-161548.sqlite",
    );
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
