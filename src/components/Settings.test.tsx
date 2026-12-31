import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import i18n, { applyLanguage } from "../i18n";
import type { SettingsView, WindowSizeKey } from "../types";
import { Settings } from "./Settings";

const getSettings = vi.mocked(api.getSettings);
const setSettings = vi.mocked(api.setSettings);
const chooseDataDir = vi.mocked(api.chooseDataDir);
const moveDataDir = vi.mocked(api.moveDataDir);
const deleteAllData = vi.mocked(api.deleteAllData);
const exportZip = vi.mocked(api.exportZip);
const importZip = vi.mocked(api.importZip);
const checkUpdate = vi.mocked(api.checkUpdate);
const installUpdate = vi.mocked(api.installUpdate);
const onUpdateProgress = vi.mocked(api.onUpdateProgress);
const onUpdateFailed = vi.mocked(api.onUpdateFailed);
const openDataDir = vi.mocked(api.openDataDir);

const settings: SettingsView = {
  autostart: true,
  checkUpdates: true,
  dataDir: "C:\\Gry\\DejaVuQueue\\dane",
  setupDone: true,
  language: "pl",
  wakeOnGame: false,
  soundOnKnownPlayer: false,
  windowSize: null,
  windowSizes: [],
  version: "0.1.0",
};
function panel() {
  return screen.getByRole("region", { name: "Ustawienia" });
}

