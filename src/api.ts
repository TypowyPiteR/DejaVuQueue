// Most do rdzenia: komendy Tauri i zdarzenia nadchodzące od supervisora.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  AppState,
  ImportCount,
  ImportProgress,
  ImportReport,
  ItemMeta,
  MatchPlayerDetail,
  NoteRecord,
  NowView,
  PlayerListRow,
  PlayerPage,
  PostgameView,
  RestoreReport,
  SettingsView,
  UpdateProgress,
} from "./types";

export const api = {
  getAppState: () => invoke<AppState | null>("get_app_state"),
  getNow: () => invoke<NowView | null>("get_now"),
  getPostgame: () => invoke<PostgameView | null>("get_postgame"),
  hideWindow: () => invoke<void>("hide_window"),
  quit: () => invoke<void>("quit"),
  openHistory: () => invoke<void>("open_history"),
  closeHistory: () => invoke<void>("close_history"),
  saveNote: (puuid: string, gameId: number, text: string) =>
    invoke<NoteRecord>("save_note", { puuid, gameId, text }),
  deleteNote: (puuid: string, gameId: number) =>
    invoke<boolean>("delete_note", { puuid, gameId }),

  // Ustawienia i pierwsze uruchomienie.
  getSettings: () => invoke<SettingsView>("get_settings"),
  /** Zmienia podane ustawienia; niepodane zostają bez zmian. */
  setSettings: (changes: { autostart?: boolean; checkUpdates?: boolean }) =>
    invoke<SettingsView>("set_settings", {
      autostart: changes.autostart ?? null,
      checkUpdates: changes.checkUpdates ?? null,
    }),
  /** Okno wyboru folderu; `null`, gdy użytkownik je zamknął. */
  chooseDataDir: () => invoke<string | null>("choose_data_dir"),
  moveDataDir: (newDir: string) => invoke<SettingsView>("move_data_dir", { newDir }),
  openDataDir: () => invoke<void>("open_data_dir"),
  /** Koniec pierwszego uruchomienia: folder (`null` — bez zmiany) i liczba meczów do importu. */
  completeSetup: (dataDir: string | null, importCount: ImportCount) =>
    invoke<void>("complete_setup", { dataDir, importCount }),
  deleteAllData: () => invoke<void>("delete_all_data"),
  /** Import najnowszych meczów; postęp przychodzi zdarzeniem `import-progress`. */
  runImport: (count: ImportCount) => invoke<ImportReport>("run_import", { count }),
  /** Zapisuje kopię danych do pliku wybranego w oknie; `null`, gdy okno zamknięto. */
  exportZip: () => invoke<string | null>("export_zip"),
  /** Wczytuje dane z pliku wybranego w oknie; `null`, gdy okno zamknięto. */
  importZip: () => invoke<RestoreReport | null>("import_zip"),

  // Aktualizacje z GitHub Releases [D7].
  /** Sprawdza teraz, czy jest nowa wersja; wynikiem jest jej numer. */
  checkUpdate: () => invoke<string | null>("check_update"),
  /** Wersja znaleziona przez ostatnie sprawdzenie (też przy starcie), jeśli jest nowsza. */
  getPendingUpdate: () => invoke<string | null>("pending_update"),
  /** Pobiera, weryfikuje i podmienia program, po czym aplikacja się restartuje; wraca od razu. */
  installUpdate: () => invoke<void>("install_update"),
  setGithubToken: (token: string) => invoke<SettingsView>("set_github_token", { token }),
  clearGithubToken: () => invoke<SettingsView>("clear_github_token"),

  // Ikona jako adres `data:image/png;base64,…`; `NotFound`, gdy nie ma klienta League ani ikony w pamięci.
  assetUrl: (kind: "champion" | "item" | "spell", id: number) =>
    invoke<string>("asset_url", { kind, id }),
  itemMeta: (id: number) => invoke<ItemMeta | null>("item_meta", { id }),
  /** Pusta fraza daje całą listę (najwięcej meczów na początku); `limit` — ilu graczy naraz. */
  searchPlayers: (query: string, limit: number = 50) =>
    invoke<PlayerListRow[]>("search_players", { query, limit }),
  playerPage: (puuid: string) => invoke<PlayerPage>("player_page", { puuid }),
  matchPlayerDetail: (gameId: number, puuid: string) =>
    invoke<MatchPlayerDetail | null>("match_player_detail", { gameId, puuid }),
  spellNames: () =>
    invoke<Record<string, string>>("spell_names").then(
      (record) => new Map(Object.entries(record).map(([id, name]) => [Number(id), name])),
    ),
  perkNames: () =>
    invoke<Record<string, string>>("perk_names").then(
      (record) => new Map(Object.entries(record).map(([id, name]) => [Number(id), name])),
    ),
  championNames: () =>
    invoke<Record<string, string>>("champion_names").then(
      (record) => new Map(Object.entries(record).map(([id, name]) => [Number(id), name])),
    ),

  minimize: () => getCurrentWindow().minimize(),
  toggleMaximize: () => getCurrentWindow().toggleMaximize(),

  onAppState: (handler: (state: AppState) => void): Promise<UnlistenFn> =>
    listen<AppState>("app-state", (event) => handler(event.payload)),
  onNow: (handler: (view: NowView) => void): Promise<UnlistenFn> =>
    listen<NowView>("now", (event) => handler(event.payload)),
  onPostgame: (handler: (view: PostgameView) => void): Promise<UnlistenFn> =>
    listen<PostgameView>("postgame", (event) => handler(event.payload)),
  onImportProgress: (handler: (step: ImportProgress) => void): Promise<UnlistenFn> =>
    listen<ImportProgress>("import-progress", (event) => handler(event.payload)),
  onOpenSettings: (handler: () => void): Promise<UnlistenFn> =>
    listen<unknown>("open-settings", () => handler()),
  /** Sprawdzanie w tle znalazło nową wersję. */
  onUpdateAvailable: (handler: (version: string) => void): Promise<UnlistenFn> =>
    listen<string>("update-available", (event) => handler(event.payload)),
  onUpdateProgress: (handler: (step: UpdateProgress) => void): Promise<UnlistenFn> =>
    listen<UpdateProgress>("update-progress", (event) => handler(event.payload)),
  onUpdateFailed: (handler: (message: string) => void): Promise<UnlistenFn> =>
    listen<string>("update-failed", (event) => handler(event.payload)),
};
