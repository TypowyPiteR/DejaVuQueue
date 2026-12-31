// Typy interfejsu — jeden do jednego z DTO w `src-tauri/src/model.rs` (camelCase).

export type View = "setup" | "now" | "postgame" | "history";

/** Zakładki w pasku okna: ekran gry („Teraz” / „Koniec gry”), historia i ustawienia. */
export type Tab = "game" | "history" | "settings";

/** Mecz poza zakresem [D17], który trwa u klienta: ekran „Teraz” mówi o nim zamiast czekać na grę. */
export type Outside = "training" | "alone" | "tft";

export interface AppState {
  clientConnected: boolean;
  /** Czy wynik sprawdzenia klienta jest już znany; `false` tylko w neutralnym stanie na starcie. */
  clientChecked: boolean;
  phase: string | null;
  view: View;
  setupDone: boolean;
  /** Tryb demo — dane przykładowe, nie z prawdziwego klienta League. */
  demo: boolean;
  /** Problem widoczny, gdy żaden mecz nie jest na ekranie. */
  problem: Problem | null;
  /** Mecz bieżącego ekranu; brak, gdy żadnego nie ma (np. po uniku w wyborze postaci). */
  gameId: number | null;
  /** Identyfikator meczu trwającego u klienta (fazy wykluczone z „ile gier temu” w `player_page`);
   *  `null`, gdy żaden mecz nie trwa. */
  inProgressGameId: number | null;
  /** „Pokaż okno aplikacji po wykryciu gry”: wyłączone zostawia użytkownika w „Historii” i w ustawieniach. */
  wakeOnGame: boolean;
  outside: Outside | null;
}

/** Problem zgłoszony przez rdzeń: klient niedostępny albo nieudana operacja. */
export interface Problem {
  kind: "unreachable" | "failure";
  /** Komunikat w języku użytkownika. */
  text: string;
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
  /** Ile meczów użytkownika zapisanych w bazie przyszło po ostatnim wspólnym (0 = poprzednia gra
   *  użytkownika); `null`, gdy wspólnego meczu nie ma. */
  gamesSinceLast: number | null;
  champions: ChampionCount[];
  notesCount: number;
}

/** Jeden wspólny mecz na karcie gracza. */
export interface MatchLine {
  gameId: number;
  createdAtMs: number;
  /** Ile meczów użytkownika zapisanych w bazie przyszło po tym meczu (0 = poprzednia gra). */
  gamesSince: number;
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
  /** Czas meczu w sekundach; `null` dla meczu-szkieletu. */
  durationS: number | null;
}

export interface NoteRecord {
  id: number;
  puuid: string;
  gameId: number;
  text: string;
  createdAtMs: number;
  updatedAtMs: number;
}

/** Wspólna podstawa graczy ekranów z ich historią wspólnych meczów i notatkami. */
export interface PlayerHistory {
  puuid: string;
  gameName: string;
  tagLine: string;
  /** `null`, gdy nie było jeszcze wspólnego meczu ze statystykami. */
  summary: Summary | null;
  lastMatch: MatchLine | null;
  latestNote: string | null;
  /** Ostatnie wspólne mecze, od najnowszego. */
  recentMatches: MatchLine[];
}

export interface NowPlayer extends PlayerHistory {
  championId: number;
  isAlly: boolean;
}

export interface NowView {
  gameId: number;
  queueName: string;
  /** Arena: klient w trakcie meczu nie dzieli graczy na drużyny — wszyscy w dwóch kolumnach po kolei. */
  arena: boolean;
  me: NowPlayer;
  allies: NowPlayer[];
  enemies: NowPlayer[];
}

/** Osoba w lobby klienta; w lobby nie ma jeszcze postaci, więc portret to ikona przywoływacza. */
export interface LobbyPlayer extends PlayerHistory {
  iconId: number;
  isMe: boolean;
}

/** Lobby klienta League: osoby, które są w nim teraz, i ich wspólna historia z użytkownikiem. */
export interface LobbyView {
  /** Nazwa kolejki albo trybu; pusta, gdy klient jej nie podał. */
  queueName: string;
  /** Ile osób zmieści się w lobby. */
  capacity: number;
  /** Użytkownik pierwszy. */
  members: LobbyPlayer[];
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
  /** Wynik drużyny tego gracza w tym meczu — sojusznicy jak użytkownik, przeciwnicy odwrotnie,
   *  w Arenie zapisany dla samego gracza; `null` w meczu-szkieletcie. */
  win: boolean | null;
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
  durationS: number | null;
}

export interface PlayerPage {
  player: Player;
  summary: Summary;
  matches: PlayerMatch[];
}

import type { Lang } from "./i18n";

/** Trzy stałe rozmiary okna (klucze z `window_size.rs`): Full HD, WQHD i 4K UHD. */
export type WindowSizeKey = "1344x840" | "1792x1120" | "2688x1680";

/** Ustawienia aplikacji i stan pierwszego uruchomienia. */
export interface SettingsView {
  autostart: boolean;
  checkUpdates: boolean;
  /** Obecny katalog z danymi. */
  dataDir: string;
  setupDone: boolean;
  /** Język interfejsu: wybrany w ustawieniach albo język systemu. */
  language: Lang;
  /** „Pokaż okno aplikacji po wykryciu gry”: okno samo się pokazuje i dostaje fokus. */
  wakeOnGame: boolean;
  /** „Dźwięk przy znanym graczu”: krótki dźwięk w wyborze bohaterów (sojusznicy) i w grze (wrogowie). */
  soundOnKnownPlayer: boolean;
  /** Rozmiar okna zastosowany teraz: jeden z trzech stałych rozmiarów (np. "1344x840");
   *  `null` — okno ma swobodny rozmiar. */
  windowSize: WindowSizeKey | null;
  /** Rozmiary do wyboru (te, które mieszczą się na monitorze), od najmniejszego. */
  windowSizes: WindowSizeKey[];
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

/** Wynik wczytania kopii danych z pliku ZIP. */
export interface RestoreReport {
  matches: number;
  /** Nazwa pliku, pod jaką została poprzednia baza, albo `null`. */
  backupFile: string | null;
}
