// Argumenty poleceń rdzenia: Tauri nazywa je w JavaScriptie camelCase (`windowSize`), a w Rustie
// snake_case (`window_size`) — zła nazwa po stronie interfejsu znaczy „bez zmian” i nic tego nie
// zgłasza (zgłoszenie 15, pkt 2: wybór rozmiaru okna nie docierał do rdzenia).
import { invoke } from "@tauri-apps/api/core";
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));

const actual = await vi.importActual<typeof import("./api")>("./api");

describe("api", () => {
  it("ustawienia idą do rdzenia pod nazwami camelCase, brak zmiany jako null", async () => {
    vi.mocked(invoke).mockClear();

    await actual.api.setSettings({ wakeOnGame: true, windowSize: "1792x1120" });

    expect(invoke).toHaveBeenCalledWith("set_settings", {
      autostart: null,
      checkUpdates: null,
      language: null,
      wakeOnGame: true,
      soundOnKnownPlayer: null,
      windowSize: "1792x1120",
    });
  });

  it("przełącznik dźwięku idzie jako soundOnKnownPlayer", async () => {
    vi.mocked(invoke).mockClear();
    await actual.api.setSettings({ soundOnKnownPlayer: true });
    expect(invoke).toHaveBeenCalledWith("set_settings", {
      autostart: null,
      checkUpdates: null,
      language: null,
      wakeOnGame: null,
      soundOnKnownPlayer: true,
      windowSize: null,
    });
  });

  it("listy nazw z rdzenia są mapami z numerycznymi identyfikatorami", async () => {
    vi.mocked(invoke).mockClear();

    vi.mocked(invoke).mockResolvedValueOnce({ "4": "Błysk", "14": "Wyczerpanie" });
    expect(await actual.api.spellNames()).toEqual(
      new Map([
        [4, "Błysk"],
        [14, "Wyczerpanie"],
      ]),
    );

    vi.mocked(invoke).mockResolvedValueOnce({ "8005": "Precyzja" });
    expect(await actual.api.perkNames()).toEqual(new Map([[8005, "Precyzja"]]));

    vi.mocked(invoke).mockResolvedValueOnce({ "4": "Annie", "64": "Lee Sin" });
    expect(await actual.api.championNames()).toEqual(
      new Map([
        [4, "Annie"],
        [64, "Lee Sin"],
      ]),
    );

    expect(invoke).toHaveBeenCalledWith("spell_names");
    expect(invoke).toHaveBeenCalledWith("perk_names");
    expect(invoke).toHaveBeenCalledWith("champion_names");
  });
});
