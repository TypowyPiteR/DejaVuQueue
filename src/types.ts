// Typy interfejsu — jeden do jednego z DTO w `src-tauri/src/model.rs` (camelCase).

export type View = "setup" | "now" | "postgame" | "history";

export interface AppState {
  clientConnected: boolean;
  phase: string | null;
  view: View;
  setupDone: boolean;
  /** Tryb demo — dane przykładowe, nie z prawdziwego klienta League. */
  demo: boolean;
}

export interface ChampionCount {
  championId: number;
  count: number;
}

/** Podsumowanie wspólnych meczów — liczone tylko z meczów ze statystykami. */
export interface Summary {
  matches: number;
  allies: number;
  enemies: number;
  /** Bilans z perspektywy użytkownika. */
  wins: number;
  losses: number;
  avgKda: [number, number, number] | null;
  firstAtMs: number | null;
  lastAtMs: number | null;
  champions: ChampionCount[];
  notesCount: number;
}

/** Jeden wspólny mecz na karcie gracza. */
export interface MatchLine {
  gameId: number;
  createdAtMs: number;
  queueName: string;
  isAlly: boolean;
  /** Wynik meczu z perspektywy użytkownika. */
  ownerWin: boolean;
  championId: number;
  kills: number;
  deaths: number;
  assists: number;
  /** `false` dla meczu-szkieletu: statystyki nie są jeszcze znane. */
  statsFetched: boolean;
}

export interface NoteRecord {
  id: number;
  puuid: string;
  gameId: number;
  text: string;
  createdAtMs: number;
  updatedAtMs: number;
}

export interface NowPlayer {
  puuid: string;
  gameName: string;
  tagLine: string;
  championId: number;
  isAlly: boolean;
  /** `null`, gdy nie było jeszcze wspólnego meczu ze statystykami. */
  summary: Summary | null;
  lastMatch: MatchLine | null;
  latestNote: string | null;
  /** Ostatnie wspólne mecze, od najnowszego. */
  recentMatches: MatchLine[];
}

export interface NowView {
  gameId: number;
  queueName: string;
  me: NowPlayer;
  allies: NowPlayer[];
  enemies: NowPlayer[];
}

export interface Player {
  puuid: string;
  gameName: string;
  tagLine: string;
  firstSeenMs: number;
  lastSeenMs: number;
}

export interface PlayerListRow {
  puuid: string;
  gameName: string;
  tagLine: string;
  matches: number;
  lastAtMs: number;
  lastChampionId: number;
}

export interface PlayerMatch {
  line: MatchLine;
  note: NoteRecord | null;
  /** Postać użytkownika w tym meczu. */
  myChampionId: number;
}

export interface PlayerPage {
  player: Player;
  summary: Summary;
  matches: PlayerMatch[];
}
