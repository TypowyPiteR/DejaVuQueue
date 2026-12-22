import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import type {
  ImportReport,
  MatchPlayerDetail,
  NoteRecord,
  PlayerListRow,
  PlayerPage,
  RestoreReport,
  SettingsView,
} from "../types";

// Most do rdzenia (Tauri) zamieniony na atrapę — testy nie dotykają aplikacji.
vi.mock("../api", () => ({
  api: {
    assetUrl: vi.fn(async (): Promise<string> => {
      throw new Error("brak klienta League");
    }),
    championNames: vi.fn(async () => new Map<number, string>()),
    itemMeta: vi.fn(async (): Promise<null> => null),
    searchPlayers: vi.fn(async (): Promise<PlayerListRow[]> => []),
    playerPage: vi.fn(async (): Promise<PlayerPage> => {
      throw new Error("brak gracza");
    }),
    matchPlayerDetail: vi.fn(async (): Promise<MatchPlayerDetail | null> => null),
    spellNames: vi.fn(async () => new Map<number, string>()),
    perkNames: vi.fn(async () => new Map<number, string>()),
    saveNote: vi.fn(async (): Promise<NoteRecord> => {
      throw new Error("brak gry");
    }),
    deleteNote: vi.fn(async () => false),
    getSettings: vi.fn(async (): Promise<SettingsView> => {
      throw new Error("brak ustawień");
    }),
    setSettings: vi.fn(async (): Promise<SettingsView> => {
      throw new Error("brak ustawień");
    }),
    chooseDataDir: vi.fn(async (): Promise<string | null> => null),
    moveDataDir: vi.fn(async (): Promise<SettingsView> => {
      throw new Error("brak ustawień");
    }),
    openDataDir: vi.fn(async (): Promise<void> => {}),
    completeSetup: vi.fn(async (): Promise<void> => {}),
    deleteAllData: vi.fn(async (): Promise<void> => {}),
    runImport: vi.fn(async (): Promise<ImportReport> => {
      throw new Error("brak klienta League");
    }),
    exportZip: vi.fn(async (): Promise<string | null> => null),
    importZip: vi.fn(async (): Promise<RestoreReport | null> => null),
    checkUpdate: vi.fn(async (): Promise<string | null> => null),
    getPendingUpdate: vi.fn(async (): Promise<string | null> => null),
    installUpdate: vi.fn(async (): Promise<void> => {}),
    setGithubToken: vi.fn(async (): Promise<SettingsView> => {
      throw new Error("brak ustawień");
    }),
    clearGithubToken: vi.fn(async (): Promise<SettingsView> => {
      throw new Error("brak ustawień");
    }),
    onUpdateAvailable: vi.fn(async () => () => {}),
    onUpdateProgress: vi.fn(async () => () => {}),
    onUpdateFailed: vi.fn(async () => () => {}),
    onImportProgress: vi.fn(async () => () => {}),
  },
}));

// Vitest bez globali: sami sprzątamy DOM po każdym teście.
afterEach(() => cleanup());
