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

    await actual.api.setSettings({ wakeOnGame: true, windowSize: "1920x1080" });

    expect(invoke).toHaveBeenCalledWith("set_settings", {
      autostart: null,
      checkUpdates: null,
      language: null,
      wakeOnGame: true,
      windowSize: "1920x1080",
    });
  });
});
