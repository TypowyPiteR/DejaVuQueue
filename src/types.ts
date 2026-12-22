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

export interface PostgamePlayer {
  puuid: string;
  gameName: string;
  tagLine: string;
  championId: number;
  isAlly: boolean;
  /** `null` w meczu-szkieletcie. */
  kills: number | null;
  deaths: number | null;
  assists: number | null;
  /** Wspólne mecze łącznie z tym. */
  matchesAfter: number;
  /** Notatka z tego meczu. */
  note: NoteRecord | null;
  /** Notatki o graczu z wcześniejszych meczów. */
  olderNotesCount: number;
}

/** Ekran „Koniec gry”: zakończony mecz i notatki do graczy z tego meczu. */
export interface PostgameView {
  gameId: number;
  queueName: string;
  /** `null`, dopóki statystyki nie są dostępne. */
  ownerWin: boolean | null;
  durationS: number | null;
  me: PostgamePlayer;
  /** Sojusznicy, potem przeciwnicy; bez użytkownika. */
  players: PostgamePlayer[];
}

/** Przedmiot z listy klienta League. */
export interface ItemMeta {
  id: number;
  name: string;
  iconPath: string;
  /** `null` dla przedmiotów bez ceny (np. dodatki). */
  priceTotal: number | null;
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

/** Statystyki gracza z jednego meczu. */
export interface PlayerStats {
  champLevel: number;
  kills: number;
  deaths: number;
  assists: number;
  goldEarned: number;
  totalDamageDealtToChampions: number;
  magicDamageDealtToChampions: number;
  physicalDamageDealtToChampions: number;
  trueDamageDealtToChampions: number;
  totalDamageTaken: number;
  damageSelfMitigated: number;
  totalHeal: number;
  timeCCingOthers: number;
  totalMinionsKilled: number;
  visionScore: number;
  wardsPlaced: number;
  wardsKilled: number;
  turretKills: number;
  inhibitorKills: number;
  doubleKills: number;
  tripleKills: number;
  quadraKills: number;
  pentaKills: number;
  largestKillingSpree: number;
  longestTimeSpentLiving: number;
  firstBloodKill: boolean | null;
  firstTowerKill: boolean | null;
}

/** Wszystko o występie gracza w meczu — rozwinięty mecz w „Historia”. */
export interface MatchPlayerDetail {
  /** Siedem slotów; indeks 6 to przedmiot dodatkowy. `null` = pusty slot. */
  items: Array<number | null>;
  spells: Array<number | null>;
  /** `null`, gdy tryb nie używa run. */
  perks: number[] | null;
  perkPrimaryStyle: number | null;
  perkSubStyle: number | null;
  stats: PlayerStats;
  teamKills: number;
  teamGold: number;
  durationS: number | null;
}

export interface PlayerPage {
  player: Player;
  summary: Summary;
  matches: PlayerMatch[];
}

/** Ustawienia aplikacji i stan pierwszego uruchomienia. */
export interface SettingsView {
  autostart: boolean;
  checkUpdates: boolean;
  /** Obecny katalog z danymi. */
  dataDir: string;
  setupDone: boolean;
  /** Czy ustawiono token GitHuba do aktualizacji. */
  githubTokenSet: boolean;
  /** Wersja tego programu. */
  version: string;
}

/** Etapy zdarzenia `update-progress`. */
export type UpdateStage = "checking" | "downloading" | "installing" | "none";

export interface UpdateProgress {
  stage: UpdateStage;
  /** Przy pobieraniu: procent. */
  detail: number | null;
}

/** Liczba meczów do zaimportowania: `0` — żadnego, `null` — wszystkie. */
export type ImportCount = number | null;

export interface ImportProgress {
  /** Ile meczów już pobrano. */
  done: number;
  /** Ile meczów zostanie pobrane łącznie (limit albo tyle, ile klient pokazał). */
  total: number;
}

export interface ImportReport {
  /** Pobrane i zapisane mecze (także dokończone szkielety). */
  fetched: number;
  skippedExisting: number;
  /** Mecze poza zakresem [D17]: TFT, trening, sami boty. */
  skippedFiltered: number;
  newPlayers: number;
  /** Mecze, których klient jeszcze nie ma. */
  failed: number;
}

/** Wynik wczytania kopii danych z pliku ZIP. */
export interface RestoreReport {
  matches: number;
  /** Nazwa pliku, pod jaką została poprzednia baza, albo `null`. */
  backupFile: string | null;
}
