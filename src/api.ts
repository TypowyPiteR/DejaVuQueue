// Most do rdzenia: komendy Tauri i zdarzenia nadchodzące od supervisora.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  AppState,
  ItemMeta,
  MatchPlayerDetail,
  NoteRecord,
  NowView,
  PlayerListRow,
  PlayerPage,
  PostgameView,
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
};
