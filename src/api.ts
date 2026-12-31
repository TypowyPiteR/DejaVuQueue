// Most do rdzenia: komendy Tauri i zdarzenia nadchodzące od supervisora.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { Lang } from "./i18n";
import type {
  AppState,
  ItemMeta,
  LobbyView,
  MatchPlayerDetail,
  NoteRecord,
  NowView,
  PlayerListRow,
  PlayerPage,
  PostgameView,
  RestoreReport,
  SettingsView,
  UpdateProgress,
  WindowSizeKey,
} from "./types";

/** Lista z rdzenia (`{ "4": "Błysk" }`) jako mapa z numerycznymi identyfikatorami. */
function toIdMap(record: Record<string, string>): Map<number, string> {
  return new Map(Object.entries(record).map(([id, name]) => [Number(id), name]));
}

export const api = {
  getAppState: () => invoke<AppState | null>("get_app_state"),
  getNow: () => invoke<NowView | null>("get_now"),
  getPostgame: () => invoke<PostgameView | null>("get_postgame"),
  /** Lobby klienta League wysłane ostatnio; `null`, gdy klient nie ma lobby. */
  getLobby: () => invoke<LobbyView | null>("get_lobby"),
  hideWindow: () => invoke<void>("hide_window"),
  quit: () => invoke<void>("quit"),
  /** „Restartuj”: restart całego programu (w budowaniu deweloperskim przeładowuje interfejs). */
  restart: () => invoke<void>("restart_app"),
  openHistory: () => invoke<void>("open_history"),
  closeHistory: () => invoke<void>("close_history"),
  /** Akcja przy polu notatki na „Koniec gry”: rdzeń od nowa liczy czas bezczynności tego ekranu. */
  postgameActivity: () => invoke<void>("postgame_activity"),
  /** Pole notatki na „Koniec gry” otwarte albo zamknięte: otwarte wstrzymuje w rdzeniu zegar
   *  bezczynności tego ekranu. */
  postgameEditing: (open: boolean) => invoke<void>("postgame_editing", { open }),
  saveNote: (puuid: string, gameId: number, text: string) =>
    invoke<NoteRecord>("save_note", { puuid, gameId, text }),
  deleteNote: (puuid: string, gameId: number) =>
    invoke<boolean>("delete_note", { puuid, gameId }),

  // Ustawienia i pierwsze uruchomienie.
  getSettings: () => invoke<SettingsView>("get_settings"),
  /** Zmienia podane ustawienia; niepodane zostają bez zmian. */
  setSettings: (changes: {
    autostart?: boolean;
    checkUpdates?: boolean;
    language?: Lang;
    wakeOnGame?: boolean;
    soundOnKnownPlayer?: boolean;
    /** Klucz jednego z trzech stałych rozmiarów okna (pusty napis — największy mieszczący się
     *  na monitorze), `null` — bez zmian. */
    windowSize?: WindowSizeKey | null;
  }) =>
    invoke<SettingsView>("set_settings", {
      autostart: changes.autostart ?? null,
      checkUpdates: changes.checkUpdates ?? null,
      language: changes.language ?? null,
      wakeOnGame: changes.wakeOnGame ?? null,
      soundOnKnownPlayer: changes.soundOnKnownPlayer ?? null,
      windowSize: changes.windowSize ?? null,
    }),
  /** Okno wyboru folderu; `null`, gdy użytkownik je zamknął. */
  chooseDataDir: () => invoke<string | null>("choose_data_dir"),
  moveDataDir: (newDir: string) => invoke<SettingsView>("move_data_dir", { newDir }),
  openDataDir: () => invoke<void>("open_data_dir"),
  /** Koniec pierwszego uruchomienia: folder (`null` — bez zmiany); import historii rusza w tle. */
  completeSetup: (dataDir: string | null) => invoke<void>("complete_setup", { dataDir }),
  deleteAllData: () => invoke<void>("delete_all_data"),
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

  // Ikona jako adres `data:image/png;base64,…`; `NotFound`, gdy nie ma klienta League ani ikony w pamięci.
  assetUrl: (kind: "champion" | "item" | "spell" | "perk" | "profile", id: number) =>
    invoke<string>("asset_url", { kind, id }),
  itemMeta: (id: number) => invoke<ItemMeta | null>("item_meta", { id }),
  /** Pusta fraza daje całą listę (najwięcej meczów na początku); `limit` — ilu graczy naraz. */
  searchPlayers: (query: string, limit: number = 50) =>
    invoke<PlayerListRow[]>("search_players", { query, limit }),
  playerPage: (puuid: string) => invoke<PlayerPage>("player_page", { puuid }),
  matchPlayerDetail: (gameId: number, puuid: string) =>
    invoke<MatchPlayerDetail | null>("match_player_detail", { gameId, puuid }),
  spellNames: () => invoke<Record<string, string>>("spell_names").then(toIdMap),
  perkNames: () => invoke<Record<string, string>>("perk_names").then(toIdMap),
  championNames: () => invoke<Record<string, string>>("champion_names").then(toIdMap),

  minimize: () => getCurrentWindow().minimize(),
  toggleMaximize: () => getCurrentWindow().toggleMaximize(),

  onAppState: (handler: (state: AppState) => void): Promise<UnlistenFn> =>
    listen<AppState>("app-state", (event) => handler(event.payload)),
  /** Ekran „Teraz”: `null`, gdy po podmianie bazy nie ma dla niego bieżącego meczu. */
  onNow: (handler: (view: NowView | null) => void): Promise<UnlistenFn> =>
    listen<NowView | null>("now", (event) => handler(event.payload)),
  /** Ekran „Koniec gry”: `null`, gdy po podmianie bazy nie ma meczu do pokazania. */
  onPostgame: (handler: (view: PostgameView | null) => void): Promise<UnlistenFn> =>
    listen<PostgameView | null>("postgame", (event) => handler(event.payload)),
  /** Rozmiar okna zmienił się w rdzeniu: klucz rozmiaru albo `null` (okno swobodne). */
  onWindowSize: (handler: (size: WindowSizeKey | null) => void): Promise<UnlistenFn> =>
    listen<WindowSizeKey | null>("window-size", (event) => handler(event.payload)),
  /** Lobby klienta: obraz, gdy klient lobby ma; `null`, gdy go nie ma. */
  onLobby: (handler: (view: LobbyView | null) => void): Promise<UnlistenFn> =>
    listen<LobbyView | null>("lobby", (event) => handler(event.payload)),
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
