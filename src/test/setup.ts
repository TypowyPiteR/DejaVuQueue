import "@testing-library/jest-dom/vitest";
import "../i18n";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import type {
  AppState,
  LobbyView,
  MatchPlayerDetail,
  NoteRecord,
  NowView,
  PostgameView,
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
    exportZip: vi.fn(async (): Promise<string | null> => null),
    importZip: vi.fn(async (): Promise<RestoreReport | null> => null),
    checkUpdate: vi.fn(async (): Promise<string | null> => null),
    getPendingUpdate: vi.fn(async (): Promise<string | null> => null),
    installUpdate: vi.fn(async (): Promise<void> => {}),
    getAppState: vi.fn(async (): Promise<AppState | null> => null),
    getNow: vi.fn(async (): Promise<NowView | null> => null),
    getPostgame: vi.fn(async (): Promise<PostgameView | null> => null),
    getLobby: vi.fn(async (): Promise<LobbyView | null> => null),
    openHistory: vi.fn(async (): Promise<void> => {}),
    closeHistory: vi.fn(async (): Promise<void> => {}),
    postgameActivity: vi.fn(async (): Promise<void> => {}),
    postgameEditing: vi.fn(async (): Promise<void> => {}),
    hideWindow: vi.fn(async (): Promise<void> => {}),
    restart: vi.fn(async (): Promise<void> => {}),
    quit: vi.fn(async (): Promise<void> => {}),
    onAppState: vi.fn(async () => () => {}),
    onNow: vi.fn(async () => () => {}),
    onPostgame: vi.fn(async () => () => {}),
    onLobby: vi.fn(async () => () => {}),
    onWindowSize: vi.fn(async () => () => {}),
    onOpenSettings: vi.fn(async () => () => {}),
    onUpdateAvailable: vi.fn(async () => () => {}),
    onUpdateProgress: vi.fn(async () => () => {}),
    onUpdateFailed: vi.fn(async () => () => {}),
  },
}));

// Vitest bez globali: sami sprzątamy DOM po każdym teście.
afterEach(() => cleanup());