describe("Settings", () => {
  const onClose = vi.fn();

  beforeEach(() => {
    onClose.mockClear();
    getSettings.mockReset().mockResolvedValue(settings);
    setSettings.mockReset().mockImplementation(async (changes) => ({ ...settings, ...changes }));
    chooseDataDir.mockReset().mockResolvedValue(null);
    moveDataDir.mockReset().mockImplementation(async (dataDir) => ({ ...settings, dataDir }));
    deleteAllData.mockReset().mockResolvedValue(undefined);
    openDataDir.mockReset().mockResolvedValue(undefined);
    exportZip.mockReset().mockResolvedValue(null);
    importZip.mockReset().mockResolvedValue(null);
    checkUpdate.mockReset().mockResolvedValue(null);
    installUpdate.mockReset().mockResolvedValue(undefined);
    onUpdateProgress.mockReset().mockResolvedValue(() => {});
    onUpdateFailed.mockReset().mockResolvedValue(() => {});
  });

  it("pokazuje wersję programu, a sprawdzenie znajduje nowszą", async () => {
    checkUpdate.mockResolvedValue("0.1.1");
    const onUpdateAvailable = vi.fn();
    render(<Settings onClose={onClose} onUpdateAvailable={onUpdateAvailable} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });
    expect(panel()).toHaveTextContent("Wersja 0.1.0");

    await userEvent.click(screen.getByRole("button", { name: "Sprawdź teraz" }));

    expect(await screen.findByText("Dostępna wersja 0.1.1")).toBeInTheDocument();
    expect(onUpdateAvailable).toHaveBeenLastCalledWith("0.1.1");
    expect(screen.getByRole("button", { name: "Pobierz i zainstaluj" })).toBeInTheDocument();
  });

  it("gdy nowej wersji nie ma, panel to mówi", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Sprawdź teraz" }));

    expect(await screen.findByText("Masz najnowszą wersję")).toBeInTheDocument();
  });

  it("błąd sprawdzania pokazuje komunikat", async () => {
    checkUpdate.mockRejectedValue("serwer aktualizacji odpowiedział kodem 404");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Sprawdź teraz" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("odpowiedział kodem 404");
  });

  it("instalacja pokazuje postęp pobierania, a błąd — komunikat", async () => {
    const onFailureSeen = vi.fn();
    const { rerender } = render(
      <Settings onClose={onClose} updateVersion="0.1.1" onUpdateFailureSeen={onFailureSeen} />,
    );
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Pobierz i zainstaluj" }));

    expect(installUpdate).toHaveBeenCalledTimes(1);
    // Postęp i błąd przychodzą z App jako propsy (nasłuch trwa także po wyjściu z ustawień).
    rerender(
      <Settings
        onClose={onClose}
        updateVersion="0.1.1"
        updateProgress={{ stage: "downloading", detail: 42 }}
        onUpdateFailureSeen={onFailureSeen}
      />,
    );
    expect(screen.getByText("Pobieranie… 42%")).toBeInTheDocument();

    rerender(
      <Settings
        onClose={onClose}
        updateVersion="0.1.1"
        updateProgress={null}
        updateFailed="podpis nie pasuje do pobranego pliku"
        onUpdateFailureSeen={onFailureSeen}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("podpis nie pasuje");
    expect(onFailureSeen).toHaveBeenCalled();
  });

  it("eksport zapisuje kopię danych i pokazuje, gdzie", async () => {
    exportZip.mockResolvedValue("D:\\kopie\\deja-queue-dane.zip");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Zapisz kopię zapasową…" }));

    expect(await screen.findByText(/Kopię zapisano/)).toHaveTextContent("deja-queue-dane.zip");
  });

  it("zamknięte okno eksportu nic nie zmienia", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Zapisz kopię zapasową…" }));
    await waitFor(() => expect(exportZip).toHaveBeenCalledTimes(1));

    expect(screen.queryByText(/Kopię zapisano/)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("import wczytuje kopię i pokazuje wynik oraz kopię poprzedniej bazy", async () => {
    importZip.mockResolvedValue({ matches: 20, backupFile: "backup-20261222-161548.sqlite" });
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Przywróć dane z kopii…" }));

    expect(await screen.findByText(/Przywrócono 20 meczów/)).toHaveTextContent(
      "Poprzednia baza: backup-20261222-161548.sqlite",
    );
  });

  it("pokazuje ustawienia, a przełącznik autostartu zapisuje zmianę", async () => {
    render(<Settings onClose={onClose} />);
    const autostart = await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });
    expect(autostart).toBeChecked();
    expect(screen.getByRole("switch", { name: "Automatycznie sprawdzaj dostępność aktualizacji" })).toBeChecked();
    expect(panel()).toHaveTextContent(settings.dataDir);
    expect(screen.queryByRole("button", { name: /Importuj historię/ })).toBeNull();
    expect(panel()).not.toHaveTextContent("Token GitHuba");

    await userEvent.click(autostart);

    expect(setSettings).toHaveBeenCalledWith({ autostart: false });
    await waitFor(() => expect(autostart).not.toBeChecked());
  });

  it("usuwanie danych wymaga potwierdzenia", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Usuń wszystkie dane" }));
    expect(deleteAllData).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Tak, usuń wszystko" }));

    await waitFor(() => expect(deleteAllData).toHaveBeenCalledTimes(1));
  });

  it("błąd otwarcia folderu danych pokazuje komunikat", async () => {
    openDataDir.mockRejectedValue("otwarcie folderu danych: brak programu");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Otwórz folder" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("otwarcie folderu danych: brak programu");
  });

  it("błąd zastosowania języka po usunięciu danych pokazuje komunikat", async () => {
    getSettings.mockResolvedValueOnce(settings).mockResolvedValue({ ...settings, language: "en" });
    const changeLanguage = vi.spyOn(i18n, "changeLanguage").mockRejectedValueOnce(new Error("nieznany język"));
    try {
      render(<Settings onClose={onClose} />);
      await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

      await userEvent.click(screen.getByRole("button", { name: "Usuń wszystkie dane" }));
      await userEvent.click(screen.getByRole("button", { name: "Tak, usuń wszystko" }));

      expect(await screen.findByRole("alert")).toHaveTextContent("nieznany język");
      expect(onClose).not.toHaveBeenCalled();
    } finally {
      changeLanguage.mockRestore();
    }
  });

  it("zamknięcie potwierdzenia nie usuwa niczego", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Usuń wszystkie dane" }));
    await userEvent.click(screen.getByRole("button", { name: "Anuluj" }));

    expect(deleteAllData).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Usuń wszystkie dane" })).toBeInTheDocument();
  });

  it("wybrany folder przenosi dane i pokazuje nową ścieżkę", async () => {
    chooseDataDir.mockResolvedValue("D:\\Dane DejaVuQueue");
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Zmień…" }));

    expect(moveDataDir).toHaveBeenCalledWith("D:\\Dane DejaVuQueue");
    expect(await screen.findByText("D:\\Dane DejaVuQueue")).toBeInTheDocument();
  });

  it("język da się przełączyć, a zmiana trafia do rdzenia i do dokumentu", async () => {
    const i18n = (await import("../i18n")).default;
    render(<Settings onClose={onClose} />);
    expect(await screen.findByRole("radio", { name: "Polski" })).toBeChecked();
    expect(screen.queryByRole("radio", { name: "English" })).not.toBeChecked();

    await userEvent.click(screen.getByRole("radio", { name: "English" }));

    expect(setSettings).toHaveBeenCalledWith({ language: "en" });
    await waitFor(() => expect(i18n.language).toBe("en"));
    expect(document.documentElement.lang).toBe("en");
    expect(await screen.findByRole("heading", { name: "Data" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "English" })).toBeChecked();
    await i18n.changeLanguage("pl");
    document.documentElement.lang = "pl";
  });

  it("opcja „Pokaż okno aplikacji po wykryciu gry” jest domyślnie wyłączona, a przełącznik zapisuje zmianę", async () => {
    render(<Settings onClose={onClose} />);
    const wake = await screen.findByRole("switch", { name: "Pokaż okno aplikacji po wykryciu gry" });
    expect(wake).not.toBeChecked();

    await userEvent.click(wake);

    await waitFor(() => expect(setSettings).toHaveBeenCalledWith({ wakeOnGame: true }));
  });

  it("opcja „Dźwięk przy znanym graczu” jest domyślnie wyłączona, a przełącznik zapisuje zmianę", async () => {
    render(<Settings onClose={onClose} />);
    const sound = await screen.findByRole("switch", { name: "Dźwięk przy znanym graczu" });
    expect(sound).not.toBeChecked();
    await userEvent.click(sound);
    await waitFor(() => expect(setSettings).toHaveBeenCalledWith({ soundOnKnownPlayer: true }));
  });

  it("import kopii w innym języku przełącza interfejs", async () => {
    importZip.mockResolvedValue({ matches: 20, backupFile: null });
    getSettings.mockResolvedValueOnce(settings).mockResolvedValue({ ...settings, language: "en" });
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.click(screen.getByRole("button", { name: "Przywróć dane z kopii…" }));

    expect(await screen.findByRole("switch", { name: "Start the app when Windows starts" })).toBeInTheDocument();
    expect(i18n.language).toBe("en");
    await act(async () => {
      await applyLanguage("pl");
    });
  });

  it("Esc zamyka ustawienia", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    await userEvent.keyboard("{Escape}");

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("grupy ustawień i brak zbędnych podpowiedzi", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    const headings = within(panel()).getAllByRole("heading", { level: 3 }).map((heading) => heading.textContent);
    expect(headings).toEqual(["Uruchamianie", "Język", "Dźwięk", "Dane", "Aktualizacje"]);
    const data = within(panel()).getByRole("heading", { name: "Dane" }).closest("section");
    expect(within(data as HTMLElement).getByRole("button", { name: "Zmień…" })).toBeInTheDocument();
    expect(within(data as HTMLElement).getByRole("button", { name: "Usuń wszystkie dane" })).toBeInTheDocument();
    expect(panel()).not.toHaveTextContent("Jednym plikiem");
    expect(panel()).not.toHaveTextContent("Sprawdzanie przy starcie i co 6 godzin");
  });
  // Rozmiar okna [zgłoszenie 15, pkt 2]: jak w kliencie League — trzy stałe rozmiary, do wyboru te, które
  // mieszczą się na monitorze; wybrany jest zaznaczony, a zmiana trafia do rdzenia.
  it("pokazuje rozmiary okna mieszczące się na monitorze i zapisuje wybrany", async () => {
    getSettings.mockResolvedValue({
      ...settings,
      windowSize: "1792x1120",
      windowSizes: ["1344x840", "1792x1120"],
    });
    render(<Settings onClose={onClose} />);
    const group = await screen.findByRole("radiogroup", { name: "Rozmiar okna" });
    const options = within(group).getAllByRole("radio") as HTMLInputElement[];
    expect(options.map((option) => option.value)).toEqual(["1344x840", "1792x1120"]);
    expect(within(group).getByRole("radio", { name: "1792 × 1120 (WQHD)" })).toBeChecked();

    await userEvent.click(within(group).getByRole("radio", { name: "1344 × 840 (Full HD)" }));

    expect(setSettings).toHaveBeenLastCalledWith({ windowSize: "1344x840" });
  });

  it("brak listy rozmiarów okna nie wywraca ustawień", async () => {
    getSettings.mockResolvedValue({ ...settings, windowSizes: undefined as unknown as WindowSizeKey[] });
    render(<Settings onClose={onClose} />);

    expect(await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" })).toBeInTheDocument();
    expect(screen.queryByRole("radiogroup", { name: "Rozmiar okna" })).toBeNull();
  });

  it("gdy żaden rozmiar nie mieści się na monitorze, wyboru rozmiaru okna nie ma", async () => {
    getSettings.mockResolvedValue({ ...settings, windowSize: null, windowSizes: [] });
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj aplikację wraz z systemem" });

    expect(screen.queryByRole("radiogroup", { name: "Rozmiar okna" })).toBeNull();
  });
});

