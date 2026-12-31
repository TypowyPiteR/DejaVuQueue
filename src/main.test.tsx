import { waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { api } from "./api";
import type { SettingsView } from "./types";

const mocks = vi.hoisted(() => ({ applyLanguage: vi.fn() }));

vi.mock("./i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./i18n")>();
  return { default: actual.default, applyLanguage: mocks.applyLanguage };
});

const settings: SettingsView = {
  autostart: true,
  checkUpdates: true,
  dataDir: "C:\\Gry\\dane",
  setupDone: true,
  language: "en",
  wakeOnGame: false,
  soundOnKnownPlayer: false,
  windowSize: null,
  windowSizes: [],
  version: "0.1.0",
};

describe("main", () => {
  it("renderuje aplikację, gdy języka z ustawień nie da się zastosować", async () => {
    mocks.applyLanguage.mockRejectedValue(new Error("nieznany język"));
    vi.mocked(api.getSettings).mockResolvedValue(settings);
    document.body.innerHTML = '<div id="root"></div>';

    await import("./main");

    await waitFor(() => expect(mocks.applyLanguage).toHaveBeenCalledWith("en"));
    await waitFor(() => expect(mocks.applyLanguage).toHaveBeenCalledWith("pl"));
    await waitFor(() => expect(document.getElementById("root")?.textContent).not.toBe(""));
  });
});
