# Déjà Queue — plan budowy aplikacji

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Zbudować aplikację Windows „Déjà Queue”, która sama wykrywa mecze League of Legends, pokazuje z kim się gra i jak wyglądały wcześniejsze spotkania, pozwala pisać notatki po meczu i przeglądać historię, aktualizuje się z GitHuba i działa z rozpakowanego zipa.

**Architecture:** Tauri 2. Rdzeń w Ruście odnajduje klienta League, łączy się z jego lokalnym API (HTTPS + WebSocket), prowadzi automat stanów gry, zapisuje SQLite w folderze wybranym przez użytkownika i emituje gotowe widoki do interfejsu. Interfejs w React + TypeScript w WebView2 pokazuje trzy ekrany („Teraz”, „Koniec gry”, „Historia”), własny pasek okna i ustawienia; z klientem League rozmawia wyłącznie rdzeń.

**Tech Stack:** Rust (stable, MSVC), Tauri 2 (wtyczki: updater, dialog, autostart, single-instance), tokio, reqwest, tokio-tungstenite + tokio-rustls, rusqlite (bundled), sysinfo, serde; React 19 + TypeScript + Vite, Vitest + React Testing Library; GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-22-deja-queue-design.md`

## Global Constraints

- Tylko Windows 11, 64-bit. Node 26 i npm są zainstalowane; Rust, cargo i Build Tools Visual Studio nie są i trzeba je zainstalować. WebView2 jest (159.x).
- Aplikacja działa bez uprawnień administratora; instalacja narzędzi deweloperskich wymaga ich raz.
- Do klienta League wyłącznie `GET` i subskrypcja WebSocket; żadnych zapisów.
- Poświadczenia klienta tylko z wiersza poleceń `LeagueClientUx.exe`: `--app-port=(\d+)`, `--remoting-auth-token=([^"\s]+)`. Nigdy nie logować ani nie zapisywać tokenów z tego wiersza (są tam też `--riotclient-auth-token` i `--riotgamesapi-settings`).
- Adres klienta to zawsze `127.0.0.1`; akceptowanie certyfikatu self-signed jest dozwolone wyłącznie dla tego adresu.
- Żadnych danych o graczach poza folderem danych; jedyny ruch wychodzący to GitHub przy aktualizacjach. Brak telemetrii.
- Interfejs wyłącznie po polsku. Teksty stałe: „Sojusznik”, „Przeciwnik”, „Wygrana”, „Przegrana”, „Historia”, „Koniec gry”, „Czekam na rozpoczęcie gry”, „Klient League nie jest uruchomiony”, „Wspólne mecze”, „K/D/A”. Liczba meczów: „1 mecz”, „2 mecze”, „5 meczów”. Znaczniki wyświetlane wersalikami.
- Zakres zapisu [D17]: każdy mecz League zalogowanego konta z co najmniej jednym innym człowiekiem; bez botów (uczestnicy bez `puuid`), bez TFT, powtórek, oglądania i samotnego treningu.
- Relacja [D18]: sojusznik = ta sama drużyna co użytkownik; przeciwnik = każda inna.
- Rozmiar pakietu poniżej 15 MB; pamięć przy widocznym oknie poniżej 150 MB.
- Do repozytorium nie trafiają: `Development API Key.txt`, `.superpowers/`, `node_modules/`, `target/`, klucz podpisu aktualizacji.
- Commity po każdym zadaniu na gałęzi roboczej; push tylko na wyraźną prośbę użytkownika.

## Review Focus

1. **Token zakończony cudzysłowem w wierszu poleceń** — klient odpowiada 401, gdy wyrażenie łapie znak za dużo. Test w zadaniu 3.
2. **`gameflow/session` w `Lobby` zwraca poprzedni mecz** — nie wolno zapisać szkieletu ani przełączyć ekranu dla starego `gameId`. Test w zadaniu 7.
3. **Mecz z botami albo tylko z użytkownikiem** — boty nie mają `puuid`; dwa boty w jednym meczu nie mogą kolidować w kluczu, mecz bez drugiego człowieka nie może być zapisany. Test w zadaniu 6.
4. **Klient zniknie w trakcie odpytywania o statystyki albo aplikacja nie działała podczas meczu** — nic się nie psuje, a brakujące mecze są dociągane przy następnym połączeniu. Testy w zadaniach 9 i 16.
5. **Notatka pusta albo z samymi białymi znakami, notatka z nowymi liniami i znakami cudzysłowu** — pusta jest odrzucana, reszta zapisywana dosłownie. Test w zadaniu 11.

---

## Etap A — pętla główna: wykrycie meczu i ekran „Teraz”

### Task 1: Narzędzia, repozytorium i szkielet Tauri

**Files:**
- Modify: `.gitignore` (dodać `target/` — już jest; dodać `*.key`, `ci/*.key`)
- Create: `package.json`, `vite.config.ts`, `tsconfig.json`, `index.html`, `src/` (szkielet React), `src-tauri/` (`Cargo.toml`, `tauri.conf.json`, `capabilities/default.json`, `build.rs`, `icons/`, `src/main.rs`, `src/lib.rs`)

- [ ] **Step 1: Zainstalować narzędzia deweloperskie (wymaga zgody użytkownika na podniesienie uprawnień)**

Run: `winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements`
Run: `winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"` (jeśli identyfikator nie istnieje: `winget search VisualStudio.BuildTools` i użyć bieżącego)
Expected: po otwarciu nowego terminala `rustc -V` i `cargo -V` drukują wersje; `cargo new probe --bin && cd probe && cargo run` w katalogu tymczasowym drukuje `Hello`.

- [ ] **Step 2: Pierwszy commit na `main` i gałąź robocza**

Run: `git add .gitignore docs && git commit -m "docs: projekt aplikacji Déjà Queue" && git checkout -b feat/app`
Expected: `git log --oneline` pokazuje jeden commit; `git status` czysty poza `Development API Key.txt` (ignorowany).

- [ ] **Step 3: Szkielet Tauri 2 (React + TypeScript) w katalogu repozytorium**

Run w katalogu tymczasowym: `npm create tauri-app@latest deja-queue-app -- --template react-ts --manager npm --yes`
Przenieść całą zawartość (z plikami ukrytymi, bez `.git`) do katalogu repozytorium. W `package.json` ustawić `"name": "dejavu-queue"`, `"version": "0.1.0"`, skrypt `"tauri": "tauri"`.
W `src-tauri/Cargo.toml`: `[package] name = "dejavu-queue"`, `version = "0.1.0"`. W `src-tauri/tauri.conf.json`: `"productName": "Déjà Queue"`, `"version": "0.1.0"`, `"identifier": "pl.dejavuqueue.app"`.
Run: `npm install && cargo test --manifest-path src-tauri/Cargo.toml`
Expected: oba polecenia kończą się sukcesem.

- [ ] **Step 4: Uruchomić szkielet**

Run: `npm run tauri dev`
Expected: otwiera się okno z treścią szablonu; `cargo test` nadal przechodzi. Zamknąć.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "chore: szkielet Tauri 2 (React + TypeScript)"
```

### Task 2: Model domenowy, konfiguracja i schemat bazy

**Files:**
- Create: `src-tauri/src/error.rs`, `src-tauri/src/model.rs`, `src-tauri/src/config.rs`, `src-tauri/src/db/mod.rs`, `src-tauri/src/db/schema.sql`
- Test: `src-tauri/src/model.rs` (testy w module), `src-tauri/src/config.rs`, `src-tauri/src/db/mod.rs`

**Interfaces:**
- Produces: `pub enum AppError { Lcu(LcuError), Db(rusqlite::Error), Io(std::io::Error), Json(serde_json::Error), Http(reqwest::Error), EmptyNote, NotFound(String), InvalidData(String) }` z `impl From<…>`; `pub type AppResult<T> = Result<T, AppError>;`
- Produces (model.rs, wszystkie z `#[serde(rename_all = "camelCase")]`):
  - `Account { puuid, game_name, tag_line, last_seen_ms: i64 }`, `Player { puuid, game_name, tag_line, first_seen_ms, last_seen_ms }`
  - `MatchRecord { game_id: i64, account_puuid, created_at_ms: i64, duration_s: Option<i64>, queue_id: i64, queue_name, map_id: i64, owner_team: i64, owner_win: Option<bool>, game_version: Option<String>, stats_fetched: bool, players: Vec<MatchPlayerRecord> }`
  - `MatchPlayerRecord { puuid, team: i64, is_owner: bool, champion_id: i64, kills: Option<i32>, deaths: Option<i32>, assists: Option<i32>, win: Option<bool>, spell1_id: Option<i64>, spell2_id: Option<i64>, perks: Option<[i64; 6]>, perk_primary_style: Option<i64>, perk_sub_style: Option<i64>, stats_json: Option<String> }`
  - `NoteRecord { id: i64, puuid, game_id: i64, text, created_at_ms, updated_at_ms }`
- Produces (config.rs): `pub fn data_dir() -> AppResult<PathBuf>` (wartość `DataDir` z `HKCU\Software\DejaVuQueue`, a przy jej braku `<katalog exe>\dane`); `pub fn set_data_dir(path: &Path) -> AppResult<()>` (zapisuje wartość rejestru); `pub struct Config { autostart: bool, check_updates: bool, setup_done: bool }` z `Config::load(data_dir)`, `Config::save(&self, data_dir)`, `Default` = `{ true, true, false }`.
- Produces (db): `pub struct Db(pub rusqlite::Connection);` `pub fn open(data_dir: &Path) -> AppResult<Db>` (plik `dejavu-queue.sqlite`, `journal_mode=WAL`, migracje z `schema.sql`); `pub fn open_in_memory() -> AppResult<Db>`.

- [ ] **Step 1: Napisać testy, które nie przechodzą**

W `config.rs`: `default_data_dir_without_registry_is_exe_dir_dane`, `set_then_get_data_dir_roundtrips` (przez cechę `trait RegKey { fn get(&self, v: &str) -> Option<String>; fn set(&self, v: &str, s: &str); }` z implementacją w pamięci), `config_roundtrip`.
W `db/mod.rs`: `migrations_are_idempotent` (otwarcie dwa razy na tym samym katalogu tymczasowym), `schema_has_five_tables` (`account`, `player`, `match`, `match_player`, `note` — sprawdzić `SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN (…)` == 5).

- [ ] **Step 2: Uruchomić: `cargo test --manifest-path src-tauri/Cargo.toml` — kompilacja fails na brakujących nazwach**

- [ ] **Step 3: Zaimplementować `error.rs`, `model.rs`, `config.rs`, `db/schema.sql`, `db/mod.rs`**

`schema.sql`: klucze główne i unikalności zgodne ze spec §7.4; `match_player` bez wierszy bez `puuid` wymusza `CHECK (length(puuid) > 0)`; `note` ma `UNIQUE (puuid, game_id)`; indeksy na `match_player(puuid)`, `match(account_puuid, created_at_ms)`, `note(puuid)`.

- [ ] **Step 4: `cargo test` — wszystkie przechodzą**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: model domenowy, konfiguracja i schemat bazy"`

### Task 3: Odnajdowanie klienta League i poświadczenia

**Files:**
- Create: `src-tauri/src/lcu/mod.rs`, `src-tauri/src/lcu/finder.rs`
- Test: `src-tauri/src/lcu/finder.rs`

**Interfaces:**
- Produces: `pub struct Credentials { pub port: u16, pub token: String }` (Debug maskuje token jako `***`); `pub fn parse_credentials(cmdline: &str) -> Option<Credentials>`; `pub fn find_client() -> Option<Credentials>` (sysinfo: procesy o nazwie `LeagueClientUx.exe`; argumenty łączone spacją).

- [ ] **Step 1: Testy**

```rust
#[test] fn token_ended_by_quote_is_cut_exactly() { let c = parse_credentials(r#"..."--app-port=51946" "--remoting-auth-token=TOKEN-Z-TESTOW" ..."#).unwrap(); assert_eq!(c.port, 51946); assert_eq!(c.token, "gUy9BXj6muQqhQhooK26pQ"); }
#[test] fn token_ended_by_space_is_cut_exactly() { … "--remoting-auth-token=abc123 " … assert_eq!(c.token, "abc123"); }
#[test] fn missing_port_or_token_returns_none()
#[test] fn token_never_appears_in_debug_output() { assert!(!format!("{:?}", creds).contains("abc123")); }
```

- [ ] **Step 2: `cargo test finder` — fails**

- [ ] **Step 3: Zaimplementować `parse_credentials` (regex `--app-port=(\d+)` i `--remoting-auth-token=([^"\s]+)`) i `find_client`**

- [ ] **Step 4: `cargo test finder` — PASS**

- [ ] **Step 5: Commit** — `feat: odnajdowanie klienta League i odczyt poświadczeń`

### Task 4: Klient HTTP LCU i typowane endpointy

**Files:**
- Create: `src-tauri/src/lcu/http.rs`, `src-tauri/src/lcu/api.rs`, `src-tauri/src/lcu/raw.rs`
- Create: `src-tauri/tests/mock_lcu.rs`, `src-tauri/tests/lcu_http.rs`, `src-tauri/examples/capture_fixtures.rs`, `src-tauri/tests/fixtures/*.json`
- Modify: `src-tauri/Cargo.toml` (reqwest `default-features = false, features = ["json", "rustls-tls"]`; dev: `rcgen`, `tokio-rustls`, `http-body-util` lub równoważny serwer testowy)

**Interfaces:**
- Consumes: `Credentials` (zadanie 3), `AppError` (zadanie 2).
- Produces: `pub struct LcuClient`; `impl LcuClient { pub fn new(creds: &Credentials) -> AppResult<Self>; pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> AppResult<T>; pub async fn get_bytes(&self, path: &str) -> AppResult<Vec<u8>>; }` — Basic `riot:<token>`, akceptacja certyfikatu tylko dla hosta `127.0.0.1`, timeout 5 s; błąd 401 → `AppError::Lcu(LcuError::Unauthorized)`.
- Produces (api.rs): `pub async fn phase(&self) -> AppResult<String>`, `session(&self) -> AppResult<GameflowSession>`, `current_summoner(&self) -> AppResult<CurrentSummoner>`, `summoner(&self, summoner_id: u64) -> AppResult<Summoner>`, `match_index(&self, beg: u32, end: u32) -> AppResult<MatchIndex>`, `full_match(&self, game_id: i64) -> AppResult<FullMatch>`, `queues(&self) -> AppResult<Vec<QueueInfo>>`.
- Produces (raw.rs, `#[serde(default)]` na każdym polu poza wymienionymi jako wymagane): `GameflowSession { phase: String, game_data: GameflowGameData { game_id: i64, queue: QueueInfo, team_one: Vec<TeamPlayer>, team_two: Vec<TeamPlayer> } }`, `TeamPlayer { puuid: String, summoner_id: u64, champion_id: i64 }`, `CurrentSummoner { puuid, game_name, tag_line, summoner_id }`, `Summoner { puuid, game_name, tag_line }`, `MatchIndex { game_count: u32, games: Vec<IndexGame { game_id: i64, created_at_ms: i64, duration_s, queue_id, map_id, game_mode }> }`, `FullMatch { participant_identities: Vec<Identity { participant_id, player { puuid, game_name, tag_line } }>, participants: Vec<Participant { participant_id, champion_id, spell1_id, spell2_id, team_id, stats: serde_json::Value }>, teams: Vec<Team { team_id, win: String }>, queue_id, map_id, game_duration, game_creation, game_version }`, `QueueInfo { id, description, map_id }`.
- Produces (tests/mock_lcu.rs): `pub struct MockLcu { pub port: u16, pub token: String, pub hits: Arc<Mutex<Vec<String>>> }` z `MockLcu::start(routes: Vec<(String, String)>)` (ścieżka → treść odpowiedzi), serwer HTTPS z certyfikatem self-signed i kontrolą nagłówka Authorization.

- [ ] **Step 1: Zebrać próbki z prawdziwego klienta (punkt kontrolny: klient League musi być uruchomiony)**

Run: `cargo run --manifest-path src-tauri/Cargo.toml --example capture_fixtures`
Oczekiwany wynik: pliki `tests/fixtures/phase.json`, `session.json`, `current-summoner.json`, `match-index.json`, `full-match.json`, `queues.json` z anonimizacją (przykład podmienia `puuid`, `gameName`, `tagLine`, `summonerId` na wartości `fixture-*`).
Użytkownik wchodzi na ekran wyboru postaci, żeby `session.json` zawierał drużyny.

- [ ] **Step 2: Testy**

W `lcu_http.rs`: `get_json_parses_fixture` (mock zwraca `fixtures/phase.json`, wynik `"ChampSelect"`), `wrong_token_is_unauthorized` (mock z innym tokenem → `AppError::Lcu(LcuError::Unauthorized)`), `each_fixture_deserializes` (każdy z pięciu plików deserializuje się do swojego typu), `session_after_game_still_has_game_id` (fixture z `Lobby` ma `game_data.game_id`).

- [ ] **Step 3: `cargo test --test lcu_http` — fails**

- [ ] **Step 4: Zaimplementować serwer testowy, `LcuClient`, `api.rs`, `raw.rs`**

- [ ] **Step 5: `cargo test --test lcu_http` — PASS**

- [ ] **Step 6: Commit** — `feat: klient HTTP lokalnego API klienta League`

### Task 5: WebSocket LCU i sprawdzenie zdarzeń fazy

**Files:**
- Create: `src-tauri/src/lcu/ws.rs`, `src-tauri/examples/ws_probe.rs`, `docs/lcu-notes.md`
- Modify: `src-tauri/tests/mock_lcu.rs` (obsługa WebSocket)
- Test: `src-tauri/src/lcu/ws.rs`, `src-tauri/tests/lcu_ws.rs`

**Interfaces:**
- Consumes: `Credentials`.
- Produces: `pub enum LcuEvent { PhaseChanged(String), Other }`; `pub fn parse_event(text: &str) -> LcuEvent` (akceptuje koperty `{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":…,"data":"ChampSelect"}` i `{"eventName":"OnJsonApiEvent","uri":…,"data":…}`; `data` może być tekstem albo obiektem z polem `phase`); `pub async fn connect(creds: &Credentials) -> AppResult<EventStream>`; `pub struct EventStream` z `pub async fn next(&mut self) -> Option<LcuEvent>` i automatycznym ponownym połączeniem z odstępem rosnącym 1 s → 30 s; `pub const WS_PHASE_EVENTS: bool` (patrz krok 3).

- [ ] **Step 1: Testy**

`parse_event_reads_both_envelopes`, `parse_event_ignores_unrelated_uris`, `parse_event_reads_data_as_object`. W `lcu_ws.rs`: `stream_yields_phase_events_from_mock` (mock wysyła dwie wiadomości), `stream_reconnects_after_mock_restarts` (zamknięcie i ponowne uruchomienie mocka na tym samym porcie → kolejne zdarzenie jest dostarczone).

- [ ] **Step 2: `cargo test ws` — fails, potem zaimplementować i doprowadzić do PASS**

- [ ] **Step 3: Sprawdzić na żywo (punkt kontrolny: klient League uruchomiony)**

Run: `cargo run --example ws_probe` — drukuje surowe wiadomości przez 90 s. Użytkownik w tym czasie wchodzi do wyboru postaci i wychodzi.
Oczekiwany wynik: przy zmianie fazy przychodzi wiadomość z `uri` równym `/lol-gameflow/v1/gameflow-phase`. Zapisać próbkę i wniosek w `docs/lcu-notes.md`.
Jeśli taka wiadomość nie przychodzi: ustawić `WS_PHASE_EVENTS = false` — od tej pory fazę podaje odpytywanie co 5 s (zadanie 9 obsługuje oba przypadki) i zapisać to w `docs/lcu-notes.md`.

- [ ] **Step 4: Commit** — `feat: strumień zdarzeń klienta League`

### Task 6: Filtry meczu i mapowanie odpowiedzi

**Files:**
- Create: `src-tauri/src/matches/mod.rs`
- Test: `src-tauri/src/matches/mod.rs`

**Interfaces:**
- Consumes: `raw::*`, `model::*`.
- Produces: `pub fn skeleton_from_session(session: &GameflowSession, account: &CurrentSummoner, names: &HashMap<String, Summoner>) -> Option<MatchRecord>` — `None`, gdy mecz nie podlega zapisowi [D17]; `pub fn is_recorded_game(session: &GameflowSession) -> bool`; `pub fn merge_full_match(rec: &mut MatchRecord, full: &FullMatch) -> AppResult<()>`; `pub const TFT_MAP_ID: i64 = 22`.

- [ ] **Step 1: Testy**

```rust
#[test] fn bots_without_puuid_are_excluded_and_do_not_collide() // dwóch uczestników z puid "", trzech ludzi → players.len() == 3
#[test] fn game_with_owner_and_only_bots_is_not_recorded() // is_recorded_game == false, skeleton_from_session == None
#[test] fn tft_session_is_not_recorded() // map_id == 22
#[test] fn owner_team_comes_from_owner_participant_and_relation_from_team_equality() // cztery drużyny: is_ally dla tej samej drużyny
#[test] fn win_comes_from_teams_entry_for_owner_team() // "Win" → owner_win = Some(true)
#[test] fn merge_fills_stats_and_keeps_skeleton_fields()
#[test] fn full_match_without_stats_fields_maps_to_none_not_error()
```

- [ ] **Step 2: `cargo test matches` — fails**

- [ ] **Step 3: Zaimplementować; reguła [D17]: zapis gdy `map_id != TFT_MAP_ID` i liczba uczestników z niepustym `puuid` innych niż użytkownik ≥ 1 (sesja bez listy graczy traktowana jako „do potwierdzenia po pełnym meczu”)**
Udokumentować w `docs/lcu-notes.md`, które `map_id`/`queue_id` widziano u użytkownika (ARAM ma mapę 12, Summoner's Rift 11).

- [ ] **Step 4: `cargo test matches` — PASS**

- [ ] **Step 5: Commit** — `feat: filtry meczu i mapowanie danych klienta`

### Task 7: Automat stanów gry

**Files:**
- Create: `src-tauri/src/flow/mod.rs`, `src-tauri/src/flow/state.rs`
- Test: `src-tauri/src/flow/state.rs`

**Interfaces:**
- Produces: `pub enum View { Setup, Now, Postgame, History }`; `pub enum Input { ClientGone, Connected, Phase(String), Session(Box<GameflowSession>), SkeletonSaved(i64), FullMatchSaved(i64), StatsFailed(i64), OpenHistory, CloseHistory }`; `pub enum Effect { ShowView(View), ShowWindow, SaveSkeleton(i64), LoadSession, StartStats(i64), StopStats, StartBackfill, EmitState }`; `pub struct Machine { pub fn new(setup_done: bool) -> Self, pub fn view(&self) -> View, pub fn step(&mut self, input: Input) -> Vec<Effect> }`.

- [ ] **Step 1: Testy**

```rust
#[test] fn session_in_lobby_with_old_game_id_saves_nothing() // wcześniej SkeletonSaved(1); Session(game_id 1) → efekty bez SaveSkeleton i bez ShowView
#[test] fn new_game_in_champ_select_shows_now_and_saves_skeleton() // Session(game_id 2) → zawiera ShowView(Now), ShowWindow, SaveSkeleton(2), LoadSession
#[test] fn game_detected_while_history_is_open_switches_to_now() // OpenHistory, potem Session(nowy) → ShowView(Now)  [D2]
#[test] fn end_of_game_shows_postgame_and_starts_stats() // Phase("EndOfGame") → ShowView(Postgame), StartStats(id)
#[test] fn stats_failure_keeps_postgame_and_schedules_backfill() // StatsFailed → bez ShowView, zawiera StartBackfill
#[test] fn postgame_stays_until_next_game_or_history() // Phase("Lobby") → brak ShowView; OpenHistory → ShowView(History)
#[test] fn replay_and_watching_phases_change_nothing()
#[test] fn client_gone_stops_stats_and_emits_state()
```

- [ ] **Step 2: `cargo test flow` — fails**
- [ ] **Step 3: Zaimplementować `Machine` (czysta logika, bez wejścia/wyjścia)**
- [ ] **Step 4: `cargo test flow` — PASS**
- [ ] **Step 5: Commit** — `feat: automat stanów gry`

### Task 8: Zapis i odczyt meczów i graczy

**Files:**
- Create: `src-tauri/src/db/matches.rs`, `src-tauri/src/db/players.rs`, `src-tauri/src/db/summary.rs`
- Test: w tych plikach

**Interfaces:**
- Consumes: `Db`, `model::*`.
- Produces: `pub fn upsert_skeleton(conn: &Connection, rec: &MatchRecord) -> AppResult<()>` (idempotentny; nie nadpisuje pól już wypełnionych); `pub fn upsert_full(conn: &Connection, rec: &MatchRecord) -> AppResult<()>` (ustawia `stats_fetched = 1`); `pub fn has_match(conn, game_id) -> AppResult<bool>`; `pub fn get_match(conn, game_id) -> AppResult<Option<MatchRecord>>`; `pub fn search_players(conn, account_puuid: &str, query: &str, limit: u32) -> AppResult<Vec<PlayerListRow>>`; `pub fn player_page(conn, account_puuid: &str, puuid: &str) -> AppResult<PlayerPage>`.
- Produces (model.rs, dołożone): `PlayerListRow { puuid, game_name, tag_line, matches: u32, last_at_ms: i64, last_champion_id: i64 }`, `Summary { matches, allies, enemies, wins, losses: u32, avg_kda: Option<[f32; 3]>, first_at_ms: Option<i64>, last_at_ms: Option<i64>, champions: Vec<ChampionCount { champion_id, count }>, notes_count: u32 }`, `MatchLine { game_id, created_at_ms, queue_name, is_ally, owner_win: bool, champion_id, kills, deaths, assists: i32, stats_fetched: bool }`, `PlayerPage { player: Player, summary: Summary, matches: Vec<PlayerMatch { line: MatchLine, note: Option<NoteRecord>, my_champion_id: i64 }> }`.
- `Summary` liczy się wyłącznie z meczów z `stats_fetched = 1`.

- [ ] **Step 1: Testy**

```rust
#[test] fn skeleton_then_full_yields_one_row_with_stats()
#[test] fn upserting_the_same_match_twice_changes_nothing()
#[test] fn summary_ignores_matches_without_stats()
#[test] fn summary_counts_allies_and_enemies_by_team() // 3 sojusznika, 1 przeciwnik
#[test] fn search_finds_fragment_case_insensitively() // "zeba" → wiersz z "Zębak#EUNE"
#[test] fn search_returns_empty_for_short_query() // puste zapytanie → pusty wektor
```

- [ ] **Step 2: `cargo test db` — fails**
- [ ] **Step 3: Zaimplementować**
- [ ] **Step 4: `cargo test db` — PASS**
- [ ] **Step 5: Commit** — `feat: zapis meczów, graczy i podsumowań`

### Task 9: Supervisor — pętla pracy i widok „Teraz”

**Files:**
- Create: `src-tauri/src/flow/supervisor.rs`, `src-tauri/src/flow/now.rs`
- Modify: `src-tauri/tests/mock_lcu.rs` (sekwencje faz), `src-tauri/src/model.rs`
- Test: `src-tauri/tests/supervisor.rs`

**Interfaces:**
- Consumes: `find_client` (3), `LcuClient` i `api::*` (4), `connect` strumienia (5), `matches::*` (6), `Machine` (7), `db::*` (8).
- Produces: `pub trait Emitter { fn emit(&self, event: &'static str, payload: &str); }`; `pub struct Supervisor { pub fn new(db: Db, emitter: Arc<dyn Emitter + Send + Sync>) -> Self, pub async fn run(self, creds_source: Arc<dyn Fn() -> Option<Credentials> + Send + Sync>) }`; `pub async fn wait_for_stats(lcu: &LcuClient, db: &Db, game_id: i64, emitter: &dyn Emitter)` — odpytywanie pełnego meczu z odstępami `[5, 10, 20, 40, 60, 60, …]` s do 10 minut; `pub fn build_now(db: &Db, skeleton: &MatchRecord) -> AppResult<NowView>` (podsumowania liczone bez bieżącego `game_id`).
- Produces (model.rs): `AppState { client_connected: bool, phase: Option<String>, view: View, setup_done: bool }`, `NowView { game_id, queue_name, me: NowPlayer, allies: Vec<NowPlayer>, enemies: Vec<NowPlayer> }`, `NowPlayer { puuid, game_name, tag_line, champion_id, is_ally, summary: Option<Summary>, last_match: Option<MatchLine>, latest_note: Option<String> }`.
- Zdarzenia do interfejsu: `"app-state"` (AppState), `"now"` (NowView), `"postgame"` (patrz zadanie 12).

- [ ] **Step 1: Testy integracyjne (mock LCU z sekwencją faz, baza w pamięci, `Emitter` zbierający do `Mutex<Vec<(String, String)>>`)**

```rust
#[tokio::test] async fn champ_select_new_game_emits_now_with_nine_players()
#[tokio::test] async fn lobby_with_previous_game_does_not_emit_now_for_old_game()
#[tokio::test] async fn client_disappearing_mid_stats_poll_does_not_panic_and_reconnects() // mock znika, wraca; po powrocie emituje "app-state" z client_connected == true
#[tokio::test] async fn stats_arriving_later_are_saved_exactly_once()
#[tokio::test] async fn polling_mode_detects_phase_change_without_websocket()  // WS_PHASE_EVENTS == false; czas tokio przesuwany o 5 s; mock zmienia fazę → emituje "app-state"
```

- [ ] **Step 2: `cargo test --test supervisor` — fails**
- [ ] **Step 3: Zaimplementować: pętla `run` — brak klienta → `find_client` co 5 s; klient → `Connected`, `StartBackfill` (tutaj pusty znacznik; import w zadaniu 16), strumień zdarzeń albo odpytywanie `phase()` co 5 s, gdy `WS_PHASE_EVENTS == false`; każdy efekt automatu wykonany**
- [ ] **Step 4: `cargo test --test supervisor` — PASS**
- [ ] **Step 5: Commit** — `feat: pętla pracy aplikacji i widok „Teraz”`

### Task 10: Okno bez ramki i ekran „Teraz”

**Files:**
- Modify: `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/src/lib.rs`
- Create: `src/main.tsx` (już z szkieletu; przerobić), `src/App.tsx`, `src/api.ts`, `src/types.ts`, `src/lib/format.ts`, `src/lib/players.ts`, `src/components/TopBar.tsx`, `src/components/Now.tsx`, `src/components/PlayerCard.tsx`, `src/components/Popover.tsx`, `src/components/ui/Chip.tsx`, `src/components/ui/Portrait.tsx`, `src/styles/*.css`
- Test: `src/lib/format.test.ts`, `src/lib/players.test.ts`

**Interfaces:**
- Consumes: zdarzenia `app-state`, `now`; komendy z `commands.rs` (utworzone w tym zadaniu): `#[tauri::command] pub fn get_app_state(state) -> AppState`, `get_now() -> Option<NowView>`, `hide_window(window)`, `quit(app)`.
- Produces: `src/types.ts` — typy TS1:1 z DTO w `model.rs` (camelCase); `src/api.ts`: `export const api = { getAppState, getNow, hideWindow, quit }` nad `@tauri-apps/api/core` `invoke` i `listen`.

- [ ] **Step 1: Testy Vitest**

```ts
it('formatuje daty: dziś / wczoraj / 3 dni temu / 2 miesiące temu', …)
it('odmienia liczbę meczów: 1 mecz, 2 mecze, 5 meczów', …)
it('grupuje graczy na sojuszników i przeciwników według isAlly', …)
it('oznacza gracza bez historii jako spotkanego pierwszy raz', …)
```

- [ ] **Step 2: `npm test` — fails**
- [ ] **Step 3: Port stylów z makiet (`now-layout-v23.html` — `.wd .app`, `.pcard`, `.cell`, `.chip`, `.tip`, `.rowtag`) i `build-window.mjs` (klasy `.dq*`) do `src/styles/`; `App.tsx` przełącza widoki wg `app-state.view`. W pasku okna: znak i nazwa „DÉJÀ QUEUE”, kropka stanu połączenia przy nazwie [D13], przycisk „Historia” (do zadania 14 pokazuje tylko nagłówek z wyszukiwarką), ikony okna. W spoczynku [D19] ekran „Teraz” ma tytuły kolumn i jedną linijkę: „Czekam na rozpoczęcie gry”, a gdy klient nie działa, „Klient League nie jest uruchomiony”. Pole `data-tauri-drag-region` na pasku okna pozwala przesuwać okno.**
- [ ] **Step 4: `npm test` — PASS; `npm run tauri dev` — okno bez ramki z paskiem; przyciski okna działają**

- [ ] **Step 5: Sprawdzić na żywo (punkt kontrolny: klient League uruchomiony)**

Oczekiwane: wejście do gry pokazuje karty graczy w ciągu 2 s; karty mają portrety, nazwy i historię; między grami widoczna jest linijka „Czekam na rozpoczęcie gry”.

- [ ] **Step 6: Commit** — `feat: okno bez ramki, pasek okna i ekran „Teraz”`

---

## Etap B — notatki i pozostałe ekrany

### Task 11: Notatki

**Files:**
- Create: `src-tauri/src/db/notes.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/events.rs`
- Modify: `src-tauri/src/lib.rs` (rejestracja komend), `src-tauri/src/db/mod.rs`, `src/api.ts`

**Interfaces:**
- Consumes: `Db`, `NoteRecord`, `AppError`.
- Produces: `pub fn save_note(conn: &Connection, puuid: &str, game_id: i64, text: &str) -> AppResult<NoteRecord>` — przycina białe znaki; pusty tekst → `AppError::EmptyNote`; zapis lub aktualizacja dla pary (`puuid`, `game_id`); `pub fn delete_note(conn, puuid: &str, game_id: i64) -> AppResult<bool>`; `pub fn note_for(conn, puuid: &str, game_id: i64) -> AppResult<Option<NoteRecord>>`; `pub fn older_notes_count(conn, puuid: &str, before_game_id: i64) -> AppResult<u32>`.
- Produces (commands.rs): `#[tauri::command] pub fn save_note(db: State<Db>, puuid: String, game_id: i64, text: String) -> AppResult<NoteRecord>`, `delete_note(db: State<Db>, puuid: String, game_id: i64) -> AppResult<bool>`.
- Produces (events.rs): `pub struct AppEmitter(pub AppHandle);` z implementacją `Emitter::emit` przez `tauri::Emitter::emit`.

- [ ] **Step 1: Testy**

```rust
#[test] fn empty_or_whitespace_note_is_rejected()        // "  \n\t" → Err(AppError::EmptyNote)
#[test] fn note_with_newlines_and_quotes_is_stored_verbatim()  // "linia 1\n„cytat”" odczytany dosłownie
#[test] fn saving_twice_for_same_player_and_match_updates_instead_of_duplicating()
#[test] fn delete_removes_only_that_note()
#[test] fn note_for_missing_returns_none()
```

- [ ] **Step 2: `cargo test notes` — fails**
- [ ] **Step 3: Zaimplementować i zarejestrować komendy w `generate_handler!`**
- [ ] **Step 4: `cargo test notes` — PASS**
- [ ] **Step 5: Commit** — `feat: notatki dla meczu i gracza`

### Task 12: Ekran „Koniec gry”

**Files:**
- Create: `src-tauri/src/flow/postgame.rs`, `src/components/Postgame.tsx`, `src/components/ui/IconButton.tsx`, `src/styles/postgame.css`, `src/lib/notes.ts`
- Modify: `src-tauri/src/model.rs`, `src-tauri/src/flow/supervisor.rs` (emitowanie `postgame`), `src/App.tsx`
- Test: `src/lib/notes.test.ts`, `src-tauri/src/flow/postgame.rs`

**Interfaces:**
- Produces (Rust): `pub fn build_postgame(db: &Db, rec: &MatchRecord) -> AppResult<PostgameView>`; model: `PostgameView { game_id, queue_name, owner_win: Option<bool>, duration_s: Option<i64>, me: PostgamePlayer, players: Vec<PostgamePlayer> }`, `PostgamePlayer { puuid, game_name, tag_line, champion_id, is_ally, kills: Option<i32>, deaths: Option<i32>, assists: Option<i32>, matches_after: u32, note: Option<NoteRecord>, older_notes_count: u32 }`. Supervisor emituje `"postgame"` przy wejściu w ten widok i ponownie po `FullMatchSaved`.
- Produces (TS): `export function nextFieldIndex(current: number, present: number[], direction: 1 | -1): number | null`; `export function dirtyNotes(drafts: Map<string, string>, saved: Map<string, string>, gameId: number): Array<{ puuid: string; gameId: number; text: string }>` (klucz map: `puuid`).
- Zachowania: Enter zapisuje i przechodzi do pola następnego gracza; Tab pomija; Esc zamyka pole bez zapisu; haczyk zapisuje; kosz przy nowym wpisie czyści pole i je zamyka, przy edycji usuwa zapisaną notatkę; edycja ma złote pole; kursor od razu w pierwszym polu; gdy widok ma zostać zastąpiony, `App.tsx` zapisuje wszystkie brudne pola (`dirtyNotes`) i dopiero przełącza [D20].

- [ ] **Step 1: Testy**

```ts
it('następne pole omija nieobecne pola i zwraca null na końcu', …)
it('brudne są tylko zmienione i niepuste pola', …)
```
```rust
#[test] fn postgame_lists_allies_then_enemies_and_excludes_owner_from_players()
#[test] fn postgame_keeps_none_stats_for_skeleton_match()  // kills == None, matches_after == 0
```

- [ ] **Step 2: Testy fails**
- [ ] **Step 3: Zaimplementować; port stylów z `postgame-notes-v11.html`**
- [ ] **Step 4: Testy PASS**
- [ ] **Step 5: Sprawdzić na żywo (punkt kontrolny: klient League uruchomiony)** — po meczu ekran pojawia się sam; pola statystyk uzupełniają się; notatka przetrwa restart aplikacji.
- [ ] **Step 6: Commit** — `feat: ekran „Koniec gry” z szybkimi notatkami`

### Task 13: Ikony i nazwy z klienta League

**Files:**
- Create: `src-tauri/src/lcu/assets.rs`, `src-tauri/src/db/game_data.rs`
- Modify: `src-tauri/src/lcu/api.rs` (+ `items()`, `summoner_spells()`, `perks()`), `src-tauri/src/commands.rs`, `src/api.ts` (+ `assetUrl`, `itemMeta`), `src/components/ui/Portrait.tsx`
- Test: `src-tauri/src/db/game_data.rs`, `src-tauri/tests/assets.rs`

**Interfaces:**
- Produces (db): tabela `game_data(key TEXT PRIMARY KEY, json TEXT NOT NULL, fetched_at_ms INTEGER NOT NULL)`; `pub fn game_data<T: DeserializeOwned + Serialize>(conn, key: &str, max_age_ms: i64, loader: impl FnOnce() -> AppResult<T>) -> AppResult<T>` — świeży wpis zwraca cache bez wywołania loadera; przy błędzie loadera i istniejącym wpisie zwraca wpis.
- Produces (assets.rs): `pub struct AssetCache { data_dir: PathBuf }` z `pub async fn ensure(&self, lcu: &LcuClient, kind: AssetKind, id: i64) -> AppResult<PathBuf>`; `pub enum AssetKind { Champion, Item, Spell }`; ścieżki: champion `/lol-game-data/assets/v1/champion-icons/{id}.png`, item i spell z pola `iconPath` w `items.json` / `summoner-spells.json`; plik w `<data_dir>\ikony\<kind>\<id>.png`.
- Produces (commands.rs): `#[tauri::command] pub async fn asset_url(db: State<'_, Db>, kind: String, id: i64) -> AppResult<String>` — zwraca `data:image/png;base64,…`; `#[tauri::command] pub fn item_meta(db, id: i64) -> AppResult<Option<ItemMeta { name, price_total: i64 }>>`.
- Produces (TS): `api.assetUrl(kind, id): Promise<string>` z pamięcią podręczną `Map` w module.

- [ ] **Step 1: Testy**

```rust
#[test] fn fresh_game_data_entry_skips_the_loader()        // licznik wywołań loadera == 0
#[test] fn stale_entry_calls_loader_once_and_updates_cache()
#[tokio::test] async fn asset_is_downloaded_once_and_then_served_from_disk()  // mock.liczba trafień == 1 po dwóch wywołaniach
#[tokio::test] async fn missing_asset_is_not_found_error_and_no_file_is_written()
```

- [ ] **Step 2: Testy fails**
- [ ] **Step 3: Zaimplementować; `Portrait` i ikony przedmiotów korzystają z `api.assetUrl`; brak ikony → kafelek z pierwszą literą**
- [ ] **Step 4: Testy PASS**
- [ ] **Step 5: Commit** — `feat: ikony i nazwy przedmiotów z klienta League`

### Task 14: Ekran „Historia”

**Files:**
- Create: `src-tauri/src/db/detail.rs`, `src/components/History.tsx`, `src/components/MatchDetail.tsx`, `src/styles/history.css`, `src/lib/stats.ts`
- Modify: `src-tauri/src/model.rs`, `src-tauri/src/commands.rs`, `src/api.ts`, `src/App.tsx`, `src/components/TopBar.tsx`
- Test: `src/lib/stats.test.ts`, `src-tauri/src/db/detail.rs`

**Interfaces:**
- Produces (db/detail.rs): `pub fn match_player_detail(conn, game_id: i64, puuid: &str) -> AppResult<Option<MatchPlayerDetail>>`; `pub fn match_player_details(conn, game_id: i64) -> AppResult<Vec<MatchPlayerRecord>>`.
- Produces (model.rs): `MatchPlayerDetail { items: Vec<Option<i64>> (7, indeks 6 = przedmiot dodatkowy), spells: [Option<i64>; 2], perks: Option<[i64; 6]>, perk_primary_style: Option<i64>, perk_sub_style: Option<i64>, stats: PlayerStats, team_kills: i32, team_gold: i64, duration_s: Option<i64> }`; `PlayerStats { champ_level, kills, deaths, assists, gold_earned, total_damage_dealt_to_champions, magic_damage_dealt_to_champions, physical_damage_dealt_to_champions, true_damage_dealt_to_champions, total_damage_taken, damage_self_mitigated, total_heal, time_ccing_others, total_minions_killed, vision_score, wards_placed, wards_killed, turret_kills, inhibitor_kills, double_kills, triple_kills, quadra_kills, penta_kills, largest_killing_spree, longest_time_spent_living, first_blood_kill: Option<bool>, first_tower_kill: Option<bool> }` (pola `Option` tam, gdzie klient może ich nie mieć).
- Produces (commands.rs): `search_players(query: String) -> Vec<PlayerListRow>`, `player_page(puuid: String) -> PlayerPage`, `match_player_detail(game_id: i64, puuid: String) -> Option<MatchPlayerDetail>`, `open_history()`, `close_history()`.
- Produces (TS `lib/stats.ts`): `export function killParticipation(k: number, a: number, teamKills: number): number | null` (udział w procentach, zaokrąglony; `null` przy `teamKills == 0`), `goldPerMinute(gold: number, durationS: number): number | null`, `goldShare(gold: number, teamGold: number): number | null`, `formatDuration(s: number): string` („17:40”), `averageKda(lines: Array<{ kills: number; deaths: number; assists: number }>): [string, string, string] | null` (jedno miejsce po przecinku).

- [ ] **Step 1: Testy**

```ts
it('udział w zabójstwach: 14 + 9 z 31 → 74', …)
it('złoto na minutę: 15333 w 1060 s → 866', …)
it('czas trwania 1060 s → „17:40”', …)
it('średnie K/D/A liczy się tylko z meczów ze statystykami', …)
```
```rust
#[test] fn detail_maps_items_spells_and_damage_fields_from_stats_json()
#[test] fn detail_excludes_bots_and_computes_team_totals_for_players_team()
#[test] fn detail_of_skeleton_match_is_none()
```

- [ ] **Step 2: Testy fails**
- [ ] **Step 3: Zaimplementować; port stylów z `people-list-v16.html` (lista dwuwierszowa, bloki meczów z ramką i strzałką, rozwinięcie: wyposażenie 3 + slot dodatkowy / 3, zaklęcia, runy, trzy grupy pól z liczbą nad podpisem)**
- [ ] **Step 4: Testy PASS**
- [ ] **Step 5: Sprawdzić na żywo (punkt kontrolny)** — wyszukiwanie gracza, strona gracza, rozwinięty mecz z przedmiotami i statystykami, notatki.
- [ ] **Step 6: Commit** — `feat: ekran „Historia”`

### Task 15: Zasobnik, autostart i pokazywanie okna

**Files:**
- Create: `src-tauri/src/tray.rs`
- Modify: `src-tauri/src/lib.rs` (tray, `on_window_event`, wtyczki `tauri-plugin-autostart`, `tauri-plugin-single-instance`, `tauri-plugin-dialog`), `src-tauri/Cargo.toml`, `src-tauri/capabilities/default.json`
- Test: `src-tauri/src/tray.rs`

**Interfaces:**
- Produces: `pub enum TrayAction { Open, History, Settings, Quit }`, `pub fn tray_action(id: &str) -> Option<TrayAction>`; `pub trait Autostart { fn enable(&self) -> AppResult<()>; fn disable(&self) -> AppResult<()>; fn is_enabled(&self) -> AppResult<bool>; }`, `pub fn sync_autostart(cfg: &Config, autostart: &dyn Autostart) -> AppResult<()>`.
- Zachowania: menu zasobnika „Otwórz”, „Historia”, „Ustawienia”, „Zakończ” („Ustawienia” emituje zdarzenie `"open-settings"`, po którym `App.tsx` otwiera panel ustawień nad bieżącym widokiem); `CloseRequested` → `prevent_close()` i `hide()`; `Effect::ShowWindow` → `show()`, `unminimize()`, `set_focus()`; drugi egzemplarz aplikacji skupia istniejące okno.

- [ ] **Step 1: Testy**

```rust
#[test] fn tray_ids_map_to_actions_and_unknown_id_is_none()
#[test] fn sync_autostart_enables_when_config_says_so()   // fałszywy Autostart z licznikami
#[test] fn sync_autostart_disables_when_config_says_so()
```

- [ ] **Step 2: Testy fails**
- [ ] **Step 3: Zaimplementować; uprawnienia w `capabilities/default.json`: `core:default`, `core:window:allow-minimize`, `core:window:allow-toggle-maximize`, `core:window:allow-close`, `core:window:allow-start-dragging`, `dialog:default`, `opener:default`, `autostart:allow-enable`, `autostart:allow-disable`, `autostart:allow-is-enabled`**
- [ ] **Step 4: Testy PASS; `npm run tauri dev`: krzyżyk chowa do zasobnika, menu zasobnika działa, po restarcie Windows aplikacja startuje**
- [ ] **Step 5: Commit** — `feat: zasobnik, autostart i pokazywanie okna`

---

## Etap C — pierwsze uruchomienie, import, aktualizacje, wydanie

### Task 16: Import historii i uzupełnianie braków

**Files:**
- Create: `src-tauri/src/sync/mod.rs`
- Modify: `src-tauri/src/flow/supervisor.rs` (wykonanie `StartBackfill`), `src-tauri/src/commands.rs` (`run_import`), `src-tauri/tests/mock_lcu.rs`
- Test: `src-tauri/tests/import.rs`

**Interfaces:**
- Consumes: `LcuClient::match_index`, `full_match` (zadanie 4), `merge_full_match`, `is_recorded_game` (zadanie 6), `has_match`, `upsert_full` (zadanie 8).
- Produces: `pub struct ImportReport { fetched: u32, skipped_existing: u32, skipped_filtered: u32, new_players: u32 }`, `pub struct ImportProgress { done: u32, total: u32 }`; `pub async fn import_history(lcu: &LcuClient, db: &Db, account: &Account, max: Option<u32>, progress: &dyn Fn(ImportProgress)) -> AppResult<ImportReport>` — strony indeksu po 20 (`begIndex`, `endIndex = begIndex + 19`); dla każdego `game_id` nieobecnego w bazie pobiera pełny mecz, stosuje filtr [D17], scala z istniejącym szkieletem lub tworzy nowy mecz, zapisuje, czeka 300 ms; `max == Some(0)` → zero zapytań; `pub async fn backfill_missing(lcu, db, account, progress) -> AppResult<ImportReport>` — jak wyżej z `max = Some(40)` i zatrzymaniem po pierwszej stronie indeksu, w której każdy mecz już jest w bazie; komenda `#[tauri::command] pub async fn run_import(db, count: Option<u32>) -> AppResult<ImportReport>`; zdarzenie `"import-progress"`.

- [ ] **Step 1: Testy integracyjne**

```rust
#[tokio::test] async fn imports_only_missing_matches_and_counts_requests()  // 25 meczów w indeksie, 5 w bazie → 20 pobrań meczu, 2 zapytania o indeks
#[tokio::test] async fn zero_max_makes_no_request()
#[tokio::test] async fn bot_only_match_is_skipped_and_counted_as_filtered()
#[tokio::test] async fn backfill_stops_at_first_fully_known_page()
#[tokio::test] async fn progress_is_reported_for_each_match()
```

- [ ] **Step 2: Testy fails**
- [ ] **Step 3: Zaimplementować i podpiąć: `StartBackfill` → `backfill_missing`; `run_import` → `import_history`**
- [ ] **Step 4: Testy PASS**
- [ ] **Step 5: Sprawdzić na żywo (punkt kontrolny)** — import 50 meczów z prawdziwego klienta; czas i liczba zapytań zapisane w `docs/lcu-notes.md`. Jeśli w historii jest mecz z botami: zapisać jego próbę do `tests/fixtures/` jako `full-match-bots.json` i dołożyć test `bots_in_real_fixture_have_no_puuid`.
- [ ] **Step 6: Commit** — `feat: import historii i uzupełnianie braków`

### Task 17: Pierwsze uruchomienie i ustawienia

**Files:**
- Create: `src/components/Setup.tsx`, `src/components/Settings.tsx`, `src/styles/settings.css`
- Modify: `src-tauri/src/config.rs` (+ `move_data_dir`), `src-tauri/src/commands.rs`, `src-tauri/src/flow/state.rs` (+ `Input::SetupCompleted`), `src/api.ts`, `src/App.tsx`, `src/components/TopBar.tsx` (zębatka)
- Test: `src-tauri/src/config.rs`, `src-tauri/src/flow/state.rs`

**Interfaces:**
- Produces (config.rs): `pub fn move_data_dir(from: &Path, to: &Path) -> AppResult<()>` — kopiuje `dejavu-queue.sqlite`, `config.json` i katalog `ikony`; przy błędzie usuwa częściowy cel i zostawia źródło nietknięte; `pub struct SettingsView { autostart: bool, check_updates: bool, data_dir: String, setup_done: bool, github_token_set: bool }`.
- Produces (commands.rs): `get_settings() -> SettingsView`, `set_settings(autostart: Option<bool>, check_updates: Option<bool>) -> SettingsView`, `choose_data_dir() -> Option<String>` (dialog), `move_data_dir(new_dir: String) -> SettingsView`, `complete_setup(data_dir: Option<String>, import_count: u32) -> AppResult<()>`, `delete_all_data() -> AppResult<()>`.
- Produces (state.rs): `Input::SetupCompleted` → `Machine` przechodzi z `View::Setup` do `View::Now` i zwraca `EmitState`.
- Ekran startowy [D14]: dwa pytania — folder danych (proponowany `<katalog exe>\dane`, przycisk wyboru innego) i liczba meczów do importu (0, 50, 100, 200, wszystkie; domyślnie 50). Ustawienia [D11]: autostart, sprawdzanie aktualizacji, token GitHuba, „Importuj historię”, „Folder danych” (ścieżka, zmiana, otwórz folder), „Eksportuj dane do pliku ZIP”, „Importuj dane z pliku ZIP”, „Usuń wszystkie dane”. Przy wyborze folderu w katalogu synchronizowanym (ścieżka zawiera `OneDrive` lub `Dropbox`) pokazać ostrzeżenie o uruchamianiu na dwóch komputerach naraz.

- [ ] **Step 1: Testy**

```rust
#[test] fn move_copies_database_config_and_icons()
#[test] fn move_failure_leaves_source_and_removes_partial_target()  // cel to istniejący plik
#[test] fn setup_completed_moves_machine_from_setup_to_now()
#[test] fn machine_without_setup_starts_in_setup_view()
```

- [ ] **Step 2: Testy fails**
- [ ] **Step 3: Zaimplementować**
- [ ] **Step 4: Testy PASS**
- [ ] **Step 5: Commit** — `feat: pierwsze uruchomienie i ustawienia`

### Task 18: Eksport i import danych do pliku ZIP

**Files:**
- Create: `src-tauri/src/backup.rs`
- Modify: `src-tauri/src/commands.rs` (`export_zip`, `import_zip`), `src/components/Settings.tsx`, `src-tauri/Cargo.toml` (`zip`)
- Test: `src-tauri/src/backup.rs`

**Interfaces:**
- Produces: `pub fn export_zip(db_path: &Path, config_path: &Path, dest: &Path) -> AppResult<()>` — migawka bazy przez `VACUUM INTO` do pliku tymczasowego; wpisy `dejavu-queue.sqlite`, `config.json`, `wersja.txt` (treść `1`); `pub fn import_zip(zip_path: &Path, data_dir: &Path) -> AppResult<()>` — sprawdza obecność wpisów i wersję `1`, zmienia nazwę bieżącej bazy na `backup-<yyyyMMdd-HHmmss>.sqlite`, rozpakowuje; wywołujący otwiera bazę ponownie.

- [ ] **Step 1: Testy**

```rust
#[test] fn export_then_import_into_empty_dir_restores_matches_and_notes()
#[test] fn import_of_zip_without_database_or_with_other_version_is_rejected()
#[test] fn import_keeps_backup_of_previous_database()
```

- [ ] **Step 2: Testy fails**
- [ ] **Step 3: Zaimplementować**
- [ ] **Step 4: Testy PASS**
- [ ] **Step 5: Commit** — `feat: eksport i import danych do pliku ZIP`

### Task 19: Aktualizacje z GitHuba

**Files:**
- Create: `src-tauri/src/update.rs`, `.github/workflows/release.yml`, `scripts/make-latest-json.mjs`, `scripts/serve-manifest.mjs`, `docs/release.md`
- Modify: `src-tauri/Cargo.toml` (`tauri-plugin-updater`, `keyring`), `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`, `plugins.updater.endpoints`), `src-tauri/capabilities/default.json` (`updater:default`), `src-tauri/src/commands.rs` (`set_github_token`, `clear_github_token`, `check_update`, `install_update`), `src/components/Settings.tsx`, `.gitignore` (`ci/`)

**Interfaces:**
- Produces (update.rs): `pub fn update_headers(token: Option<&str>) -> Vec<(String, String)>`; `pub fn load_github_token() -> AppResult<Option<String>>` i `pub fn set_github_token(token: &str) -> AppResult<()>`, `pub fn clear_github_token() -> AppResult<()>` przez `keyring::Entry::new("DejaVuQueue", "github-token")`; `pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60)`; sprawdzenie przy starcie i co interwał, tylko gdy `Config.check_updates`; zdarzenie `"update-progress"` `{ stage: "checking" | "downloading" | "installing" | "none" | "error", detail: Option<u32> }` emitowane w każdą zmianę stanu.
- Produkt wydania: `DejaVuQueue_<wersja>_x64.zip` (zip z `dejavu-queue.exe`) oraz `latest.json` `{ "version", "pub_date", "platforms": { "windows-x86_64": { "url", "signature" } } }`.

- [ ] **Step 1: Testy**

```rust
#[test] fn no_token_means_no_authorization_header()
#[test] fn token_becomes_bearer_header()
#[tokio::test] async fn check_with_unreachable_endpoint_returns_error_not_panic()
```

- [ ] **Step 2: Testy fails; zaimplementować `update_headers`, klucz w Menedżerze poświadczeń, pętlę sprawdzania (bieżąca wersja == manifest → brak aktualizacji; błąd → wpis w logu, aplikacja działa)**

- [ ] **Step 3: Wygenerować parę kluczy i zapisać w sekretach**

Run: `npx tauri signer generate -w ci/dejavu-queue.key` (katalog `ci/` ignorowany przez git). Klucz publiczny wpisać do `tauri.conf.json`; klucz prywatny i hasło trafiają do sekretów repozytorium `TAURI_SIGNING_PRIVATE_KEY` i `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (użytkownik wkleja je sam).

- [ ] **Step 4: Sprawdzić aktualizację wersji przenośnej lokalnie**

Zbudować 0.1.0 do `probe\v0.1.0\`, podbić wersję do 0.1.1, zbudować, spakować exe, podpisać (`npx tauri signer sign`), napisać `latest.json`, serwować przez `node scripts/serve-manifest.mjs`; w 0.1.0 wskazać endpoint na ten serwer i uruchomić aktualizację.
Oczekiwane: plik exe zostaje podmieniony i działa 0.1.1. Jeśli aktualizator Tauri odrzuca zip bez instalatora — włączyć w `update.rs` plan awaryjny: pobranie zipa do katalogu tymczasowego, weryfikacja podpisu (`minisign-verify`), rozpakowanie, zmiana nazwy działającego exe na `.old`, przeniesienie plików, restart aplikacji. Która droga jest aktywna, zapisać w `docs/release.md`.

- [ ] **Step 5: Workflow wydania**

`.github/workflows/release.yml` przy tagu `v*`: `windows-latest`, `npm ci`, `npm run build`, `cargo tauri build --no-bundle`, zip `target/release/dejavu-queue.exe` → `DejaVuQueue_<wersja>_x64.zip`, podpis przez `npx tauri signer sign` z sekretów, `latest.json` przez `scripts/make-latest-json.mjs`, publikacja obu plików i zipa w Release.

- [ ] **Step 6: Testy PASS; Commit** — `feat: aktualizacje z GitHub Releases i workflow wydania`

### Task 20: Wydanie 0.1.0 i odbiór

**Files:**
- Create: `README.md`, `docs/odbior/0.1.0.md`
- Modify: `src-tauri/tauri.conf.json` (ikony aplikacji), `src-tauri/icons/`

- [ ] **Step 1: Ikony aplikacji** — przygotować `icon.ico`, `icon.png` (128×128 i 32×32) z pliku znaku „Q”; `npx tauri icon src-tauri/icons/znak.png`.
- [ ] **Step 2: README po polsku** — jak zbudować, jak wydać wersję, gdzie są dane, ostrzeżenie SmartScreen przy pierwszym uruchomieniu.
- [ ] **Step 3: Przejść wszystkie kryteria z spec §15 (punkty kontrolne wymagają klienta League: 1–5, 7, 10, 11) i wpisać wyniki oraz zmierzone wartości do `docs/odbior/0.1.0.md`. Zanotować w tym pliku, że zachowanie na komputerze bez WebView2 nie było sprawdzalne na tym komputerze (WebView2 jest); w takiej sytuacji Tauri pokazuje własne okno błędu — opisać to w README.**

Run (rozmiar): `Get-Item .\DejaVuQueue_0.1.0_x64.zip | Select Length`
Run (pamięć przy widocznym oknie): `Get-Process dejavu-queue, msedgewebview2 | Measure-Object WorkingSet64 -Sum`
Expected: zip poniżej 15 MB; suma pamięci poniżej 150 MB.

- [ ] **Step 4: Commit i tag**

```bash
git add -A && git commit -m "chore: wydanie 0.1.0" && git tag v0.1.0
```

Push i publikacja wydania tylko na wyraźną prośbę użytkownika.

---

## Punkty kontrolne wymagające uruchomionego klienta League

| Zadanie | Co użytkownik robi w kliencie | Co sprawdzamy |
|---|---|---|
| 4 | wchodzi na ekran wyboru postaci | zapis próbek odpowiedzi do testów |
| 5 | wchodzi do wyboru postaci i wychodzi | czy klient wysyła zdarzenie zmiany fazy przez WebSocket |
| 10 | wchodzi do gry | karty „Teraz” w ciągu 2 s |
| 12 | kończy mecz | „Koniec gry”, uzupełnienie statystyk, trwałość notatki |
| 14 | — | „Historia” z prawdziwymi danymi |
| 16 | — | import 50 meczów: czas i liczba zapytań |
| 20 | gra jeden mecz od początku do końca | wszystkie kryteria odbioru |

## Czego plan nie pokrywa (świadomie poza pierwszą wersją)

Nakładka na grę, dostęp z telefonu i innych komputerów, oś czasu meczu, aktualny ranking i mistrzostwa postaci, interfejs w innych językach.

