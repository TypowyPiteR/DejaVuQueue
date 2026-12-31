//! Supervisor — pętla pracy aplikacji — na serwerze udającym klienta League i bazie w pamięci.

mod common;

// Testy ekranu lobby, wyboru postaci ARAM i Areny — w osobnych plikach, z dostępem do
// pomocników tego pliku.
#[path = "supervisor/aram.rs"]
mod aram;
#[path = "supervisor/arena.rs"]
mod arena;
#[path = "supervisor/lobby.rs"]
mod lobby;
#[path = "supervisor/sound.rs"]
mod sound;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{
    Collector, JournalTurn, MockLcu, fixture, journal_dir, journal_text, timing, wait_hits_settle,
    wait_journal, wait_saved,
};
use dejavu_queue_lib::db::matches::{get_match, has_match, upsert_full, upsert_skeleton};
use dejavu_queue_lib::db::{Db, open_in_memory};
use dejavu_queue_lib::flow::sound::SoundPlayer;
use dejavu_queue_lib::flow::state::{Input, ROSTER_RELOAD_CAP};
use dejavu_queue_lib::flow::supervisor::{
    ACCOUNT_RETRIES, InputSender, LOBBY_RETRIES, NAME_RETRIES, SESSION_RETRIES, Supervisor, Timing,
};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::ws::ReconnectPolicy;
use dejavu_queue_lib::model::MatchRecord;
use serde_json::{Value, json};

const PHASE_PATH: &str = "/lol-gameflow/v1/gameflow-phase";
const SESSION_PATH: &str = "/lol-gameflow/v1/session";
const ME_PATH: &str = "/lol-summoner/v1/current-summoner";
const FULL_MATCH_PATH: &str = "/lol-match-history/v1/games/2";
const LOBBY_PATH: &str = "/lol-lobby/v2/lobby";

/// Właściciel w próbkach testowych.
const ME: &str = "fixture-puuid-4";
/// Mecz z próbek — dla aplikacji „stary”.
const OLD_GAME: i64 = 3_000_000_006;
const NEW_GAME: i64 = 2;

/// Sesja nowego meczu (nr 2) w danej fazie — te same drużyny co w próbce.
/// W-11: `roster_known` wymaga znanych postaci u ludzi, więc poza wyborem postaci każdy gracz
/// dostaje niezerową postać — inaczej sesja byłaby czytana ponownie aż do limitu. W wyborze
/// postaci zostają zera: testy picków oczekują kart bez postaci.
fn new_game_session(phase: &str) -> Vec<u8> {
    let mut session: Value = serde_json::from_slice(&fixture("session.json")).unwrap();
    session["phase"] = json!(phase);
    session["gameData"]["gameId"] = json!(NEW_GAME);
    if phase != "ChampSelect" {
        let mut index = 1;
        for team in ["teamOne", "teamTwo"] {
            for player in session["gameData"][team].as_array_mut().unwrap() {
                player["championId"] = json!(index);
                index += 1;
            }
        }
    }
    serde_json::to_vec(&session).unwrap()
}

/// Pełny mecz ze próbki podpisany jako mecz `game_id`.
fn full_match_for(game_id: i64) -> Vec<u8> {
    let mut full: Value = serde_json::from_slice(&fixture("full-match.json")).unwrap();
    full["gameId"] = json!(game_id);
    serde_json::to_vec(&full).unwrap()
}

/// Nazwy dziewięciu pozostałych graczy z próbeki sesji (identyfikatory 1006–1009 i 1011–1015).
fn name_routes() -> Vec<(String, Vec<u8>)> {
    let players = [
        (1006, 12),
        (1007, 13),
        (1008, 14),
        (1009, 15),
        (1011, 16),
        (1012, 17),
        (1013, 18),
        (1014, 19),
        (1015, 20),
    ];
    players
        .iter()
        .enumerate()
        .map(|(index, (summoner_id, puuid))| {
            (
                format!("/lol-summoner/v1/summoners/{summoner_id}"),
                format!(
                    r#"{{"puuid":"fixture-puuid-{puuid}","gameName":"Gracz{index}","tagLine":"EUNE"}}"#
                )
                .into_bytes(),
            )
        })
        .collect()
}

fn base_routes() -> Vec<(String, Vec<u8>)> {
    let mut routes = name_routes();
    routes.push((ME_PATH.to_string(), fixture("current-summoner.json")));
    // Stare lobby: sesja nadal wskazuje poprzedni mecz.
    routes.push((SESSION_PATH.to_string(), fixture("session.json")));
    routes
}

/// Nagrywający odtwarzacz pikacza — testy liczą wywołania `play()` zamiast odtwarzać dźwięk.
#[derive(Default)]
struct RecordingSound(AtomicUsize);

impl RecordingSound {
    fn count(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

impl SoundPlayer for RecordingSound {
    fn play(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

struct Harness {
    mock: MockLcu,
    creds: Arc<Mutex<Option<Credentials>>>,
    events: Collector,
    db: Arc<Db>,
    /// Ustawienie „Wzbudź aplikację po wykryciu gry” — domyślnie wyłączone.
    wake: Arc<AtomicBool>,
    /// Nagrywający odtwarzacz pikacza podpięty do supervisora.
    sound: Arc<RecordingSound>,
    /// Ustawienie „Dźwięk przy znanym graczu” podane supervisorowi.
    sound_on: Arc<AtomicBool>,
    /// Kanał wejść automatu — jak przyciski paska okna.
    input: InputSender,
    task: tokio::task::JoinHandle<()>,
}

/// Podnosi supervisora na kliencie-atrapie bez czekania na połączenie — wspólny początek
/// [`prepare_start`] i [`start_with_token`].
fn spawn_supervisor(
    mock: MockLcu,
    creds: Arc<Mutex<Option<Credentials>>>,
    timing: Timing,
    websocket: bool,
    db: Arc<Db>,
    sound_on: bool,
) -> Harness {
    let events = Collector::default();
    let wake = Arc::new(AtomicBool::new(false));
    let sound = Arc::new(RecordingSound::default());
    let sound_on = Arc::new(AtomicBool::new(sound_on));
    let supervisor = Supervisor::new(db.clone(), Arc::new(events.clone()))
        .with_timing(timing)
        .with_websocket(websocket)
        .with_wake_on_game(wake.clone())
        .with_sound_on_known_player(sound_on.clone())
        .with_sound_player(sound.clone());
    let source = creds.clone();
    let input = supervisor.input();
    let task = tokio::spawn(supervisor.run(Arc::new(move || source.lock().unwrap().clone())));

    Harness {
        mock,
        creds,
        events,
        db,
        wake,
        sound,
        sound_on,
        input,
        task,
    }
}

/// Właściciel poświadczeń atrapy — do podmiany w testach znikania i powrotu klienta.
fn mock_creds(mock: &MockLcu) -> Arc<Mutex<Option<Credentials>>> {
    Arc::new(Mutex::new(Some(Credentials {
        port: mock.port,
        token: mock.token.clone(),
    })))
}

/// Produkcyjne wartości domyślne ruchu do klienta [design §11]: odpytywanie fazy co 5 s,
/// a gniazdo zdarzeń z ponawianiem od 1 s do 30 s. Testy nadpisują je na milisekundy — ten
/// pilnuje samych stałych.
#[test]
fn production_timing_and_reconnect_defaults_follow_the_design() {
    let default = Timing::default();
    assert_eq!(default.tick, Duration::from_secs(5), "odpytywanie co 5 s");
    assert_eq!(
        default.phase_check,
        Duration::from_secs(30),
        "siatka bezpieczeństwa fazy co 30 s"
    );
    assert_eq!(default.session_reload, Duration::from_secs(2));
    assert_eq!(default.account_wait, Duration::from_secs(5));
    assert_eq!(default.name_pause, Duration::from_millis(150));
    assert_eq!(default.absent_after, Duration::from_secs(10));
    assert_eq!(default.postgame_idle, Duration::from_secs(30));
    // Statystyki po meczu: 5, 10, 20, 40 s, dalej co minutę — ostatnia próba w 10 minut.
    assert_eq!(
        default.stats_delays[..4].to_vec(),
        [
            Duration::from_secs(5),
            Duration::from_secs(10),
            Duration::from_secs(20),
            Duration::from_secs(40),
        ]
    );
    assert!(
        default.stats_delays.iter().sum::<Duration>() <= Duration::from_secs(600),
        "ostatnia próba statystyk po 10 minutach"
    );
    let reconnect = ReconnectPolicy::default();
    assert_eq!(
        (reconnect.initial, reconnect.max),
        (Duration::from_secs(1), Duration::from_secs(30)),
        "ponawianie gniazda: 1 s → 30 s"
    );
    assert_eq!(reconnect.max_failures, 5);
    assert_eq!(
        reconnect.handshake_timeout,
        Duration::from_secs(5),
        "limit otwarcia gniazda: 5 s"
    );
}

async fn start(websocket: bool) -> Harness {
    start_with(websocket, Vec::new()).await
}

/// Jak [`start`], z dodatkowymi odpowiedziami klienta (np. pełnym meczem do uzupełnienia).
async fn start_with(websocket: bool, extra: Vec<(String, Vec<u8>)>) -> Harness {
    let mut routes = base_routes();
    routes.extend(extra);
    let mock = MockLcu::start(routes).await;
    start_on(mock, websocket).await
}

/// Łączy supervisor z już uruchomionym klientem-atrapą i czeka na połączenie.
async fn start_on(mock: MockLcu, websocket: bool) -> Harness {
    start_timing(mock, websocket, timing()).await
}

/// Jak [`start_on`], z własnymi odstępami pętli.
async fn start_timing(mock: MockLcu, websocket: bool, timing: Timing) -> Harness {
    start_timing_at(mock, websocket, timing, "Lobby").await
}

/// Jak [`start_timing`], z fazą, którą klient ma w chwili połączenia (bez ogłoszenia w gnieździe).
async fn start_timing_at(mock: MockLcu, websocket: bool, timing: Timing, phase: &str) -> Harness {
    prepare_start(mock, websocket, timing, phase, |_| {}).await
}

/// Jak [`start_timing_at`], z dostępem do bazy, zanim ruszy supervisor (np. mecz zapisany wcześniej).
async fn prepare_start(
    mock: MockLcu,
    websocket: bool,
    timing: Timing,
    phase: &str,
    prepare: impl FnOnce(&Db),
) -> Harness {
    prepare_start_with_sound(mock, websocket, timing, phase, false, prepare).await
}

/// Jak [`prepare_start`], z podaną wartością ustawienia „Dźwięk przy znanym graczu”.
async fn prepare_start_with_sound(
    mock: MockLcu,
    websocket: bool,
    timing: Timing,
    phase: &str,
    sound_on: bool,
    prepare: impl FnOnce(&Db),
) -> Harness {
    mock.set_phase_quiet(phase).await;
    let creds = mock_creds(&mock);
    let db = Arc::new(open_in_memory().unwrap());
    prepare(&db);
    let harness = spawn_supervisor(mock, creds, timing, websocket, db, sound_on);
    harness
        .events
        .first("app-state", |state| state["clientConnected"] == json!(true))
        .await;
    harness
}

/// Jak [`start`], ale z podanym tokenem — do zasymulowania klienta, który odrzuca poświadczenia.
/// Nie czeka na połączenie: przy złym tokenie nigdy nie nastąpi.
async fn start_with_token(token: &str) -> Harness {
    let mock = MockLcu::start(base_routes()).await;
    mock.set_phase("Lobby").await;
    let creds = Arc::new(Mutex::new(Some(Credentials {
        port: mock.port,
        token: token.into(),
    })));
    let db = Arc::new(open_in_memory().unwrap());
    spawn_supervisor(mock, creds, timing(), true, db, false)
}

/// Doprowadza aplikację do ekranu „Koniec gry” nowego meczu (bez pełnego meczu na serwerze).
async fn reach_postgame(harness: &Harness) {
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("GameStart"))
        .await;
    harness.mock.set_phase("GameStart").await;
    harness.mock.set_phase("EndOfGame").await;
    harness
        .events
        .first("app-state", |state| state["view"] == "postgame")
        .await;
}

fn saved(db: &Db, game_id: i64) -> Option<MatchRecord> {
    db.lock()
        .ok()
        .and_then(|conn| get_match(&conn, game_id).ok().flatten())
}

/// Czeka, aż klient-atrapa dostanie co najmniej `count` żądań od `prefix`.
async fn wait_hits(harness: &Harness, prefix: &str, count: usize) {
    common::wait_hits(&harness.mock, prefix, count).await;
}

/// Chwile żądań o dokładnie podany cel (bez zapytania) w kolejności nadejścia.
fn hit_times(mock: &MockLcu, target: &str) -> Vec<Instant> {
    mock.hit_log()
        .into_iter()
        .filter(|hit| hit.target == target)
        .map(|hit| hit.at)
        .collect()
}

/// Stany aplikacji, w których zgłoszono jakikolwiek problem.
fn problems(harness: &Harness) -> Vec<Value> {
    harness
        .events
        .matching("app-state", &|state| !state["problem"].is_null())
}

/// Klient-atrapa bez zalogowanego konta: proces działa i odpowiada, ale na pytanie o konto
/// mówi 404 — tak zachowuje się klient League, zanim użytkownik się zaloguje.
async fn start_without_account() -> Harness {
    let mut routes = base_routes();
    routes.retain(|(path, _)| path != ME_PATH);
    let mock = MockLcu::start(routes).await;
    start_on(mock, true).await
}

/// Zgłoszenie 9, pkt 4: klient już odpowiada, ale jeszcze się nie loguje. To nie jest błąd
/// działania: program czeka na konto, a po zalogowaniu uzupełnia braki.
#[tokio::test]
async fn client_still_logging_in_is_waited_for_and_not_reported() {
    let harness = start_without_account().await;
    const INDEX: &str = "/lol-match-history/v1/products/lol/current-summoner/matches";

    // Program pyta o konto ponownie (z przerwami) i niczego nie zgłasza.
    wait_hits(&harness, ME_PATH, 2).await;
    assert!(
        problems(&harness).is_empty(),
        "klient bez zalogowanego konta nie jest błędem: {:?}",
        problems(&harness).first()
    );

    // Klient loguje się, zanim program przestał czekać o konto (tu: po drugim pytaniu, gdy
    // zostało jeszcze jedenaście prób) — kolejny odczyt konta udaje się i uzupełnianie rusza.
    // Wcześniejsza wersja czekała stałe 240 ms, co na szybkim runnerze było dłużej niż wszystkie
    // próby razem (przez co program czekał już tylko na zmianę fazy) i raz padła na CI.
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
    wait_hits(&harness, INDEX, 1).await;
    assert!(
        problems(&harness).is_empty(),
        "po zalogowaniu też żadnego problemu: {:?}",
        problems(&harness).first()
    );
    harness.task.abort();
}

/// Klient, który się nie loguje: program pyta o konto w ograniczonej liczbie prób i z przerwami,
/// potem milknie; następna zmiana fazy (klient zalogowany) uruchamia próbę od nowa.
#[tokio::test]
async fn client_that_never_logs_in_is_asked_a_bounded_number_of_times() {
    let harness = start_without_account().await;

    // Czeka, aż liczba pytań o konto przestanie rosnąć.
    let asked = wait_hits_settle(&harness.mock, ME_PATH, 0, timing().account_wait * 4).await;
    assert!(
        asked <= usize::from(ACCOUNT_RETRIES) + 1,
        "pytań o konto: {asked}, a prób może być najwyżej {}",
        ACCOUNT_RETRIES + 1
    );
    assert!(
        problems(&harness).is_empty(),
        "{:?}",
        problems(&harness).first()
    );

    // Zmiana fazy: klient już zalogowany, program pyta o konto od nowa i uzupełnia braki.
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
    harness.mock.set_phase("Matchmaking").await;
    wait_hits(&harness, ME_PATH, asked + 1).await;
    wait_hits(
        &harness,
        "/lol-match-history/v1/products/lol/current-summoner/matches",
        1,
    )
    .await;
    assert!(
        problems(&harness).is_empty(),
        "{:?}",
        problems(&harness).first()
    );
    harness.task.abort();
}

/// [zgłoszenie 12, pkt 2] Konto bez identyfikatora (niepełna odpowiedź klienta) nie jest kontem:
/// program czeka na nie jak na logowanie — nie zgłasza błędu i nie rusza z uzupełnianiem. Wcześniejsza
/// wersja brała takie konto za prawdziwe, a zapis meczu z pustym identyfikatorem kończył się
/// „błędem bazy danych”.
#[tokio::test]
async fn an_account_without_an_id_is_waited_for_like_no_account() {
    const INDEX: &str = "/lol-match-history/v1/products/lol/current-summoner/matches";
    const NO_ID: &[u8] = br#"{"puuid":"","gameName":"Gracz","tagLine":"EUNE"}"#;
    let mut routes = base_routes();
    routes.retain(|(path, _)| path != ME_PATH);
    let mock = MockLcu::start(routes).await;
    mock.set(ME_PATH, NO_ID).await;
    let harness = start_on(mock, true).await;

    // Program pyta o konto ponownie (z przerwami), niczego nie zgłasza i nie rusza z uzupełnianiem.
    wait_hits(&harness, ME_PATH, 2).await;
    assert!(
        problems(&harness).is_empty(),
        "konto bez identyfikatora zgłoszone jako problem: {:?}",
        problems(&harness).first()
    );
    assert_eq!(
        harness.mock.hit_count(INDEX),
        0,
        "uzupełnianie ruszyło z kontem bez identyfikatora"
    );

    // Klient podaje pełne konto — uzupełnianie rusza, nadal bez błędu.
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
    wait_hits(&harness, INDEX, 1).await;
    assert!(
        problems(&harness).is_empty(),
        "{:?}",
        problems(&harness).first()
    );
    harness.task.abort();
}

/// [raport 12 §5.2] Konto z pustym `puuid` w ścieżce uzupełniania: po wyczerpaniu prób
/// uzupełnianie kończy się wejściem `AccountMissing` — dziennik mówi `account-missing`, żaden
/// problem nie jest zgłaszany, a następna zmiana fazy (klient się zalogował) uruchamia
/// uzupełnianie od nowa.
#[tokio::test]
async fn backfill_with_an_account_without_puuid_ends_as_account_missing() {
    const INDEX: &str = "/lol-match-history/v1/products/lol/current-summoner/matches";
    const NO_ID: &[u8] = br#"{"puuid":"","gameName":"Gracz","tagLine":"EUNE"}"#;
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mut routes = base_routes();
    routes.retain(|(path, _)| path != ME_PATH);
    let mock = MockLcu::start(routes).await;
    mock.set(ME_PATH, NO_ID).await;
    // Krótkie przerwy między pytaniami o konto, żeby próby wyczerpały się w teście.
    let quick = Timing {
        account_wait: Duration::from_millis(10),
        ..timing()
    };
    let harness = prepare_start(mock, true, quick, "Lobby", |_| {}).await;

    // Wyczerpanie prób: pytań o konto jest o jedno więcej niż przerw, potem cisza.
    let asked = wait_hits_settle(&harness.mock, ME_PATH, 0, Duration::from_millis(40)).await;
    assert_eq!(asked, usize::from(ACCOUNT_RETRIES) + 1);
    let text = wait_journal(&journal_dir, "backfill account-missing").await;
    assert!(
        text.contains("backfill account-missing"),
        "brak wpisu o braku konta:\n{text}"
    );
    assert_eq!(harness.mock.hit_count(INDEX), 0);
    assert!(
        problems(&harness).is_empty(),
        "konto bez puuid zgłoszone jako problem: {:?}",
        problems(&harness).first()
    );
    assert_eq!(harness.events.count("error"), 0);

    // Wejście `AccountMissing` już dotarło (chwila na przetworzenie kanału wejść), a zmiana fazy
    // uruchamia uzupełnianie od nowa — tym razem z pełnym kontem.
    tokio::time::sleep(Duration::from_millis(50)).await;
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
    let before = harness.mock.hit_count(ME_PATH);
    harness.mock.set_phase("Matchmaking").await;
    wait_hits(&harness, ME_PATH, before + 1).await;
    wait_hits(&harness, INDEX, 1).await;
    assert!(
        problems(&harness).is_empty(),
        "{:?}",
        problems(&harness).first()
    );
    harness.task.abort();
}

/// [zgłoszenie 12, pkt 2] Statystyki meczu bez rekordu w bazie i konto bez identyfikatora: mecz nie ma
/// właściciela — funkcja nie zgłasza błędu, nie zapisuje meczu i zostawia go uzupełnianiu braków.
/// Gdy rekord już jest (szkielet zapisany z kontem), jego konto wystarcza i statystyki są zapisywane.
#[tokio::test]
async fn stats_without_a_record_and_a_known_account_wait_for_the_backfill() {
    use std::collections::HashMap;

    use dejavu_queue_lib::flow::source::{LiveSource, Source};
    use dejavu_queue_lib::lcu::raw::{CurrentSummoner, GameflowSession};

    const NO_ID: &[u8] = br#"{"puuid":"","gameName":"Gracz","tagLine":"EUNE"}"#;
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(ME_PATH, NO_ID).await;
    let creds = Credentials {
        port: mock.port,
        token: mock.token.clone(),
    };
    let (source, _feed) = LiveSource::open(&creds, ReconnectPolicy::default(), false)
        .await
        .unwrap();
    let db = Arc::new(open_in_memory().unwrap());
    let events = Collector::default();
    let delays = [Duration::from_millis(10)];

    let saved = dejavu_queue_lib::flow::supervisor::wait_for_stats_with(
        &source, &db, NEW_GAME, &events, &delays,
    )
    .await;

    assert!(!saved, "mecz bez właściciela uznany za zapisany");
    assert_eq!(events.count("error"), 0);
    assert!(
        !has_match(&db.lock().unwrap(), NEW_GAME).unwrap(),
        "mecz zapisany bez znanego konta"
    );

    // Szkielet meczu zapisany wcześniej z kontem: statystyki są zapisywane od razu.
    let session: GameflowSession =
        serde_json::from_slice(&new_game_session("ChampSelect")).unwrap();
    let account: CurrentSummoner =
        serde_json::from_slice(&fixture("current-summoner.json")).unwrap();
    let skeleton =
        dejavu_queue_lib::matches::skeleton_from_session(&session, &account, &HashMap::new())
            .unwrap();
    dejavu_queue_lib::db::matches::upsert_skeleton(&db.lock().unwrap(), &skeleton).unwrap();

    let saved = dejavu_queue_lib::flow::supervisor::wait_for_stats_with(
        &source, &db, NEW_GAME, &events, &delays,
    )
    .await;

    assert!(saved, "statystyki meczu ze szkieletem nie zostały zapisane");
    let record = get_match(&db.lock().unwrap(), NEW_GAME).unwrap().unwrap();
    assert_eq!(
        (record.account_puuid.as_str(), record.stats_fetched),
        (ME, true)
    );
    assert_eq!(events.count("error"), 0);
}

/// Klient znika, gdy program czeka na jego zalogowanie, i wraca już zalogowany (uwaga recenzenta
/// do zgłoszenia 9, pkt 4). Czekanie z tamtego połączenia przerywa: po powrocie klienta
/// uzupełnianie braków rusza od nowa i żaden błąd nie zostaje po starym połączeniu.
#[tokio::test]
async fn client_restarted_while_the_login_was_awaited_is_backfilled_after_it_returns() {
    const INDEX: &str = "/lol-match-history/v1/products/lol/current-summoner/matches";
    let mut routes = base_routes();
    routes.retain(|(path, _)| path != ME_PATH);
    let started = MockLcu::start(routes).await;
    started.set_phase("Lobby").await;
    // Długie przerwy między pytaniami o konto: stare zadanie na pewno śpi, gdy klient znika.
    let slow = Timing {
        account_wait: Duration::from_millis(300),
        ..timing()
    };
    let creds = mock_creds(&started);
    let db = Arc::new(open_in_memory().unwrap());
    let Harness {
        mock,
        creds,
        events,
        task,
        ..
    } = spawn_supervisor(started, creds, slow, true, db, false);
    events
        .first("app-state", |state| state["clientConnected"] == json!(true))
        .await;

    // Program czeka na konto (pyta ponownie)…
    common::wait_hits(&mock, ME_PATH, 2).await;
    // …a klient znika w czasie tego czekania.
    mock.stop().await;
    *creds.lock().unwrap() = None;
    events
        .first("app-state", |state| {
            state["clientConnected"] == json!(false) && state["clientChecked"] == json!(true)
        })
        .await;

    // Klient wraca — już zalogowany.
    let restarted = MockLcu::start(base_routes()).await;
    restarted.set_phase("Lobby").await;
    *creds.lock().unwrap() = Some(Credentials {
        port: restarted.port,
        token: restarted.token.clone(),
    });
    events
        .first("app-state", |state| state["clientConnected"] == json!(true))
        .await;

    // Uzupełnianie braków pyta o historię u nowego klienta…
    common::wait_hits(&restarted, INDEX, 1).await;
    // …a po starym połączeniu nie zostaje zgłoszony błąd.
    let reported = events.matching("app-state", &|state: &Value| !state["problem"].is_null());
    assert!(
        reported.is_empty(),
        "zgłoszony problem: {:?}",
        reported.first()
    );
    task.abort();
    restarted.stop().await;
}

#[tokio::test]
async fn champ_select_new_game_emits_now_with_nine_players() {
    let harness = start(true).await;

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;

    // Nazwy graczy przychodzą z zadania w tle — czekamy na emisję z dociągniętymi nazwami [W-5].
    let now = harness
        .events
        .first("now", |now| {
            now["gameId"] == json!(NEW_GAME)
                && now["allies"]
                    .as_array()
                    .is_some_and(|allies| allies.first().is_some_and(|p| p["gameName"] == "Gracz0"))
                && now["enemies"].as_array().is_some_and(|enemies| {
                    enemies.get(4).is_some_and(|p| p["gameName"] == "Gracz8")
                })
        })
        .await;

    assert_eq!(now["queueName"], "ARAM: Chaos");
    assert_eq!(now["me"]["puuid"], ME);
    assert_eq!(now["me"]["gameName"], "fixture-name-3");
    let allies = now["allies"].as_array().expect("sojusznicy");
    let enemies = now["enemies"].as_array().expect("przeciwnicy");
    assert_eq!((allies.len(), enemies.len()), (4, 5));
    assert!(allies.iter().all(|player| player["isAlly"] == json!(true)));
    assert!(
        enemies
            .iter()
            .all(|player| player["isAlly"] == json!(false))
    );
    // Nazwy dociągnięte od klienta dla każdego z dziewięciu graczy.
    assert_eq!(allies[0]["gameName"], "Gracz0");
    assert_eq!(enemies[4]["gameName"], "Gracz8");
    assert!(
        allies
            .iter()
            .chain(enemies)
            .all(|player| player["summary"].is_null())
    );

    let state = harness
        .events
        .first("app-state", |state| {
            state["view"] == "now" && state["phase"] == "ChampSelect"
        })
        .await;
    assert_eq!(state["clientConnected"], json!(true));
    assert_eq!(state["phase"], "ChampSelect");
    // Domyślnie gra znaleziona nie podnosi okna: tylko sygnał bez przejmowania focusa.
    assert_eq!(harness.events.count("game-found"), 1);
    assert_eq!(harness.events.count("show-window"), 0);
    let skeleton = saved(&harness.db, NEW_GAME).expect("szkielet");
    assert_eq!(skeleton.players.len(), 10);
    assert!(!skeleton.stats_fetched);
    harness.task.abort();
}

/// [W-5] Pytania o nazwy graczy nie blokują szkieletu ani ekranu „Teraz”: pierwszy obraz
/// przychodzi szybko (bez czekania na wolną nazwę), a pętla supervisora żyje w trakcie
/// dociągania nazw. Po opóźnionej odpowiedzi nazwa dochodzi i odświeża ekran.
#[tokio::test]
async fn delayed_session_names_do_not_hold_the_now_screen() {
    const SLOW: &str = "/lol-summoner/v1/summoners/1006";
    let body = name_routes()
        .into_iter()
        .find(|(path, _)| path == SLOW)
        .map(|(_, body)| body)
        .expect("trasa nazwy");
    let harness = start(true).await;
    harness
        .mock
        .set_delayed(SLOW, body, Duration::from_millis(300))
        .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    let started = Instant::now();
    harness.mock.set_phase("ChampSelect").await;

    // Szkielet i ekran „Teraz” nie czekają na nazwę, której odpowiedź wisi 300 ms.
    let first = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert!(
        started.elapsed() < Duration::from_millis(150),
        "pierwszy „Teraz” czekał na nazwy: {:?}",
        started.elapsed()
    );
    assert_ne!(first["allies"][0]["gameName"], json!("Gracz0"));
    assert!(
        saved(&harness.db, NEW_GAME).is_some_and(|record| record.players.len() == 10),
        "szkielet nie jest zapisany, zanim przyjdą nazwy"
    );

    // W trakcie czekania na nazwę pętla supervisora odpowiada na wejścia interfejsu.
    let before = harness.events.count("app-state");
    let sent = Instant::now();
    harness.input.send(Input::LanguageChanged).unwrap();
    harness.events.wait("app-state", before, |_| true).await;
    assert!(
        sent.elapsed() < Duration::from_millis(150),
        "pętla nie odpowiada w trakcie pytań o nazwy: {:?}",
        sent.elapsed()
    );
    assert!(
        harness
            .events
            .matching("now", &|now: &Value| now["allies"][0]["gameName"]
                == json!("Gracz0"))
            .is_empty(),
        "nazwa zdążyła dojść przed upływem opóźnienia"
    );

    // Po opóźnieniu nazwy dochodzą i odświeżają karty.
    let named = harness
        .events
        .first("now", |now| {
            now["gameId"] == json!(NEW_GAME) && now["allies"][0]["gameName"] == json!("Gracz0")
        })
        .await;
    assert_eq!(named["me"]["gameName"], "fixture-name-3");
    assert_eq!(named["enemies"][4]["gameName"], "Gracz8");
    harness.task.abort();
}

/// [W-5] Nieudana nazwa w sesji nie jest zapamiętana do końca meczu: następny odczyt sesji
/// ponawia pytanie i po sukcesie nazwa pojawia się na kartach; liczba pytań ma limit.
#[tokio::test]
async fn a_failed_session_name_is_tried_again_and_limited() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    const MISSING: &str = "/lol-summoner/v1/summoners/1006";
    let mut routes = base_routes();
    routes.retain(|(path, _)| path != MISSING);
    let mock = MockLcu::start(routes).await;
    mock.set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    let body = name_routes()
        .into_iter()
        .find(|(path, _)| path == MISSING)
        .map(|(_, body)| body)
        .expect("trasa nazwy");
    // Pierwsze pytanie o 1006 kończy się 404, kolejne już odpowiadają.
    let calls = Arc::new(AtomicUsize::new(0));
    mock.respond_with(MISSING, move |_| {
        (calls.fetch_add(1, Ordering::SeqCst) > 0).then(|| body.clone())
    })
    .await;
    let mut slow = timing();
    // Dłuższy odstęp między odczytami sesji: pierwsza porażka jest widoczna, zanim przyjdzie
    // kolejne odświeżenie wyboru.
    slow.session_reload = Duration::from_millis(80);
    let harness = start_timing_at(mock, true, slow, "ChampSelect").await;

    let first = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(first["allies"][0]["gameName"], json!(""));
    wait_hits(&harness, MISSING, 1).await;

    // Odświeżenie wyboru postaci ponawia pytanie; sukces odświeża karty z nazwą.
    let named = harness
        .events
        .first("now", |now| {
            now["gameId"] == json!(NEW_GAME) && now["allies"][0]["gameName"] == json!("Gracz0")
        })
        .await;
    assert_eq!(named["allies"][0]["gameName"], json!("Gracz0"));
    assert_eq!(named["allies"][1]["gameName"], json!("Gracz1"));
    let asked = harness.mock.hit_count(MISSING);
    assert!(
        (2..=usize::from(NAME_RETRIES)).contains(&asked),
        "pytania o nazwę 1006: {asked}"
    );
    harness.task.abort();
}

/// [W-5] Trasa nazwy zawsze odpowiada 404: pytania kończą się na limicie `NAME_RETRIES`,
/// a reszta nazw i karty działają dalej.
#[tokio::test]
async fn a_session_name_that_keeps_failing_stops_at_the_limit() {
    const MISSING: &str = "/lol-summoner/v1/summoners/1006";
    let mut routes = base_routes();
    routes.retain(|(path, _)| path != MISSING);
    let mock = MockLcu::start(routes).await;
    mock.set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    let reload = Duration::from_millis(80);
    let mut slow = timing();
    slow.session_reload = reload;
    let harness = start_timing_at(mock, true, slow, "ChampSelect").await;

    // Karty pojawiają się mimo brakującej nazwy; pozostali gracze mają swoje nazwy.
    let now = harness
        .events
        .first("now", |now| {
            now["gameId"] == json!(NEW_GAME)
                && now["allies"][0]["gameName"] == json!("")
                && now["allies"][1]["gameName"] == json!("Gracz1")
        })
        .await;
    assert_eq!(now["enemies"][4]["gameName"], "Gracz8");

    wait_hits(&harness, MISSING, usize::from(NAME_RETRIES)).await;
    tokio::time::sleep(reload * 4).await;
    assert_eq!(
        harness.mock.hit_count(MISSING),
        usize::from(NAME_RETRIES),
        "pytania o nieudaną nazwę nie zatrzymują się na limicie"
    );
    let latest = harness
        .events
        .matching("now", &|now: &Value| now["gameId"] == json!(NEW_GAME))
        .pop()
        .expect("karta „Teraz”");
    assert_eq!(latest["allies"][0]["gameName"], json!(""));
    assert_eq!(latest["allies"][1]["gameName"], json!("Gracz1"));
    harness.task.abort();
}

/// [W-5] Unik nie może zostać wskrzeszony w bazie przez spóźnione nazwy meczu: pytanie
/// o nazwę wisi w tle, gdy przychodzi powrót do lobby, a po jego opóźnionej odpowiedzi
/// szkieletu unikniętego meczu nie ma w bazie.
#[tokio::test]
async fn a_dodged_match_is_not_brought_back_by_late_names() {
    const SLOW: &str = "/lol-summoner/v1/summoners/1006";
    let body = name_routes()
        .into_iter()
        .find(|(path, _)| path == SLOW)
        .map(|(_, body)| body)
        .expect("trasa nazwy");
    let harness = start(true).await;
    harness
        .mock
        .set_delayed(SLOW, body, Duration::from_millis(250))
        .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    // Pytanie o nazwę jest w locie, gdy klient wraca do lobby (unik).
    wait_hits(&harness, SLOW, 1).await;
    let left = |state: &Value| state["phase"] == json!("Lobby") && state["gameId"].is_null();
    let seen_states = harness.events.matching("app-state", &left).len();
    harness.mock.set_phase("Lobby").await;
    harness.events.wait("app-state", seen_states, left).await;

    // Spóźniona odpowiedź z nazwą nie może z powrotem zapisać szkieletu meczu.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap(),
        "spóźnione nazwy wskrzesiły szkielet unikniętego meczu"
    );
    harness.task.abort();
}

/// [W-2] Tryb odpytywania: faza `PreEndOfGame` bez `WaitingForStats` i `EndOfGame` wystarcza
/// do pokazania ekranu „Koniec gry” w rozsądnym czasie.
#[tokio::test]
async fn pre_end_of_game_in_polling_shows_the_postgame_screen() {
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing_at(mock, false, timing(), "Lobby").await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    let started = Instant::now();
    harness.mock.set_phase_quiet("PreEndOfGame").await;
    let state = harness
        .events
        .first("app-state", |state| state["view"] == json!("postgame"))
        .await;
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "ekran „Koniec gry” po PreEndOfGame: {:?}",
        started.elapsed()
    );
    assert_eq!(state["phase"], json!("PreEndOfGame"));
    assert_eq!(state["gameId"], json!(NEW_GAME));
    harness.task.abort();
}

/// [W-9] Pominięty koniec gry (bez `WaitingForStats`/`PreEndOfGame`/`EndOfGame`) i powrót
/// klienta do lobby: ekran „Teraz” pokazuje lobby, a stary mecz przestaje być bieżący.
#[tokio::test]
async fn a_missing_end_of_game_returns_to_the_lobby_without_old_cards() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, common::lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    // Klient wraca do lobby bez żadnej fazy końca gry.
    let left = |state: &Value| {
        state["phase"] == json!("Lobby")
            && state["view"] == json!("now")
            && state["gameId"].is_null()
            && state["inProgressGameId"].is_null()
    };
    let seen_states = harness.events.matching("app-state", &left).len();
    let seen_lobbies = harness
        .events
        .matching("lobby", &|view: &Value| {
            view["members"]
                .as_array()
                .is_some_and(|members| members.len() >= 2)
        })
        .len();
    harness.mock.set_phase("Lobby").await;
    let state = harness.events.wait("app-state", seen_states, left).await;
    assert_eq!(state["phase"], json!("Lobby"));
    assert_eq!(state["gameId"], json!(null));
    assert_eq!(state["inProgressGameId"], json!(null));
    let lobby = harness
        .events
        .wait("lobby", seen_lobbies, |view| {
            view["members"]
                .as_array()
                .is_some_and(|members| members.len() >= 2)
        })
        .await;
    assert_eq!(lobby["members"].as_array().unwrap().len(), 2);

    // Stary mecz nie wraca później jako bieżący (żadnego nowego „Teraz” z jego kartami).
    let nows = harness
        .events
        .matching("now", &|now: &Value| now["gameId"] == json!(NEW_GAME))
        .len();
    tokio::time::sleep(timing().tick * 2).await;
    assert_eq!(
        harness
            .events
            .matching("now", &|now: &Value| now["gameId"] == json!(NEW_GAME))
            .len(),
        nows,
        "stary mecz wraca na ekran „Teraz”"
    );
    harness.task.abort();
}

#[tokio::test]
async fn lobby_with_previous_game_does_not_emit_now_for_old_game() {
    let harness = start(true).await;

    // Klient wchodzi do wyboru postaci, a sesja jeszcze wskazuje poprzedni mecz (faza „Lobby”).
    harness.mock.set_phase("ChampSelect").await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(harness.events.count("now"), 0);
    assert_eq!(harness.events.count("game-found"), 0);
    assert_eq!(harness.events.count("show-window"), 0);
    let shown = harness
        .events
        .matching("app-state", &|state| state["view"] != "now");
    assert!(
        shown.is_empty(),
        "ekran nie powinien się zmienić: {shown:?}"
    );
    assert!(!has_match(&harness.db.lock().unwrap(), OLD_GAME).unwrap());

    // Ponowne odczyty sesji są liczone (klient, którego sesja nie zgadza się z fazą, nie może
    // być odpytywany bez końca) — po limicie czekają na następne zawiadomienie o fazie.
    let before = harness.mock.hit_count(SESSION_PATH);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(
        harness.mock.hit_count(SESSION_PATH) - before <= 8,
        "odczyty sesji nie ustają"
    );

    // Dopiero sesja z nowym identyfikatorem meczu pokazuje „Teraz”.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(now["gameId"], json!(NEW_GAME));
    harness.task.abort();
}

#[tokio::test]
async fn client_rejecting_credentials_is_unreachable_until_it_recovers() {
    let harness = start_with_token("zly-token").await;

    let state = harness
        .events
        .first("app-state", |state| {
            state["problem"]["kind"] == json!("unreachable")
        })
        .await;
    assert_eq!(state["clientConnected"], json!(false));
    assert_eq!(state["clientChecked"], json!(true));
    assert_eq!(
        state["problem"]["text"],
        json!("Klient League odrzucił poświadczenia")
    );
    assert_eq!(harness.events.count("now"), 0);

    *harness.creds.lock().unwrap() = Some(Credentials {
        port: harness.mock.port,
        token: harness.mock.token.clone(),
    });
    harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == json!(true) && state["problem"].is_null()
        })
        .await;
    harness.task.abort();
}

#[tokio::test]
async fn failed_save_is_reported_and_clears_after_a_successful_write() {
    let harness = start(true).await;
    reach_postgame(&harness).await;
    harness
        .db
        .lock()
        .unwrap()
        .execute_batch("PRAGMA query_only = ON")
        .unwrap();
    harness
        .mock
        .set(FULL_MATCH_PATH, full_match_for(NEW_GAME))
        .await;

    let state = harness
        .events
        .first("app-state", |state| {
            state["problem"]["kind"] == json!("failure")
        })
        .await;
    assert!(
        state["problem"]["text"]
            .as_str()
            .unwrap()
            .contains("readonly")
    );

    harness
        .db
        .lock()
        .unwrap()
        .execute_batch("PRAGMA query_only = OFF")
        .unwrap();
    let seen = harness.events.count("app-state");
    let mut session: serde_json::Value = serde_json::from_slice(&fixture("session.json")).unwrap();
    session["phase"] = json!("ChampSelect");
    session["gameData"]["gameId"] = json!(NEW_GAME + 1);
    harness
        .mock
        .set(SESSION_PATH, serde_json::to_vec(&session).unwrap())
        .await;
    harness.mock.set_phase("ChampSelect").await;

    // Stan „bez problemu” dopiero po zgłoszonym błędzie — wcześniejsze też go nie miały.
    harness
        .events
        .wait("app-state", seen, |state| state["problem"].is_null())
        .await;
    wait_saved(&harness.db, NEW_GAME + 1, |record| !record.stats_fetched).await;
    assert_eq!(harness.events.count("error"), 0);
    harness.task.abort();
}

#[tokio::test]
async fn client_disappearing_mid_stats_poll_does_not_panic_and_reconnects() {
    let harness = start(true).await;
    reach_postgame(&harness).await;
    let port = harness.mock.port;
    let token = harness.mock.token.clone();

    // Klient znika w trakcie odpytywania o statystyki.
    harness.mock.stop().await;
    *harness.creds.lock().unwrap() = None;
    harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == json!(false) && state["clientChecked"] == json!(true)
        })
        .await;

    // Klient wraca na tym samym porcie — tym razem z pełnym meczem.
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let restarted = MockLcu::start_on(port, routes).await;
    restarted.set_phase("EndOfGame").await;
    *harness.creds.lock().unwrap() = Some(Credentials { port, token });

    let connected_so_far = harness
        .events
        .matching("app-state", &|state| {
            state["clientConnected"] == json!(true)
        })
        .len();
    harness
        .events
        .wait("app-state", connected_so_far, |state| {
            state["clientConnected"] == json!(true)
        })
        .await;

    // Wznowione pytania zapisują statystyki dokładnie raz.
    let record = wait_saved(&harness.db, NEW_GAME, |record| record.stats_fetched).await;
    assert_eq!(record.players.len(), 10);
    assert_eq!(record.owner_win, Some(false));
    assert!(!harness.task.is_finished(), "supervisor musi dalej działać");
    harness.task.abort();
}

#[tokio::test]
async fn stats_arriving_later_are_saved_exactly_once() {
    let harness = start(true).await;
    reach_postgame(&harness).await;

    // Kilka nieudanych prób (404), dopiero potem pełny mecz.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(harness.mock.hit_count(FULL_MATCH_PATH) >= 2);
    assert!(saved(&harness.db, NEW_GAME).is_some_and(|record| !record.stats_fetched));
    harness
        .mock
        .set(FULL_MATCH_PATH, full_match_for(NEW_GAME))
        .await;

    let record = wait_saved(&harness.db, NEW_GAME, |record| record.stats_fetched).await;
    assert_eq!(record.players.len(), 10);
    assert!(record.players.iter().any(|player| player.kills == Some(17)));

    // Po sukcesie nikt już nie pyta o ten mecz.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let after_success = harness.mock.hit_count(FULL_MATCH_PATH);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(harness.mock.hit_count(FULL_MATCH_PATH), after_success);
    assert_eq!(
        saved(&harness.db, NEW_GAME),
        Some(record),
        "zapis nie zmienia się ponownie"
    );
    harness.task.abort();
}

#[tokio::test]
async fn polling_mode_detects_phase_change_without_websocket() {
    let harness = start(false).await;
    // Pierwszy odczyt fazy („Lobby”) musi się odbyć, zanim zmienimy fazę na serwerze.
    let deadline = Instant::now() + Duration::from_secs(5);
    while harness.mock.hit_count(PHASE_PATH) < 1 {
        assert!(Instant::now() < deadline, "brak pierwszego odczytu fazy");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let initial = harness
        .events
        .matching("app-state", &|state| state["phase"] == "Lobby");
    assert_eq!(initial.len(), 1, "stan po pierwszym odczycie: {initial:?}");

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;

    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    assert_eq!(now["enemies"].as_array().unwrap().len(), 5);
    // Faza czytana odpytywaniem, a nie gniazdem zdarzeń.
    assert!(harness.mock.hit_count(PHASE_PATH) >= 2);
    assert!(has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap());
    harness.task.abort();
}

/// Sesja nowego meczu z wybranymi postaciami: gracz o numerze `seat` (0 = właściciel) gra `champion`.
fn picked_session(phase: &str, picks: &[(usize, i64)]) -> Vec<u8> {
    let mut session: serde_json::Value = serde_json::from_slice(&fixture("session.json")).unwrap();
    session["phase"] = json!(phase);
    session["gameData"]["gameId"] = json!(NEW_GAME);
    let mut index = 0;
    for team in ["teamOne", "teamTwo"] {
        for player in session["gameData"][team].as_array_mut().unwrap() {
            let chosen = picks
                .iter()
                .find(|(seat, _)| *seat == index)
                .map(|(_, champion)| *champion);
            player["championId"] = json!(chosen.unwrap_or(0));
            index += 1;
        }
    }
    serde_json::to_vec(&session).unwrap()
}

#[tokio::test]
async fn picks_arriving_in_champ_select_reach_the_now_view() {
    let harness = start(true).await;

    // Początek wyboru postaci: nikt jeszcze nic nie wybrał.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    let first = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(first["me"]["championId"], json!(0));
    assert_eq!(first["allies"][0]["championId"], json!(0));

    // Gracze wybierają postacie; sesja jest odświeżana, a ekran ma je pokazać.
    harness
        .mock
        .set(SESSION_PATH, picked_session("ChampSelect", &[(0, 64)]))
        .await;
    let picked = harness
        .events
        .first("now", |now| now["me"]["championId"] == json!(64))
        .await;
    assert_eq!(picked["gameId"], json!(NEW_GAME));
    harness
        .mock
        .set(
            SESSION_PATH,
            picked_session("ChampSelect", &[(0, 64), (1, 103)]),
        )
        .await;
    let picked = harness
        .events
        .first("now", |now| now["allies"][0]["championId"] == json!(103))
        .await;
    // Wczesniejsze wybory nie znikają.
    assert_eq!(picked["me"]["championId"], json!(64));
    // Ten sam mecz: sygnał nie powtarza się, a szkielet w bazie ma wybrane postacie.
    assert_eq!(harness.events.count("game-found"), 1);
    let saved = wait_saved(&harness.db, NEW_GAME, |record| {
        record.players[0].champion_id == 64
    })
    .await;
    assert!(!saved.stats_fetched);
    harness.task.abort();
}

#[tokio::test]
async fn wake_setting_raises_the_window_when_a_game_is_found() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness
        .wake
        .store(true, std::sync::atomic::Ordering::SeqCst);
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(harness.events.count("show-window"), 1);
    assert_eq!(harness.events.count("game-found"), 0);
    harness.task.abort();
}

#[tokio::test]
async fn without_waking_a_found_game_leaves_the_history_open() {
    let harness = start(true).await;
    harness.input.send(Input::OpenHistory).unwrap();
    harness
        .events
        .first("app-state", |state| state["view"] == json!("history"))
        .await;

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    // Mecz jest znany aplikacji (szkielet do zapisania, sygnał przyciskiem), a widok zostaje.
    harness
        .events
        .first("app-state", |state| {
            state["gameId"] == json!(NEW_GAME) && state["view"] == json!("history")
        })
        .await;
    assert_eq!(harness.events.count("game-found"), 1);
    assert_eq!(harness.events.count("show-window"), 0);
    // Żaden stan aplikacji nie ogłasza innego widoku niż „Historia” od jej otwarcia.
    let views = harness
        .events
        .matching("app-state", &|state| state["gameId"] == json!(NEW_GAME));
    assert!(!views.is_empty());
    assert!(views.iter().all(|state| state["view"] == json!("history")));

    // „Gra” otwarta ręcznie pokazuje nowy mecz.
    harness.input.send(Input::CloseHistory).unwrap();
    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(now["gameId"], json!(NEW_GAME));
    harness.task.abort();
}

/// Sesja nowego meczu bez drugiej drużyny — tak klient ukrywa przeciwników.
fn hidden_enemies_session(phase: &str) -> Vec<u8> {
    let mut session: Value = serde_json::from_slice(&new_game_session(phase)).unwrap();
    session["gameData"]["teamTwo"] = json!([]);
    serde_json::to_vec(&session).unwrap()
}

#[tokio::test]
async fn opponents_hidden_in_champ_select_are_read_again_on_the_loading_screen() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, hidden_enemies_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert!(now["enemies"].as_array().unwrap().is_empty());

    // Ekran ładowania: klient przez chwilę nadal ukrywa przeciwników…
    harness
        .mock
        .set(SESSION_PATH, hidden_enemies_session("GameStart"))
        .await;
    harness.mock.set_phase("GameStart").await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    // …a potem ich podaje. Bez ponownych odczytów aplikacja nie dowiedziałaby się o nich
    // do końca gry.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("GameStart"))
        .await;
    let now = harness
        .events
        .first("now", |now| {
            now["enemies"]
                .as_array()
                .is_some_and(|enemies| enemies.len() == 5)
        })
        .await;
    assert_eq!(now["gameId"], json!(NEW_GAME));
    harness.task.abort();
}

#[tokio::test]
async fn roster_re_reads_stop_at_the_cap() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, hidden_enemies_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    harness
        .mock
        .set(SESSION_PATH, hidden_enemies_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    // Początek fazy potrafi dołożyć odczyt z umówionej wcześniej bramki i z samej zmiany fazy;
    // mierzymy dalsze odświeżanie składu już po pierwszej odpowiedzi w `InProgress`.
    harness
        .events
        .first("app-state", |state| state["phase"] == json!("InProgress"))
        .await;
    let before = harness.mock.hit_count(SESSION_PATH);

    // Przeciwnicy nie pojawiają się nigdy: odczyty sesji ustają po limicie.
    let (mut last, mut stable) = (0usize, 0usize);
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let seen = harness.mock.hit_count(SESSION_PATH) - before;
        if seen == last {
            stable += 1;
            if stable >= 5 {
                break;
            }
        } else {
            stable = 0;
            last = seen;
        }
    }
    assert!(last >= 2, "brak ponownych odczytów: {last}");
    assert!(
        last <= usize::from(ROSTER_RELOAD_CAP) + 2,
        "odczytów sesji ponad limit: {last}"
    );
    harness.task.abort();
}

#[tokio::test]
async fn a_server_that_accepts_and_drops_cannot_keep_the_stream_reconnecting_forever() {
    use dejavu_queue_lib::lcu::ws::EventStream;

    let mock = MockLcu::start(base_routes()).await;
    let creds = Credentials {
        port: mock.port,
        token: mock.token.clone(),
    };
    let policy = ReconnectPolicy {
        initial: Duration::from_millis(5),
        max: Duration::from_millis(20),
        max_failures: 2,
        handshake_timeout: Duration::from_millis(500),
    };
    let mut stream = EventStream::connect_with_policy(&creds, policy)
        .await
        .unwrap();
    let consumer = tokio::spawn(async move { stream.next().await.is_none() });

    // Serwer przyjmuje i zrywa: strumień ma się skończyć po limicie prób, nie krążyć.
    let mut drops = 0;
    for _ in 0..50 {
        if consumer.is_finished() {
            break;
        }
        if tokio::time::timeout(Duration::from_millis(500), mock.wait_for_socket())
            .await
            .is_err()
        {
            break;
        }
        mock.drop_sockets().await;
        drops += 1;
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    let ended = tokio::time::timeout(Duration::from_secs(3), consumer)
        .await
        .expect("strumień nie kończy się")
        .unwrap();
    assert!(ended, "strumień kończy się bez zdarzenia");
    assert!(drops <= 3, "za dużo ponownych połączeń: {drops}");
}

#[tokio::test]
async fn session_reads_stop_in_the_lobby() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    // Unik: klient wraca do lobby i jego sesja też mówi „Lobby”.
    harness.mock.set(SESSION_PATH, lobby_session()).await;
    let lobbies = harness
        .events
        .matching("app-state", &|state: &Value| {
            state["phase"] == json!("Lobby")
        })
        .len();
    harness.mock.set_phase("Lobby").await;
    // Od chwili, gdy faza Lobby dotarła do automatu, odczyty sesji mają ustać — także umówiony
    // wcześniej odczyt z poprzedniej fazy [CI: pending_session zostawał na Lobby].
    harness
        .events
        .wait("app-state", lobbies, |state| {
            state["phase"] == json!("Lobby")
        })
        .await;
    tokio::time::sleep(timing().tick * 2).await;
    let soon = harness.mock.hit_count(SESSION_PATH);
    tokio::time::sleep(timing().tick * 20).await;
    let later = harness.mock.hit_count(SESSION_PATH);

    assert!(later <= soon, "odczyty sesji nie ustają: {soon} -> {later}");
    harness.task.abort();
}

/// Sesja lobby po uniku: wskazuje ten sam mecz, ale z fazą „Lobby”.
fn lobby_session() -> Vec<u8> {
    new_game_session("Lobby")
}

#[tokio::test]
async fn the_screen_is_refreshed_after_the_backfill_has_written() {
    // Pełny mecz ze starszej historii jest dostępny u klienta: uzupełnianie braków go zapisze.
    let harness = start_with(
        true,
        vec![
            (
                "/lol-match-history/v1/products/lol/current-summoner/matches".to_string(),
                fixture("match-index.json"),
            ),
            (
                format!("/lol-match-history/v1/games/{OLD_GAME}"),
                full_match_for(OLD_GAME),
            ),
        ],
    )
    .await;
    let saved = wait_saved(&harness.db, OLD_GAME, |record| record.stats_fetched).await;
    assert!(saved.stats_fetched);
    let refreshes = harness.events.count("app-state");

    // Odświeżenie ekranu po uzupełnieniu przychodzi po zapisie — inaczej ekran „Koniec gry”
    // pokazywałby szkielet bez statystyk.
    // Uzupełnianie ma jeszcze pięć starszych meczów do sprawdzenia (po 300 ms przerwy).
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        if harness.events.count("app-state") > refreshes || Instant::now() > deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        harness.events.count("app-state") > refreshes,
        "brak odświeżenia ekranu po zapisie uzupełnienia"
    );
    harness.task.abort();
}

#[tokio::test]
async fn demo_scenario_drives_the_real_supervisor() {
    use dejavu_queue_lib::demo::{Demo, DemoSource, play, seed_history};
    use std::sync::atomic::Ordering;

    // Dziennik na czas testu: proces testów integracyjnych ma własny, w folderze tymczasowym.
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let scenario = Demo::launch();
    let db = Arc::new(open_in_memory().unwrap());
    assert!(seed_history(&db, 5).unwrap() >= 20);
    let events = Collector::default();
    let supervisor = Supervisor::<DemoSource>::with_source(db.clone(), Arc::new(events.clone()))
        .with_timing(timing())
        .in_demo(true);
    let running = scenario.running_flag();
    let supervisor_input = supervisor.input();
    let task = tokio::spawn(supervisor.run(Arc::new(move || {
        running.load(Ordering::Relaxed).then(|| Credentials {
            port: 0,
            token: "demo".into(),
        })
    })));
    let input = supervisor_input;
    let player = scenario.clone();
    tokio::spawn(async move {
        play(player, Duration::from_millis(20), 1, 1, Some(input)).await;
    });

    // Cykl zaczyna się od meczu w wyborze postaci, z którego ktoś unika [zgłoszenie 6, pkt 16]:
    // karty tego meczu dochodzą do interfejsu, potem przychodzi stan bez bieżącego meczu,
    // a szkielet znika z bazy.
    let timeline = || events.timeline();
    // Pierwszy widok „Teraz” w cyklu należy do meczu unikniętego.
    let dodged_id = events.first("now", |_| true).await["gameId"]
        .as_i64()
        .expect("identyfikator unikniętego meczu");
    let dodged = json!(dodged_id);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let dodged_at = timeline()
            .iter()
            .position(|(name, value)| name == "now" && value["gameId"] == dodged)
            .expect("karty unikniętego meczu");
        let forgotten = timeline()[dodged_at..].iter().any(|(name, value)| {
            name == "app-state" && value["view"] == "now" && value["gameId"] == json!(null)
        });
        if forgotten || Instant::now() > deadline {
            assert!(
                forgotten,
                "po uniku brak stanu bez bieżącego meczu: {:?}",
                timeline()
                    .iter()
                    .filter(|(name, _)| name == "app-state")
                    .map(|(_, value)| format!("{:?}/{:?}", value["view"].as_str(), value["gameId"]))
                    .collect::<Vec<_>>()
            );
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        !has_match(&db.lock().unwrap(), dodged_id).unwrap(),
        "szkielet unikniętego meczu został"
    );

    // Początek cyklu to trasa ekranów stanu [zgłoszenie 6, pkt 18]: czekanie, klient wyłączony,
    // klient niedostępny, znów połączenie, błąd zapisu — każdy zgłoszony interfejsowi, w tej kolejności.
    // Komunikat „niedostępny” to sam szczegół techniczny — napis nad nim mówi już o braku połączenia.
    let unreachable = events
        .first("app-state", |state| {
            state["problem"]["kind"] == json!("unreachable")
        })
        .await;
    assert_eq!(
        unreachable["problem"]["text"],
        json!("connection refused (demo)")
    );
    let failure = events
        .first("app-state", |state| {
            state["problem"]["kind"] == json!("failure")
        })
        .await;
    let failure_text = failure["problem"]["text"].as_str().unwrap();
    assert!(
        failure_text.contains("database is locked") && !failure_text.contains("Błąd systemu"),
        "błąd działania ma komunikat: {failure_text}"
    );
    let seen = events.matching("app-state", &|_| true);
    let kind = |state: &Value| -> &'static str {
        match state["problem"]["kind"].as_str() {
            Some("failure") => "failure",
            Some("unreachable") => "unreachable",
            // Neutralny stan startowy (klient jeszcze nie sprawdzony) to czekanie, nie brak klienta.
            _ if state["clientConnected"] == json!(true)
                || state["clientChecked"] == json!(false) =>
            {
                "waiting"
            }
            _ => "off",
        }
    };
    let order: Vec<&str> = seen.iter().map(|state| kind(state as &Value)).collect();
    // Przed pierwszym połączeniem jest dokładnie jeden neutralny stan startowy, a żaden nie mówi
    // o braku klienta (po `clientChecked`, nie po `clientConnected`).
    let connected = seen
        .iter()
        .position(|state| state["clientConnected"] == json!(true))
        .expect("stan połączenia");
    let before = &seen[..connected];
    assert_eq!(
        before
            .iter()
            .filter(|state| state["clientChecked"] == json!(false))
            .count(),
        1,
        "neutralne stany startowe: {before:?}"
    );
    assert!(
        before
            .iter()
            .all(|state| state["clientChecked"] == json!(false)),
        "stan przed połączeniem mówi o braku klienta: {before:?}"
    );
    let first_of = |name: &str| order.iter().position(|seen| *seen == name);
    let (waiting, off, unreachable, failed) = (
        first_of("waiting"),
        first_of("off"),
        first_of("unreachable"),
        first_of("failure"),
    );
    assert_eq!(
        (
            waiting.is_some(),
            off.is_some(),
            unreachable.is_some(),
            failed.is_some()
        ),
        (true, true, true, true),
        "stany: {order:?}"
    );
    assert!(
        waiting < off && off < unreachable && unreachable < failed,
        "stany: {order:?}"
    );
    // Po „niedostępny” połączenie wraca, zanim pojawia się błąd zapisu.
    assert!(
        order[unreachable.unwrap()..failed.unwrap()].contains(&"waiting"),
        "stany: {order:?}"
    );

    // Przed pełnym meczem jest lobby [spec 2026-12-25]: trzy osoby, po chwili dołącza czwarta;
    // nazwa kolejki to krótka nazwa trybu, użytkownik jest pierwszy. Nazwy osób dociąga zadanie
    // w tle — czekamy na obraz lobby z nazwą [W-5].
    let lobby = events
        .first("lobby", |lobby| {
            lobby["members"].as_array().is_some_and(|members| {
                members.len() >= 3 && members.get(1).is_some_and(|m| m["gameName"] == "Fang")
            })
        })
        .await;
    assert_eq!(
        (lobby["queueName"].clone(), lobby["capacity"].clone()),
        (json!("ARAM"), json!(5))
    );
    assert_eq!(lobby["members"][0]["isMe"], json!(true));
    assert_eq!(lobby["members"][1]["gameName"], json!("Fang"));
    events
        .first("lobby", |lobby| {
            lobby["members"]
                .as_array()
                .is_some_and(|members| members.len() == 4)
        })
        .await;

    // Wybór postaci: karty dziewięciu graczy z nazwami (dociągniętymi w tle [W-5]).
    let now = events
        .first("now", |now| {
            now["gameId"] != dodged
                && now["allies"]
                    .as_array()
                    .is_some_and(|allies| allies.len() == 4)
                && ["allies", "enemies"].iter().all(|side| {
                    now[side].as_array().is_some_and(|players| {
                        players.iter().all(|player| {
                            player["gameName"]
                                .as_str()
                                .is_some_and(|name| !name.is_empty())
                        })
                    })
                })
        })
        .await;
    let game_id = now["gameId"].as_i64().unwrap();
    assert_eq!(now["me"]["gameName"], "YourNick");
    // Historia z bazy demo: ktoś z dziewięciu już z nami grał.
    let known = now["allies"]
        .as_array()
        .unwrap()
        .iter()
        .chain(now["enemies"].as_array().unwrap())
        .filter(|player| !player["summary"].is_null())
        .count();
    assert!(known >= 1, "gracze z historią: {known}");

    // Zgłoszenie 9, pkt 15: klient znika w trakcie tego meczu na dłużej niż dwa tyknięcia — karty
    // znikają, a stan mówi o wyłączonym kliencie; gdy klient wraca w tej samej grze, karty wracają.
    // (Trasa ekranów stanu przed meczem też ma stany „klient wyłączony, bez meczu” — liczone tu.)
    let gone = |state: &Value| {
        state["clientConnected"] == false
            && state["clientChecked"] == json!(true)
            && state["view"] == "now"
            && state["gameId"].is_null()
    };
    let before = events.matching("app-state", &gone).len();
    events.wait("app-state", before, gone).await;
    let seen_now = events
        .matching("now", &|now: &Value| now["gameId"] == json!(game_id))
        .len();
    let back = events
        .wait("now", seen_now, |now| now["gameId"] == json!(game_id))
        .await;
    assert_eq!(back["allies"].as_array().unwrap().len(), 4);

    // Koniec gry: ekran „Koniec gry” ze stanem oznaczonym jako demo i statystyki w bazie.
    let state = events
        .first("app-state", |state| state["view"] == "postgame")
        .await;
    assert_eq!(state["demo"], json!(true));
    let record = wait_saved(&db, game_id, |record| record.stats_fetched).await;
    assert_eq!(record.players.len(), 10);
    assert!(record.players.iter().all(|player| player.kills.is_some()));

    // Ekran „Koniec gry” dostaje dane z statystykami i z historią z bazy demo.
    let postgame = events
        .first("postgame", |view| {
            view["players"]
                .as_array()
                .is_some_and(|players| players.iter().all(|player| !player["kills"].is_null()))
        })
        .await;
    assert_eq!(postgame["gameId"], json!(game_id));
    assert_eq!(postgame["players"].as_array().unwrap().len(), 9);
    assert!(
        postgame["players"]
            .as_array()
            .unwrap()
            .iter()
            .any(|player| player["matchesAfter"]
                .as_u64()
                .is_some_and(|count| count > 1))
    );
    // Po meczu klient wraca do lobby z drugą osobą, potem szuka gry: wejście do kolejki kończy
    // „Koniec gry”, a lobby jest czytane od nowa w fazie `Lobby` przed kolejką i po niej.
    // (Przed grą lobby miało trzy i cztery osoby, więc dwie osoby to lobby po meczu.)
    events
        .first("lobby", |lobby| {
            lobby["members"]
                .as_array()
                .is_some_and(|members| members.len() == 2)
        })
        .await;

    // Koniec meczu, którego program nie widział [zgłoszenie 9, pkt 13]: klient znika na czas całej
    // gry i wraca dopiero na ekranie po meczu. Mecz, który nigdy nie był bieżący, dostaje ekran
    // „Koniec gry” i statystyki.
    let late = events
        .wait("app-state", 0, |state| {
            state["view"] == "postgame"
                && state["gameId"].as_i64().is_some_and(|seen| seen != game_id)
        })
        .await;
    let late_id = late["gameId"].as_i64().unwrap();
    assert_eq!(late["phase"], json!("EndOfGame"));
    assert_eq!(late["clientConnected"], json!(true));
    let record = wait_saved(&db, late_id, |record| record.stats_fetched).await;
    assert_eq!(record.players.len(), 10);

    // Dziennik zdarzeń (zgłoszenie 9, pkt 13): po całym cyklu odtwarza jego przebieg — połączenie
    // ze strumieniem zdarzeń, fazy, szkielet, statystyki — i nie zawiera żadnej nazwy gracza
    // ani identyfikatora konta.
    let text = journal_text(&journal_dir);
    for expected in [
        " start version=",
        "client connected stream=events",
        "phase ChampSelect source=event",
        "phase EndOfGame source=event",
        "client gone",
        "skeleton saved players=10",
        "stats saved",
        "game found wake=false",
        "view postgame",
        "problem set kind=unreachable",
        "problem cleared",
    ] {
        assert!(
            text.contains(expected),
            "brak w dzienniku: {expected}\n{text}"
        );
    }
    for name in ["YourNick", "Fang", "demo-1", "dejavu-queue.sqlite"] {
        assert!(!text.contains(name), "w dzienniku jest {name}:\n{text}");
    }

    // Mecz Areny w cyklu [zgłoszenie 12, pkt 8]: „Teraz” niesie znacznik `arena`, a po meczu
    // „Koniec gry” pokazuje obu partnerów z trii użytkownika wśród sojuszników — wynik każdego
    // gracza pochodzi z jego własnej trii.
    let arena = events.first("now", |now| now["arena"] == json!(true)).await;
    assert_eq!(arena["queueName"], json!("Arena"));
    assert!(
        arena["allies"]
            .as_array()
            .is_some_and(|allies| allies.is_empty()),
        "w Arenie przed meczem tylko użytkownik jest sojusznikiem: {arena}"
    );
    assert_eq!(arena["enemies"].as_array().map(Vec::len), Some(17));
    let arena_id = arena["gameId"].as_i64().expect("identyfikator meczu Areny");
    let arena_postgame = events
        .first("postgame", |view| {
            view["gameId"] == json!(arena_id)
                && view["players"]
                    .as_array()
                    .is_some_and(|players| players.iter().all(|player| !player["kills"].is_null()))
        })
        .await;
    let players = arena_postgame["players"]
        .as_array()
        .expect("karty graczy Areny");
    assert_eq!(players.len(), 17);
    let allies: Vec<&Value> = players
        .iter()
        .filter(|player| player["isAlly"] == json!(true))
        .collect();
    assert_eq!(
        allies.len(),
        2,
        "partnerzy z trii użytkownika po meczu Areny: {arena_postgame}"
    );
    let owner_win = arena_postgame["me"]["win"].as_bool();
    assert!(owner_win.is_some(), "wynik użytkownika w Arenie");
    assert!(
        allies
            .iter()
            .all(|partner| partner["win"].as_bool() == owner_win),
        "partnerzy z trii mają ten sam wynik: {arena_postgame}"
    );
    task.abort();
}

/// Dziennik nie zawiera poświadczeń klienta: token atrapy ani nagłówek Basic nie trafiają
/// do pliku dziennika, także gdy w tle idą żądania do klienta.
#[tokio::test]
async fn the_journal_never_contains_the_client_credentials() {
    use base64::Engine;

    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let harness = start_with(
        true,
        vec![(
            "/lol-game-queues/v1/queues".to_string(),
            fixture("queues.json"),
        )],
    )
    .await;
    harness.mock.set_phase("Matchmaking").await;
    harness
        .events
        .first("app-state", |state| state["phase"] == json!("Matchmaking"))
        .await;

    let text = journal_text(&journal_dir);
    assert!(
        text.contains("client connected"),
        "brak wpisu o połączeniu:\n{text}"
    );
    assert_eq!(harness.mock.token, "mock-token");
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(format!("riot:{}", harness.mock.token));
    for secret in [harness.mock.token.as_str(), encoded.as_str()] {
        assert!(
            !text.contains(secret),
            "poświadczenia klienta w dzienniku ({secret}):\n{text}"
        );
    }
    assert!(
        !text.contains("authorization"),
        "nagłówek autoryzacji w dzienniku:\n{text}"
    );
    harness.task.abort();
}

/// Zgłoszenie 9, pkt 2: mecz poza zakresem [D17] (tu narzędzie treningowe) niczego nie zapisuje,
/// a stan aplikacji mówi o nim — ekran „Teraz” pokazuje napis zamiast czekać na grę.
#[tokio::test]
async fn a_training_game_is_not_saved_and_is_named_in_the_state() {
    let harness = start(true).await;
    let mut training: Value = serde_json::from_slice(&new_game_session("ChampSelect")).unwrap();
    training["gameData"]["gameId"] = json!(777);
    training["gameData"]["gameMode"] = json!("PRACTICETOOL");
    training["gameData"]["queue"]["id"] = json!(4000);
    let everyone = training["gameData"]["teamOne"]
        .as_array()
        .unwrap()
        .iter()
        .chain(training["gameData"]["teamTwo"].as_array().unwrap())
        .find(|player| player["puuid"] == json!(ME))
        .cloned()
        .expect("właściciel w sesji");
    training["gameData"]["teamOne"] = json!([everyone]);
    training["gameData"]["teamTwo"] = json!([]);
    harness
        .mock
        .set(SESSION_PATH, serde_json::to_vec(&training).unwrap())
        .await;
    harness.mock.set_phase("ChampSelect").await;

    let state = harness
        .events
        .first("app-state", |state| state["outside"] == json!("training"))
        .await;
    assert_eq!(state["view"], json!("now"));
    assert!(state["gameId"].is_null());

    // Nic z tego meczu nie trafia do bazy ani na ekran.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!has_match(&harness.db.lock().unwrap(), 777).unwrap());
    assert_eq!(harness.events.count("now"), 0);

    // Koniec treningu: napis znika.
    harness.mock.set_phase("Lobby").await;
    harness
        .events
        .first("app-state", |state| {
            state["phase"] == json!("Lobby") && state["outside"].is_null()
        })
        .await;
    harness.task.abort();
}

/// Zdarzenie klienta innego typu niż zmiana fazy — takie strumień pomija.
const UNRELATED_EVENT: &str = r#"{"uri":"/lol-chat/v1/friends","eventType":"Update","data":[]}"#;

/// Zgłoszenie 9, pkt 13: program działał od początku do końca meczu, a końca gry nie zauważył.
/// Gniazdo zdarzeń może zamilczeć albo zgubić wiadomość: faza sprawdzana najwyżej jednym żądaniem
/// na tyknięcie musi to nadrobić.
#[tokio::test]
async fn a_silent_event_stream_cannot_hide_the_end_of_a_game() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;

    // Klient kończy grę, ale zdarzenie o zmianie fazy nie dochodzi: zmienia się tylko odpowiedź
    // na pytanie o fazę. Pełny mecz jest już dostępny.
    harness.mock.set_phase_quiet("EndOfGame").await;
    harness
        .mock
        .set(FULL_MATCH_PATH, full_match_for(NEW_GAME))
        .await;

    harness
        .events
        .first("app-state", |state| state["view"] == "postgame")
        .await;
    let record = wait_saved(&harness.db, NEW_GAME, |record| record.stats_fetched).await;
    assert_eq!(record.players.len(), 10);
    harness.task.abort();
}

/// Budżet żądań: z gniazdem fazę sprawdza najwyżej jedno żądanie na tyknięcie — także wtedy, gdy
/// gniazdo milczy i sprawdzanie trwa co tyknięcie przez cały mecz.
#[tokio::test]
async fn phase_checks_take_at_most_one_request_per_tick() {
    let harness = start(true).await;
    let ticks: u32 = 25;
    let first = harness.mock.hit_count(PHASE_PATH);
    tokio::time::sleep(timing().tick * ticks).await;
    let checks = harness.mock.hit_count(PHASE_PATH) - first;

    // Dolna granica jest luźna: na obciążonym runnerze tyknięcia bywają spóźnione (limit „najwyżej
    // jedno na tyknięcie" pilnuje górna).
    assert!(
        checks >= ticks as usize / 4,
        "gniazdo milczy, więc faza jest sprawdzana regularnie: {checks}"
    );
    assert!(
        checks <= ticks as usize + 2,
        "więcej niż jedno żądanie o fazę na tyknięcie: {checks}"
    );
    harness.task.abort();
}

/// Ruchliwe gniazdo nie jest odpytywane co tyknięcie, ale co `phase_check` faza jest sprawdzana
/// mimo ruchu: gdyby klient przestał wysyłać zdarzenia fazy albo zmienił ich format, zmiana fazy
/// i tak zostanie zauważona.
#[tokio::test]
async fn a_busy_event_stream_is_checked_now_and_then() {
    let mut timing = timing();
    timing.phase_check = Duration::from_millis(120);
    let harness = start_timing(MockLcu::start(base_routes()).await, true, timing.clone()).await;
    // Przez cały test co 10 ms przychodzi zdarzenie innego typu — gniazdo nigdy nie milczy.
    let sender = harness.mock.sender();
    let chatter = tokio::spawn(async move {
        loop {
            sender.send(UNRELATED_EVENT).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    // Pierwsze tyknięcie po połączeniu zawsze sprawdza fazę: odczekujemy je, zanim zaczniemy liczyć.
    tokio::time::sleep(timing.tick * 3).await;

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase_quiet("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    // Liczymy dokładnie 15 tyknięci od chwili, gdy mecz jest już na ekranie (faza się nie zmienia,
    // więc liczą się same okresowe sprawdzenia): przy sprawdzaniu co tyknięcie byłoby ich 15,
    // w rytmie `phase_check` (120 ms) — około pięciu.
    let before = harness.mock.hit_count(PHASE_PATH);
    tokio::time::sleep(timing.tick * 15).await;
    chatter.abort();
    let checks = harness.mock.hit_count(PHASE_PATH) - before;
    // Okno 15 tyknięć daje około pięciu sprawdzeń; dwa to marża na rozciągnięte tyknięcia.
    assert!(
        checks >= 2,
        "brak regularnego sprawdzania fazy przy ruchliwym gnieździe: {checks}"
    );
    assert!(
        checks <= 8,
        "sprawdzanie częstsze niż co `phase_check`: {checks} w 15 tyknięciach"
    );
    harness.task.abort();
}

/// Budżet żądań [design §11]: jedna gra — fazy, sesja, nazwy, statyczne dane i pełny mecz —
/// to mniej niż sto zapytań do klienta łącznie, a każde z nich to `GET`.
#[tokio::test]
async fn a_whole_game_takes_fewer_than_a_hundred_requests() {
    let mut routes = base_routes();
    routes.push((
        "/lol-game-queues/v1/queues".to_string(),
        fixture("queues.json"),
    ));
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    // Faza `None`: lobby nie jest odpytywane w tle (w Lobby szłoby co dwa tyknięcia).
    let harness = start_timing_at(mock, true, timing(), "None").await;

    // Uzupełnianie braków na starcie (kolejki i pierwsza strona indeksu z pauzą 300 ms) poza
    // pomiarem: poczekaj, aż ruch do klienta poza sprawdzaniem fazy (robi to co tyknięcie)
    // ustanie na dłużej niż pauza importu.
    let non_phase = || harness.mock.hit_total() - harness.mock.hit_count(PHASE_PATH);
    let mut settled = non_phase();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        tokio::time::sleep(Duration::from_millis(350)).await;
        let now = non_phase();
        if now == settled {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "ruch do klienta na starcie nie ustaje: {now}"
        );
        settled = now;
    }
    let baseline = harness.mock.hit_total();

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    for phase in ["GameStart", "InProgress", "EndOfGame"] {
        harness
            .mock
            .set(SESSION_PATH, new_game_session(phase))
            .await;
        harness.mock.set_phase(phase).await;
    }
    wait_saved(&harness.db, NEW_GAME, |record| record.stats_fetched).await;
    // Odczekaj na odczyty po zakończeniu gry (ekran „Koniec gry” i sesja końca).
    tokio::time::sleep(timing().tick * 4).await;

    let all = harness.mock.hit_log();
    let hits = &all[baseline..];
    let total = hits.len();
    assert!(total > 0, "żadnych żądań w trakcie gry");
    assert!(
        total < 100,
        "gra zajęła {total} żądań do klienta (limit 100): {:?}",
        hits.iter()
            .map(|hit| hit.target.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        hits.iter().all(|hit| hit.method.as_str() == "GET"),
        "gra wysłała metodę inną niż GET: {:?}",
        hits.iter()
            .map(|hit| (hit.method.as_str(), hit.target.as_str()))
            .collect::<Vec<_>>()
    );
    harness.task.abort();
}

/// Tryb bez gniazda: odczytana faza trafia do automatu tylko przy zmianie. Przez mecz sesja nie
/// jest więc czytana przy każdym tyknięciu (dawniej: dwa żądania co tyknięcie przez całą grę),
/// a zmiana fazy nadal jest zauważana.
#[tokio::test]
async fn polling_reads_the_session_only_when_the_phase_changes() {
    let harness = start(false).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    harness
        .events
        .first("app-state", |state| state["phase"] == "InProgress")
        .await;
    tokio::time::sleep(timing().tick * 3).await;

    let before = harness.mock.hit_count(SESSION_PATH);
    tokio::time::sleep(timing().tick * 12).await;
    let reads = harness.mock.hit_count(SESSION_PATH) - before;
    assert!(
        reads <= 2,
        "sesja czytana co tyknięcie: {reads} w 12 tyknięciach"
    );

    harness.mock.set_phase("EndOfGame").await;
    harness
        .events
        .first("app-state", |state| state["view"] == "postgame")
        .await;
    harness.task.abort();
}

/// Zgłoszenie 9, pkt 13 (uzupełnienie): po wyczerpaniu szybkich prób odczyty sesji wracają wolnym
/// tempem, dopóki trwa faza gry, a mecz nie jest bieżący. Klient, który na początku wyboru postaci
/// nie miał jeszcze sesji, nie kosztuje użytkownika kart do końca wyboru.
#[tokio::test]
async fn session_reads_come_back_slowly_while_a_game_is_not_current() {
    let harness = start(true).await;
    harness.mock.remove(SESSION_PATH).await;
    harness.mock.set_phase("ChampSelect").await;

    // Szybkie próby: pierwsza i tyle ponowień, ile wynosi limit.
    let quick = usize::from(SESSION_RETRIES) + 1;
    wait_hits(&harness, SESSION_PATH, quick).await;
    // Potem wolne tempo: w czterdziestu tyknięciach najwyżej nieco ponad połowa odczytów, nie
    // co tyknięcie. Okno jest długie, żeby pomiar nie zależał od tempa runnera.
    tokio::time::sleep(timing().tick * 40).await;
    let slow = harness.mock.hit_count(SESSION_PATH) - quick;
    assert!(slow <= 26, "po limicie odczyty nadal co tyknięcie: {slow}");

    // Sesja pojawia się u klienta bez żadnego zdarzenia fazy: mecz i tak trafia na ekran.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(now["gameId"], json!(NEW_GAME));
    harness.task.abort();
}

/// Zgłoszenie 9, pkt 13: program łączy się z klientem, gdy ten już pokazuje ekran po meczu —
/// mecz nigdy nie był bieżący (odczyty sesji w trakcie gry się nie udały, klient był
/// restartowany). Sesja z tej fazy mówi, który mecz się skończył: dostaje ekran „Koniec gry”
/// i statystyki, a sygnału „znaleziono grę” nie ma — gra już się skończyła.
#[tokio::test]
async fn a_game_that_ended_before_the_app_noticed_gets_its_end_of_game_screen() {
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(SESSION_PATH, new_game_session("EndOfGame")).await;
    let harness = start_timing_at(mock, true, timing(), "EndOfGame").await;

    let state = harness
        .events
        .first("app-state", |state| {
            state["view"] == "postgame" && state["gameId"] == json!(NEW_GAME)
        })
        .await;
    assert_eq!(state["phase"], json!("EndOfGame"));
    let postgame = harness
        .events
        .first("postgame", |view| {
            view["gameId"] == json!(NEW_GAME) && !view["me"]["kills"].is_null()
        })
        .await;
    assert_eq!(postgame["players"].as_array().unwrap().len(), 9);
    assert_eq!(harness.events.count("game-found"), 0);
    assert_eq!(harness.events.count("show-window"), 0);
    harness.task.abort();
}

/// Mecz zakończony, który baza już ma ze statystykami (uzupełnienie braków przy połączeniu
/// wyprzedziło odczyt sesji), też dostaje ekran „Koniec gry”: dla użytkownika to ta sama sytuacja.
#[tokio::test]
async fn an_ended_game_already_saved_with_stats_is_still_shown() {
    use dejavu_queue_lib::lcu::raw::FullMatch;

    let mock = MockLcu::start(base_routes()).await;
    mock.set(SESSION_PATH, new_game_session("EndOfGame")).await;
    let full: FullMatch = serde_json::from_slice(&full_match_for(NEW_GAME)).unwrap();
    let harness = prepare_start(mock, true, timing(), "EndOfGame", |db| {
        dejavu_queue_lib::matches::save_full_match(db, NEW_GAME, &full, ME, "").unwrap();
    })
    .await;

    let postgame = harness
        .events
        .first("postgame", |view| {
            view["gameId"] == json!(NEW_GAME) && !view["me"]["kills"].is_null()
        })
        .await;
    assert_eq!(postgame["players"].as_array().unwrap().len(), 9);
    assert_eq!(harness.events.count("game-found"), 0);
    harness.task.abort();
}

/// Sesja klienta może jeszcze mówić o końcu poprzedniej gry, gdy rozpoczął się nowy wybór
/// postaci: taki odczyt jest przestarzały i niczego nie adoptuje — czekamy na właściwą sesję.
#[tokio::test]
async fn a_stale_end_of_game_session_in_a_new_game_adopts_nothing() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("EndOfGame"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(
        harness.events.count("postgame"),
        0,
        "ekran „Koniec gry” starej gry"
    );
    assert_eq!(harness.events.count("game-found"), 0);
    assert!(
        harness
            .events
            .matching("app-state", &|state| state["view"] == "postgame")
            .is_empty()
    );

    // Sesja nadgania klienta: karty nowego meczu.
    let mut session: Value = serde_json::from_slice(&new_game_session("ChampSelect")).unwrap();
    session["gameData"]["gameId"] = json!(NEW_GAME + 1);
    harness
        .mock
        .set(SESSION_PATH, serde_json::to_vec(&session).unwrap())
        .await;
    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME + 1))
        .await;
    assert_eq!(now["gameId"], json!(NEW_GAME + 1));
    assert_eq!(harness.events.count("postgame"), 0);
    harness.task.abort();
}

/// Zgłoszenie 9, pkt 15: użytkownik wyłączył grę, a ekran „Gra” nadal pokazywał stary mecz —
/// zareagowała tylko kropka w pasku. Gdy klienta nie ma od dwóch tyknięć, karty ustępują ekranowi
/// „Klient League nie jest uruchomiony”; gdy klient wraca w tej samej grze — wracają.
#[tokio::test]
async fn game_screens_give_way_when_the_client_stays_away_and_come_back_with_the_client() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    let (port, token) = (harness.mock.port, harness.mock.token.clone());

    // Klient znika na dłużej niż dwa tyknięcia: karty znikają, stan mówi o wyłączonym kliencie.
    harness.mock.stop().await;
    *harness.creds.lock().unwrap() = None;
    let gone = harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == false
                && state["clientChecked"] == json!(true)
                && state["view"] == "now"
                && state["gameId"].is_null()
        })
        .await;
    assert_eq!(gone["phase"], json!(null));
    assert_eq!(harness.events.count("game-found"), 1);

    // Klient wraca w tej samej grze: mecz jest czytany jak nowy i wraca na ekran…
    let mut routes = base_routes();
    routes.push((SESSION_PATH.to_string(), new_game_session("InProgress")));
    let restarted = MockLcu::start_on(port, routes).await;
    restarted.set_phase_quiet("InProgress").await;
    *harness.creds.lock().unwrap() = Some(Credentials { port, token });
    let now = harness
        .events
        .wait("now", 2, |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(now["gameId"], json!(NEW_GAME));
    assert_eq!(now["enemies"].as_array().unwrap().len(), 5);
    // …bez drugiego sygnału „znaleziono grę”.
    assert_eq!(harness.events.count("game-found"), 1);
    harness.task.abort();
    restarted.stop().await;
}

#[tokio::test]
async fn the_postgame_screen_gives_way_when_the_client_stays_away() {
    let harness = start(true).await;
    reach_postgame(&harness).await;

    harness.mock.stop().await;
    *harness.creds.lock().unwrap() = None;

    let gone = harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == false
                && state["clientChecked"] == json!(true)
                && state["view"] == "now"
                && state["gameId"].is_null()
        })
        .await;
    assert_eq!(gone["view"], json!("now"));
    harness.task.abort();
}

/// Krótki brak klienta (poniżej dwóch tyknięć — np. jego restart) nie zdejmuje meczu z ekranu.
#[tokio::test]
async fn a_short_client_outage_keeps_the_game_on_screen() {
    // Próg nieobecności dłuższy niż cała przerwa w teście: odtworzenie klienta-atrapy na wolnym
    // runnerze nie może sprawić, że „krótka” przerwa przekroczyła próg.
    let lenient = Timing {
        absent_after: Duration::from_secs(2),
        ..timing()
    };
    let harness = prepare_start(
        MockLcu::start(base_routes()).await,
        true,
        lenient,
        "Lobby",
        |_| {},
    )
    .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    let (port, token) = (harness.mock.port, harness.mock.token.clone());

    harness.mock.stop().await;
    *harness.creds.lock().unwrap() = None;
    harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == false && state["clientChecked"] == json!(true)
        })
        .await;
    let restarted = MockLcu::start_on(port, base_routes()).await;
    restarted.set_phase_quiet("ChampSelect").await;
    *harness.creds.lock().unwrap() = Some(Credentials { port, token });
    harness
        .events
        .first("app-state", |state| state["clientConnected"] == true)
        .await;
    tokio::time::sleep(timing().tick * 4).await;

    // Przed pierwszym połączeniem jest dokładnie jeden neutralny stan startowy, a żaden nie mówi
    // o braku klienta (po `clientChecked`, nie po `clientConnected`).
    let seen = harness.events.matching("app-state", &|_| true);
    let connected = seen
        .iter()
        .position(|state| state["clientConnected"] == json!(true))
        .expect("stan połączenia");
    let before = &seen[..connected];
    assert_eq!(
        before
            .iter()
            .filter(|state| state["clientChecked"] == json!(false))
            .count(),
        1,
        "neutralne stany startowe: {before:?}"
    );
    assert!(
        before
            .iter()
            .all(|state| state["clientChecked"] == json!(false)),
        "stan przed połączeniem mówi o braku klienta: {before:?}"
    );
    // Stany z czasu braku klienta (kropka gaśnie od razu) nie mogą być bez bieżącego meczu.
    let cleared = harness.events.matching("app-state", &|state| {
        state["clientConnected"] == false
            && state["clientChecked"] == json!(true)
            && state["view"] == "now"
            && state["gameId"].is_null()
    });
    assert!(
        cleared.is_empty(),
        "krótki brak klienta zdjął mecz z ekranu: {cleared:?}"
    );
    assert_eq!(harness.events.count("game-found"), 1);
    harness.task.abort();
    restarted.stop().await;
}

/// Unik przez zamknięcie klienta w wyborze postaci (uwaga recenzenta do pkt 15): szkielet meczu,
/// który się nie odbył, znika z bazy — jak przy uniku przez powrót do lobby.
#[tokio::test]
async fn a_dodge_by_closing_the_client_leaves_no_skeleton() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert!(has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap());

    harness.mock.stop().await;
    *harness.creds.lock().unwrap() = None;
    harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == false
                && state["clientChecked"] == json!(true)
                && state["gameId"].is_null()
        })
        .await;

    let deadline = Instant::now() + Duration::from_secs(8);
    while has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap() {
        assert!(
            Instant::now() < deadline,
            "szkielet unikniętego meczu został w bazie"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    harness.task.abort();
}

/// Po zamknięciu „Koniec gry” przez „Historia” faza u klienta nadal mówi o końcu gry, a mecz nie
/// jest już bieżący. Sesja z tej fazy jest czytana jeszcze raz — jak przy każdej zmianie stanu —
/// i potem program milknie: nie pyta co dwa tyknięcia, dopóki klient nie opuści ekranu po meczu
/// (uwaga recenzenta do D3).
#[tokio::test]
async fn session_reads_after_a_game_stop_once_the_game_was_read() {
    let harness = start(true).await;
    reach_postgame(&harness).await;
    harness.input.send(Input::OpenHistory).unwrap();
    harness
        .events
        .first("app-state", |state| state["view"] == "history")
        .await;
    // Jedna zmiana stanu automatu (faza końca bez meczu bieżącego) uprawnia do jednego odczytu.
    tokio::time::sleep(timing().tick * 6).await;

    let before = harness.mock.hit_count(SESSION_PATH);
    tokio::time::sleep(timing().tick * 12).await;
    let reads = harness.mock.hit_count(SESSION_PATH) - before;
    assert!(
        reads <= 1,
        "sesja czytana bez końca po zamknięciu „Koniec gry”: {reads} w 12 tyknięciach"
    );
    harness.task.abort();
}

/// Sesja z fazy końca musi być meczem użytkownika (uwaga recenzenta): gdy na liście graczy nie ma
/// jego konta (oglądanie cudzej gry, powtórka), program niczego nie adoptuje, nie zapisuje cudzego
/// meczu i przestaje pytać.
#[tokio::test]
async fn an_ended_game_that_is_not_the_users_is_not_adopted() {
    let mut foreign: Value = serde_json::from_slice(&new_game_session("EndOfGame")).unwrap();
    let mut index = 0;
    for team in ["teamOne", "teamTwo"] {
        for player in foreign["gameData"][team].as_array_mut().unwrap() {
            player["puuid"] = json!(format!("cudzy-gracz-{index}"));
            index += 1;
        }
    }
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(SESSION_PATH, serde_json::to_vec(&foreign).unwrap())
        .await;
    let harness = start_timing_at(mock, true, timing(), "EndOfGame").await;

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        harness.events.count("postgame"),
        0,
        "ekran „Koniec gry” cudzego meczu"
    );
    assert!(!has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap());
    assert_eq!(harness.mock.hit_count(FULL_MATCH_PATH), 0);
    // Pytania o sesję też ustają: nie ma czego adoptować.
    let before = harness.mock.hit_count(SESSION_PATH);
    tokio::time::sleep(timing().tick * 12).await;
    assert!(
        harness.mock.hit_count(SESSION_PATH) - before <= 1,
        "pytania o cudzą sesję nie ustają"
    );
    harness.task.abort();
}

/// Stan „ekran «Teraz» po zakończonym meczu”: faza u klienta nadal mówi o końcu gry, a mecz nie
/// jest już bieżący — tak wygląda przejście z „Koniec gry” do „Teraz” po czasie bezczynności.
fn left_postgame(state: &Value) -> bool {
    state["view"] == "now" && state["gameId"].is_null() && state["phase"] == "EndOfGame"
}

/// Aplikacja doprowadzona do „Koniec gry” z podanym czasem bezczynności tego ekranu,
/// odstępami pytań o statystyki i dodatkowymi odpowiedziami klienta.
async fn postgame_with(
    idle: Duration,
    stats_delays: Vec<Duration>,
    extra: Vec<(String, Vec<u8>)>,
) -> Harness {
    let mut timing = timing();
    timing.postgame_idle = idle;
    if !stats_delays.is_empty() {
        timing.stats_delays = stats_delays;
    }
    let mut routes = base_routes();
    routes.extend(extra);
    let harness = prepare_start(MockLcu::start(routes).await, true, timing, "Lobby", |_| {}).await;
    reach_postgame(&harness).await;
    harness
}

/// Zgłoszenie 9, pkt 8: „Koniec gry” nie zostaje ciągle — po czasie bezczynności wraca ekran
/// „Teraz”, a zakończony mecz przestaje być bieżący.
#[tokio::test]
async fn the_postgame_screen_leaves_after_the_idle_time() {
    let harness = postgame_with(Duration::from_millis(240), Vec::new(), Vec::new()).await;

    let state = harness.events.first("app-state", left_postgame).await;

    assert_eq!(state["view"], json!("now"));
    assert!(state["gameId"].is_null());
    harness.task.abort();
}

/// Akcja gracza przy polu notatki (otwarcie, wpisywanie, zamknięcie) startuje zegar od nowa:
/// przez ok. półtorej sekundy — dłużej niż limit — ekran zostaje, a po ustaniu aktywności znika.
#[tokio::test]
async fn player_activity_keeps_the_postgame_screen_up() {
    // Marginesy szerokie z myślą o wolnym runnerze: sygnał co 250 ms, limit 1 s.
    let harness = postgame_with(Duration::from_millis(1000), Vec::new(), Vec::new()).await;

    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        harness.input.send(Input::PostgameActivity).unwrap();
    }
    assert!(
        harness
            .events
            .matching("app-state", &left_postgame)
            .is_empty(),
        "ekran zniknął mimo aktywności gracza"
    );

    harness.events.first("app-state", left_postgame).await;
    harness.task.abort();
}

/// Statystyki przychodzą później niż ekran (tu: pełny mecz po 300 ms): dopiero po ich zapisie
/// zaczyna się czas bezczynności, żeby K/D/A zdążyło się pokazać. Bez tego restartu ekran
/// znikałby po 600 ms od pokazania.
#[tokio::test]
async fn arriving_stats_restart_the_idle_clock() {
    let harness = postgame_with(
        Duration::from_millis(600),
        vec![Duration::from_millis(300)],
        vec![(FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME))],
    )
    .await;
    let shown = Instant::now();

    harness.events.first("app-state", left_postgame).await;

    assert!(
        shown.elapsed() >= Duration::from_millis(770),
        "ekran zniknął przed upływem czasu od zapisu statystyk: {:?}",
        shown.elapsed()
    );
    assert!(
        saved(&harness.db, NEW_GAME).is_some_and(|record| record.stats_fetched),
        "statystyki miały zostać zapisane"
    );
    harness.task.abort();
}

/// Otwarte pole notatki wstrzymuje zegar bezczynności (słowa użytkownika z 2026-12-23: „gdy
/// otworzono edytor, resetuj zegar i startuj dopiero po zapisaniu”): ktoś otwiera pole i myśli
/// dłużej niż czas bezczynności — ekran zostaje; po zamknięciu pola znika po tym czasie
/// (uwaga recenzenta: bez tego niedokończony tekst zostawał zapisany jako notatka).
#[tokio::test]
async fn an_open_note_editor_holds_the_postgame_screen_until_it_is_closed() {
    let harness = postgame_with(Duration::from_millis(240), Vec::new(), Vec::new()).await;
    harness.input.send(Input::PostgameEditing(true)).unwrap();

    tokio::time::sleep(timing().tick * 20).await;
    assert!(
        harness
            .events
            .matching("app-state", &left_postgame)
            .is_empty(),
        "ekran zniknął mimo otwartego pola notatki"
    );

    let closed = Instant::now();
    harness.input.send(Input::PostgameEditing(false)).unwrap();
    harness.events.first("app-state", left_postgame).await;
    assert!(
        closed.elapsed() >= Duration::from_millis(200),
        "po zamknięciu pola zegar nie startował od nowa: {:?}",
        closed.elapsed()
    );
    harness.task.abort();
}

/// Zapis statystyk innego meczu (np. poprzedniej gry, dokończanej w tle) nie przedłuża ekranu
/// „Koniec gry” bieżącego meczu.
#[tokio::test]
async fn stats_of_another_game_do_not_extend_the_postgame_screen() {
    let harness = postgame_with(Duration::from_millis(1000), Vec::new(), Vec::new()).await;
    let shown = Instant::now();

    tokio::time::sleep(Duration::from_millis(500)).await;
    harness
        .input
        .send(Input::FullMatchSaved(NEW_GAME + 5))
        .unwrap();
    harness.events.first("app-state", left_postgame).await;

    // Zegar biegnie od pokazania ekranu (1000 ms bezczynności + tyknięcie); bez poprawki cudze
    // statystyki z 500. ms startowałyby go od nowa i ekran zostawał do ok. 1500 ms. Górny margines
    // 250 ms, żeby wolny runner nie podawał poprawnej wersji za błędną.
    assert!(
        shown.elapsed() < Duration::from_millis(1250),
        "cudze statystyki przedłużyły ekran: {:?}",
        shown.elapsed()
    );
    harness.task.abort();
}

/// Konto o pustym `puuid` (niekompletna odpowiedź klienta) nie może sprawić, że program
/// odrzuci sesję własnego meczu jako cudzą i przestaje jej szukać — koniec gry musiałby wtedy
/// przepaść na stałe w tej fazie (uwaga recenzenta).
#[tokio::test]
async fn an_ended_game_is_adopted_once_the_account_is_known() {
    let mut without_puuid: Value =
        serde_json::from_slice(&fixture("current-summoner.json")).unwrap();
    without_puuid["puuid"] = json!("");
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(ME_PATH, serde_json::to_vec(&without_puuid).unwrap())
        .await;
    mock.set(SESSION_PATH, new_game_session("EndOfGame")).await;
    let harness = start_timing_at(mock, true, timing(), "EndOfGame").await;

    // Konta jeszcze nie ma: nic nie adoptować, ale też nie zrezygnować.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(harness.events.count("postgame"), 0);
    assert!(!has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap());

    // Klient odpowiada kompletnie: najbliższa zmiana fazy czyta sesję i przyjmuje mecz.
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
    harness.mock.set_phase("WaitingForStats").await;
    harness
        .events
        .first("app-state", |state| {
            state["view"] == "postgame" && state["gameId"] == json!(NEW_GAME)
        })
        .await;
    harness.task.abort();
}

/// Odczyt sesji, który z niczym nie wraca (klient łączy się w fazie po meczu, a konto nie ma
/// jeszcze identyfikatora), liczy się do limitu szybkich prób jak nieudany: po nim sesja jest
/// czytana wolno, a nie przy każdym tyknięciu — razem z pytaniem o konto przy każdym odczycie.
/// Uwaga trzeciej recenzji: licznik był zerowany przy każdym udanym odczycie, więc dla „brak
/// konta” i „pusty skład” limit nie działał (żądania co tyknięcie do końca fazy).
#[tokio::test]
async fn session_reads_that_cannot_be_used_count_toward_the_quick_limit() {
    let mut without_puuid: Value =
        serde_json::from_slice(&fixture("current-summoner.json")).unwrap();
    without_puuid["puuid"] = json!("");
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(ME_PATH, serde_json::to_vec(&without_puuid).unwrap())
        .await;
    mock.set(SESSION_PATH, new_game_session("EndOfGame")).await;
    // Uzupełnianie braków czeka na konto poza pomiarem: inaczej jego własne, ograniczone pytania
    // o konto mieszałyby się z pytaniami odczytu sesji.
    let mut slow_account = timing();
    slow_account.account_wait = Duration::from_secs(3600);
    let harness = start_timing_at(mock, true, slow_account, "EndOfGame").await;

    // Szybkie próby: pierwsza i tyle ponowień, ile wynosi limit.
    let quick = usize::from(SESSION_RETRIES) + 1;
    wait_hits(&harness, SESSION_PATH, quick).await;
    let account_asks = harness.mock.hit_count(ME_PATH);

    // Potem cisza do zmiany fazy: udany odczyt w fazie po meczu kończy wolne odczyty.
    tokio::time::sleep(timing().tick * 40).await;
    let slow = harness.mock.hit_count(SESSION_PATH) - quick;
    assert_eq!(slow, 0, "bez konta sesja jest czytana dalej w tle: {slow}");
    let asked = harness.mock.hit_count(ME_PATH) - account_asks;
    assert!(
        asked <= 1,
        "bez identyfikatora program pyta o konto w tle: {asked}"
    );
    assert_eq!(harness.events.count("postgame"), 0);

    // Klient odpowiada kompletnie: zmiana fazy czyta sesję jeszcze raz i przyjmuje mecz.
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
    harness.mock.set_phase("WaitingForStats").await;
    harness
        .events
        .first("app-state", |state| {
            state["view"] == "postgame" && state["gameId"] == json!(NEW_GAME)
        })
        .await;
    harness.task.abort();
}

/// Sesja z fazy po meczu bez żadnego gracza na liście (klient jeszcze nie uzupełnił składu) jest
/// czytana ponownie — też w limicie szybkich prób; gdy skład się pojawi, mecz dostaje ekran
/// „Koniec gry”.
#[tokio::test]
async fn an_ended_game_with_an_empty_roster_is_read_again_until_the_roster_appears() {
    let mut empty: Value = serde_json::from_slice(&new_game_session("EndOfGame")).unwrap();
    empty["gameData"]["teamOne"] = json!([]);
    empty["gameData"]["teamTwo"] = json!([]);
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(SESSION_PATH, serde_json::to_vec(&empty).unwrap())
        .await;
    let harness = start_timing_at(mock, true, timing(), "EndOfGame").await;

    let quick = usize::from(SESSION_RETRIES) + 1;
    wait_hits(&harness, SESSION_PATH, quick).await;
    tokio::time::sleep(timing().tick * 40).await;
    let slow = harness.mock.hit_count(SESSION_PATH) - quick;
    assert_eq!(
        slow, 0,
        "przy pustym składzie sesja jest czytana dalej w tle: {slow}"
    );
    assert_eq!(harness.events.count("postgame"), 0);
    assert!(!has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap());

    harness
        .mock
        .set(SESSION_PATH, new_game_session("EndOfGame"))
        .await;
    harness.mock.set_phase("WaitingForStats").await;
    harness
        .events
        .first("app-state", |state| {
            state["view"] == "postgame" && state["gameId"] == json!(NEW_GAME)
        })
        .await;
    harness.task.abort();
}

/// Na liście sesji nie ma konta użytkownika, ale jeden z graczy nie ma identyfikatora
/// (niekompletna odpowiedź klienta): nie da się rozstrzygnąć, czy to cudza sesja. Taka sesja nie
/// jest pomijana na całą fazę jak sesja cudza, tylko czytana ponownie — a gdy identyfikator się
/// pojawi, własny mecz jest przyjmowany. Inaczej koniec gry przepadałby na stałe w tej fazie.
#[tokio::test]
async fn an_ended_session_with_a_player_without_an_id_is_not_given_up() {
    let me: Value = serde_json::from_slice(&fixture("current-summoner.json")).unwrap();
    let mut undecided: Value = serde_json::from_slice(&new_game_session("EndOfGame")).unwrap();
    for team in ["teamOne", "teamTwo"] {
        for member in undecided["gameData"][team].as_array_mut().unwrap() {
            if member["puuid"] == me["puuid"] {
                member["puuid"] = json!("");
            }
        }
    }
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(SESSION_PATH, serde_json::to_vec(&undecided).unwrap())
        .await;
    // W-4: ponowienia odczytu idą w rytmie `session_reload`, nie tyknięcia — przerwa między
    // próbami musi być dłuższa niż 150 ms, żeby po naprawie odpowiedzi sesja była jeszcze pytana.
    let pacing = Timing {
        session_reload: Duration::from_millis(250),
        ..timing()
    };
    let harness = start_timing_at(mock, true, pacing, "EndOfGame").await;

    // Bez rozstrzygnięcia nic nie jest adoptowane, ale sesja nie jest też odpuszczana.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(harness.events.count("postgame"), 0);

    harness
        .mock
        .set(SESSION_PATH, new_game_session("EndOfGame"))
        .await;
    harness
        .events
        .first("app-state", |state| {
            state["view"] == "postgame" && state["gameId"] == json!(NEW_GAME)
        })
        .await;
    harness.task.abort();
}

#[tokio::test]
async fn at_start_without_a_client_the_boot_state_is_still_sent() {
    // Zgłoszenie 17: start programu z wyłączonym klientem niczego nie zmienia w maszynie — a stan
    // startowy („Teraz”, klient wyłączony) ma trafić do pamięci i interfejsu od razu, nie dopiero
    // po przełączeniu zakładki (do tej pory „Teraz” zostawało czarne).
    let db = Arc::new(open_in_memory().unwrap());
    let events = Collector::default();
    let supervisor = Supervisor::new(db, Arc::new(events.clone())).with_timing(timing());
    let task = tokio::spawn(supervisor.run(Arc::new(|| None)));

    let state = events.first("app-state", |_| true).await;
    assert_eq!(state["clientConnected"], json!(false));
    assert_eq!(state["clientChecked"], json!(true));
    assert_eq!(state["view"], json!("now"));
    task.abort();
}

/// Klient działa od startu: pierwszy stan jest neutralny (`clientChecked: false`), więc „Teraz”
/// od razu pokazuje czekanie, a „klient wyłączony” nie mignie przed połączeniem. Po połączeniu
/// `clientChecked` jest już `true`.
#[tokio::test]
async fn at_start_with_a_running_client_the_first_state_is_neutral_until_connected() {
    let mock = MockLcu::start(base_routes()).await;
    let harness = prepare_start(mock, true, timing(), "Lobby", |_| {}).await;

    let seen = harness.events.matching("app-state", &|_| true);
    let first = seen.first().expect("stan startowy");
    assert_eq!(first["clientConnected"], json!(false));
    assert_eq!(first["clientChecked"], json!(false));
    assert_eq!(first["view"], json!("now"));
    let connected = seen
        .iter()
        .position(|state| state["clientConnected"] == json!(true))
        .expect("stan połączenia");
    let before = &seen[..connected];
    assert_eq!(
        before
            .iter()
            .filter(|state| state["clientChecked"] == json!(false))
            .count(),
        1,
        "neutralny stan startowy: {before:?}"
    );
    assert!(
        before
            .iter()
            .all(|state| state["clientChecked"] == json!(false)),
        "stan przed połączeniem mówi o braku klienta: {before:?}"
    );
    assert_eq!(seen[connected]["clientChecked"], json!(true));
    harness.task.abort();
}

/// Start bez klienta to nieobecność jak każda inna: po `absent_after` `ClientAbsent` jest podawany
/// automatowi (w dzienniku zostaje wpis o nieobecności), a nie dopiero po pierwszym zniknięciu.
#[tokio::test]
async fn at_start_without_a_client_the_absence_settles_after_the_threshold() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let db = Arc::new(open_in_memory().unwrap());
    let events = Collector::default();
    let supervisor = Supervisor::new(db, Arc::new(events.clone())).with_timing(timing());
    let task = tokio::spawn(supervisor.run(Arc::new(|| None)));

    events.first("app-state", |_| true).await;
    wait_journal(&journal_dir, "client absent after_s=").await;
    task.abort();
}

/// Mecz-szkielet bez graczy do zasiewania bazy przed startem supervisora.
fn seeded_skeleton(game_id: i64, stats_fetched: bool) -> MatchRecord {
    MatchRecord {
        game_id,
        account_puuid: ME.into(),
        created_at_ms: 1000,
        duration_s: stats_fetched.then_some(1500),
        queue_id: 450,
        queue_name: "ARAM".into(),
        map_id: 12,
        owner_team: 100,
        owner_win: stats_fetched.then_some(true),
        game_version: stats_fetched.then(|| "16.24.1".into()),
        stats_fetched,
        players: Vec::new(),
    }
}

#[tokio::test]
async fn startup_cleanup_removes_unfinished_skeletons_without_notes() {
    // Sprzątanie na starcie: porzucony szkielet bez statystyk i bez notatki (syntetyczny wybór
    // ARAM z ujemnym identyfikatorem albo prawdziwy mecz z wyboru po wyjściu/crashu) znika,
    // a ukończony mecz i szkielet z notatką zostają.
    let mock = MockLcu::start(base_routes()).await;
    let harness = prepare_start(mock, true, timing(), "Lobby", |db| {
        let conn = db.lock().unwrap();
        upsert_skeleton(&conn, &seeded_skeleton(-42, false)).unwrap();
        upsert_skeleton(&conn, &seeded_skeleton(5, false)).unwrap();
        // Szkielet z notatką: mecz się odbył, notatka musi doczekać uzupełnienia statystyk.
        upsert_skeleton(&conn, &seeded_skeleton(9, false)).unwrap();
        conn.execute_batch(
            r#"INSERT INTO player (puuid, game_name, tag_line, first_seen_ms, last_seen_ms)
               VALUES ('p1', 'Gracz', 'EUNE', 1, 1);
               INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
               VALUES ('p1', 9, 'gra agresywnie', 1, 1);"#,
        )
        .unwrap();
        upsert_full(&conn, &seeded_skeleton(7, true)).unwrap();
    })
    .await;

    let conn = harness.db.lock().unwrap();
    assert!(
        !has_match(&conn, -42).unwrap(),
        "szkielet syntetyczny został"
    );
    assert!(
        !has_match(&conn, 5).unwrap(),
        "porzucony szkielet bez notatki został"
    );
    assert!(
        has_match(&conn, 9).unwrap(),
        "szkielet z notatką zniknął razem z porzuconymi"
    );
    assert!(has_match(&conn, 7).unwrap(), "ukończony mecz zniknął");
    assert!(get_match(&conn, 7).unwrap().unwrap().stats_fetched);
    drop(conn);
    harness.task.abort();
}

#[tokio::test]
async fn a_failed_startup_cleanup_is_journaled_with_its_cause() {
    // Błąd sprzątania na starcie (tu: wyzwalacz blokujący DELETE błędem SQL) nie może ginąć
    // po cichu — dziennik dostaje linię z przyczyną.
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mock = MockLcu::start(base_routes()).await;
    let harness = prepare_start(mock, true, timing(), "Lobby", |db| {
        let conn = db.lock().unwrap();
        upsert_skeleton(&conn, &seeded_skeleton(-42, false)).unwrap();
        conn.execute_batch(
            r#"CREATE TRIGGER block_cleanup BEFORE DELETE ON "match"
               BEGIN SELECT RAISE(ABORT, 'cleanup blocked'); END;"#,
        )
        .unwrap();
    })
    .await;

    let text = journal_text(&journal_dir);
    assert!(
        text.contains("startup cleanup failed kind=db"),
        "brak wpisu o nieudanym sprzątaniu:\n{text}"
    );
    assert!(
        has_match(&harness.db.lock().unwrap(), -42).unwrap(),
        "szkielet syntetyczny zniknął mimo błędu"
    );
    harness.task.abort();
}

/// Faza `Reconnect` to trwająca gra: klient łączący się ponownie nie kasuje szkieletu jak
/// unik, a powrót do `InProgress` zostaje przy tym samym meczu.
#[tokio::test]
async fn reconnect_keeps_the_game_on_screen_and_returns_with_in_progress() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("Reconnect").await;
    let state = harness
        .events
        .first("app-state", |state| state["phase"] == json!("Reconnect"))
        .await;
    assert_eq!(state["gameId"], json!(NEW_GAME));
    assert_eq!(state["inProgressGameId"], json!(NEW_GAME));
    assert!(saved(&harness.db, NEW_GAME).is_some());

    harness.mock.set_phase("InProgress").await;
    harness
        .events
        .first("app-state", |state| {
            state["phase"] == json!("InProgress") && state["gameId"] == json!(NEW_GAME)
        })
        .await;
    assert!(saved(&harness.db, NEW_GAME).is_some());
    assert_eq!(harness.events.count("game-found"), 1);
    harness.task.abort();
}

/// Odświeżenia wyboru postaci są ograniczone twardym licznikiem: sesja pozostająca w
/// `ChampSelect` nie jest czytana bez końca.
#[tokio::test]
async fn champ_select_refreshes_stop_at_the_cap() {
    let harness = start(true).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    let before = harness.mock.hit_count(SESSION_PATH);

    let (mut last, mut stable) = (0usize, 0usize);
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let seen = harness.mock.hit_count(SESSION_PATH) - before;
        if seen == last && seen > 0 {
            stable += 1;
            if stable >= 5 {
                break;
            }
        } else {
            stable = 0;
            last = seen;
        }
    }
    assert!(last >= 2, "brak odczytów wyboru postaci: {last}");
    assert!(
        last <= 32,
        "odczytów sesji w wyborze postaci ponad limit: {last}"
    );
    harness.task.abort();
}

/// Import ZIP: `RestoreBegin` czeka na zadania tła i wstrzymuje odczyty, a `DatabaseReplaced`
/// czyści widoki starej bazy (puste zdarzenia + świeży stan) i nie zostawia ekranu „Koniec gry”.
#[tokio::test]
async fn replacing_the_database_clears_old_views_and_releases_restore() {
    let harness = postgame_with(Duration::from_secs(3600), Vec::new(), Vec::new()).await;
    let now_nulls = harness
        .events
        .matching("now", &|view: &Value| view.is_null())
        .len();
    let postgame_nulls = harness
        .events
        .matching("postgame", &|view: &Value| view.is_null())
        .len();
    let lobby_nulls = harness
        .events
        .matching("lobby", &|view: &Value| view.is_null())
        .len();

    let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
    harness.input.send(Input::RestoreBegin(ack_tx)).unwrap();
    tokio::time::timeout(Duration::from_secs(2), ack_rx)
        .await
        .expect("ack RestoreBegin")
        .unwrap();
    let session_reads = harness.mock.hit_count(SESSION_PATH);
    tokio::time::sleep(timing().tick * 3).await;
    assert_eq!(
        harness.mock.hit_count(SESSION_PATH),
        session_reads,
        "odczyt sesji w trakcie przywracania"
    );

    let idle_states = harness
        .events
        .matching("app-state", &|state: &Value| {
            state["view"] == json!("now") && state["gameId"].is_null()
        })
        .len();
    harness.input.send(Input::DatabaseReplaced).unwrap();
    harness
        .events
        .wait("now", now_nulls, |view| view.is_null())
        .await;
    harness
        .events
        .wait("postgame", postgame_nulls, |view| view.is_null())
        .await;
    harness
        .events
        .wait("lobby", lobby_nulls, |view| view.is_null())
        .await;
    let state = harness
        .events
        .wait("app-state", idle_states, |state| {
            state["view"] == json!("now") && state["gameId"].is_null()
        })
        .await;
    assert!(state["gameId"].is_null());
    harness.task.abort();
}

/// `inProgressGameId` w stanie aplikacji jest ustawione tylko w trwającej fazie gry: po
/// zakończeniu meczu `gameId` nadal wskazuje ekran „Koniec gry”, a to pole jest puste.
#[tokio::test]
async fn app_state_names_the_in_progress_game_only_while_the_game_runs() {
    let harness = postgame_with(Duration::from_secs(3600), Vec::new(), Vec::new()).await;
    let postgame = harness
        .events
        .matching("app-state", &|state: &Value| {
            state["view"] == json!("postgame")
        })
        .pop()
        .expect("stan „Koniec gry”");
    assert_eq!(postgame["gameId"], json!(NEW_GAME));
    assert!(postgame["inProgressGameId"].is_null());
    harness.task.abort();
}

/// Zniknięcie procesu klienta ma własny powód wpisu o zakończeniu połączenia — także wtedy,
/// gdy gniazdo po prostu się skończyło albo żądanie nie przeszło.
#[tokio::test]
async fn a_client_that_disappears_is_journaled_as_process_missing() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let harness = start(true).await;
    *harness.creds.lock().unwrap() = None;
    harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == json!(false) && state["clientChecked"] == json!(true)
        })
        .await;

    wait_journal(&journal_dir, "client gone reason=process-missing").await;
    harness.task.abort();
}

/// Zegar bezczynności „Koniec gry” jest sprawdzany także wtedy, gdy klient zniknął i pętla
/// nie ma połączenia — ekran nie zostaje dłużej niż 30 s tylko dlatego, że klient się rozłączył.
#[tokio::test]
async fn the_postgame_screen_ends_on_idle_time_even_without_a_connection() {
    let mut timed = timing();
    timed.postgame_idle = Duration::from_millis(220);
    timed.absent_after = Duration::from_secs(60);
    let mock = MockLcu::start(base_routes()).await;
    let harness = prepare_start(mock, true, timed, "Lobby", |_| {}).await;
    reach_postgame(&harness).await;

    let gone = harness
        .events
        .matching("app-state", &|state: &Value| {
            state["clientConnected"] == json!(false)
        })
        .len();
    let idle_states = harness
        .events
        .matching("app-state", &|state: &Value| {
            state["view"] == json!("now") && state["gameId"].is_null()
        })
        .len();
    *harness.creds.lock().unwrap() = None;
    harness
        .events
        .wait("app-state", gone, |state| {
            state["clientConnected"] == json!(false)
        })
        .await;
    harness
        .events
        .wait("app-state", idle_states, |state| {
            state["view"] == json!("now") && state["gameId"].is_null()
        })
        .await;
    harness.task.abort();
}

/// „Usuń wszystkie dane” po zniknięciu klienta: zadanie statystyk jest już przerwane i
/// doczekane (bez awaits w `ClientGone` mogłoby dokończyć zapis po wipe).
#[tokio::test]
async fn deleting_all_data_after_the_client_left_keeps_the_database_empty() {
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    let mut timed = timing();
    timed.stats_delays = vec![Duration::from_millis(120); 10];
    let harness = prepare_start(mock, true, timed, "Lobby", |_| {}).await;
    reach_postgame(&harness).await;

    *harness.creds.lock().unwrap() = None;
    harness
        .events
        .first("app-state", |state| {
            state["clientConnected"] == json!(false) && state["clientChecked"] == json!(true)
        })
        .await;
    harness.input.send(Input::SetupReset).unwrap();
    harness
        .events
        .first("app-state", |state| state["view"] == json!("setup"))
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        get_match(&harness.db.lock().unwrap(), NEW_GAME)
            .unwrap()
            .is_none(),
        "dane wróciły do bazy po resecie po zniknięciu klienta"
    );
    harness.task.abort();
}

/// Odczyt sesji rozpoczęty przed „Usuń wszystkie dane”, który dojdzie po resecie, nie może
/// zapisać szkieletu z powrotem: w kolejce wejść reset wyprzedza wynik trwającego odczytu.
#[tokio::test]
async fn a_session_read_started_before_data_reset_is_dropped() {
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    let before = harness.mock.hit_count(SESSION_PATH);
    harness
        .mock
        .set_delayed(
            SESSION_PATH,
            new_game_session("ChampSelect"),
            Duration::from_millis(150),
        )
        .await;
    // Faza końca: po resecie wolne odczyty sesji są wstrzymane (jeden odczyt na zmianę fazy),
    // więc ewentualny szkielet może zapisać tylko wynik odczytu sprzed resetu.
    harness.mock.set_phase("EndOfGame").await;
    wait_hits(&harness, SESSION_PATH, before + 1).await;

    // Reset trafia do kolejki, zanim odczyt sesji zdąży zwrócić odpowiedź.
    harness.input.send(Input::SetupReset).unwrap();
    harness
        .events
        .first("app-state", |state| state["view"] == "setup")
        .await;
    tokio::time::sleep(Duration::from_millis(250)).await;

    assert!(
        get_match(&harness.db.lock().unwrap(), NEW_GAME)
            .unwrap()
            .is_none(),
        "odczyt sesji sprzed resetu zapisał szkielet po resecie"
    );
    harness.task.abort();
}

/// Spóźnione zdarzenie fazy (wysłane przed resetem albo tuż po nim) nie może uruchomić odczytu
/// sesji ani przywrócić szkieletu, dopóki użytkownik nie dokończy pierwszego uruchomienia.
#[tokio::test]
async fn a_phase_event_after_data_reset_does_not_restore_the_skeleton() {
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("GameStart"))
        .await;
    harness.input.send(Input::SetupReset).unwrap();
    harness
        .events
        .first("app-state", |state| state["view"] == "setup")
        .await;

    harness.mock.set_phase("GameStart").await;
    tokio::time::sleep(Duration::from_millis(250)).await;

    assert!(
        get_match(&harness.db.lock().unwrap(), NEW_GAME)
            .unwrap()
            .is_none(),
        "faza po resecie przywróciła szkielet do bazy"
    );
    harness.task.abort();
}

/// „Usuń wszystkie dane” w trakcie zbierania statystyk: zadanie w tle jest przerywane i nie
/// dopisuje meczu z powrotem do pustej bazy [recenzja pełna].
#[tokio::test]
async fn deleting_all_data_stops_the_stats_task_and_leaves_the_database_empty() {
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    let mut timing = timing();
    timing.stats_delays = vec![Duration::from_millis(120); 10];
    let harness = prepare_start(mock, true, timing, "Lobby", |_| {}).await;
    reach_postgame(&harness).await;

    harness.input.send(Input::SetupReset).unwrap();
    harness
        .events
        .first("app-state", |state| state["view"] == json!("setup"))
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Po resecie baza zostaje pusta: ani pełny mecz z przerwanego zadania, ani szkielet starej
    // sesji nie wracają [recenzja przedwydaniowa].
    let leftover = get_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap();
    assert!(
        leftover.is_none(),
        "dane wróciły do bazy po resecie: {leftover:?}"
    );
    harness.task.abort();
}

/// Faza powtórki/oglądania jest zapamiętana: po zejściu z „Końca gry” tło nie czyta sesji
/// w kółko (wcześniej faza zostawała `EndOfGame` i wolne odczyty szły dalej) [recenzja pełna].
#[tokio::test]
async fn a_replay_phase_stops_the_session_reads() {
    for phase in ["Replay", "Watching"] {
        let harness = postgame_with(Duration::from_secs(3600), Vec::new(), Vec::new()).await;
        harness.input.send(Input::PostgameIdle).unwrap();
        harness.events.first("app-state", left_postgame).await;
        harness.mock.set_phase(phase).await;
        harness
            .events
            .first("app-state", |state| state["phase"] == json!(phase))
            .await;
        tokio::time::sleep(timing().tick * 2).await;
        let reads = harness.mock.hit_count(SESSION_PATH);
        tokio::time::sleep(timing().tick * 20).await;
        assert_eq!(
            harness.mock.hit_count(SESSION_PATH),
            reads,
            "sesja czytana w fazie {phase}"
        );
        harness.task.abort();
    }
}

/// W-1: pierwsze otwarcie gniazda zdarzeń odrzucone przez klienta (HTTP odpowiada) nie skazuje
/// programu na stały polling — dziennik podaje przyczynę, a po powrocie gniazda supervisor sam
/// otwiera strumień w tle i wraca do zdarzeń bez zrywania połączenia.
#[tokio::test]
async fn a_refused_event_stream_is_retried_in_the_background() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mock = MockLcu::start(base_routes()).await;
    mock.set_websocket_refused(true);
    // Długie tyknięcie: po powrocie gniazda zdarzenie fazy ma dojść przed siatką pollu
    // (inaczej test sprawdzałby wyścig, a nie powrót do zdarzeń).
    let mut slow = timing();
    slow.tick = Duration::from_millis(1000);
    let harness = start_timing(mock, true, slow).await;
    let disconnected_before = harness
        .events
        .matching("app-state", &|state| {
            state["clientConnected"] == json!(false)
        })
        .len();

    let text = wait_journal(&journal_dir, "client connected stream=polling").await;
    assert!(
        text.contains("stream connect-failed kind="),
        "brak przyczyny nieudanego otwarcia gniazda:\n{text}"
    );

    harness.mock.set_websocket_refused(false);
    wait_journal(&journal_dir, "stream connected").await;

    // Po podłączeniu strumienia zmiana fazy idzie już zdarzeniem, a nie pollem. Faza unikalna
    // w testach, żeby dziennik innego równoległego testu nie podstawił wpisu.
    harness.mock.set_phase("CheckedIntoTournament").await;
    wait_journal(&journal_dir, "phase CheckedIntoTournament source=event").await;
    assert_eq!(
        harness
            .events
            .matching("app-state", &|state| {
                state["clientConnected"] == json!(false)
            })
            .len(),
        disconnected_before,
        "powrót strumienia nie może zerwać połączenia"
    );
    harness.task.abort();
}

/// W-6: wyczerpanie ponowień gniazda przy żywym HTTP nie jest końcem klienta — połączenie,
/// lobby i zadania zostają, faza jest odpytywana (zmiana łapana pollem), a strumień wraca w tle.
#[tokio::test]
async fn a_lost_event_stream_keeps_the_connection_and_returns_to_events() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mut routes = base_routes();
    routes.push((LOBBY_PATH.to_string(), common::lobby_body(&[1006])));
    let mock = MockLcu::start(routes).await;
    // Długie tyknięcie: po powrocie gniazda zdarzenie fazy ma dojść przed siatką pollu.
    let mut slow = timing();
    slow.tick = Duration::from_millis(1000);
    let harness = start_timing(mock, true, slow).await;
    wait_journal(&journal_dir, "client connected stream=events").await;
    // Lobby na ekranie z drugą osobą.
    harness
        .events
        .first("lobby", |lobby| {
            lobby["members"]
                .as_array()
                .is_some_and(|members| members.len() == 2)
        })
        .await;

    let disconnected_before = harness
        .events
        .matching("app-state", &|state| {
            state["clientConnected"] == json!(false)
        })
        .len();
    let null_lobbies_before = harness
        .events
        .matching("lobby", &|lobby| lobby.is_null())
        .len();

    // Klient żyje po HTTP (faza i lobby odpowiadają), ale gniazdo zdarzeń przestaje przyjmować
    // połączenia i zrywa to, które jest.
    harness.mock.set_websocket_refused(true);
    harness.mock.drop_sockets().await;
    wait_journal(&journal_dir, "stream ended").await;

    // Faza zmienia się bez zdarzenia: musi ją złapać odpytywanie.
    harness.mock.set_phase_quiet("Matchmaking").await;
    harness
        .events
        .first("app-state", |state| state["phase"] == json!("Matchmaking"))
        .await;

    // Połączenie trwa: bez stanu rozłączonego, lobby nie znika. Dziennik jest wspólny dla
    // równoległych testów, więc brak „client gone” sprawdzamy po zdarzeniach tego supervisora.
    assert_eq!(
        harness
            .events
            .matching("app-state", &|state| {
                state["clientConnected"] == json!(false)
            })
            .len(),
        disconnected_before,
        "stan „klient wyłączony” w trakcie awarii samego gniazda"
    );
    assert_eq!(
        harness
            .events
            .matching("lobby", &|lobby| lobby.is_null())
            .len(),
        null_lobbies_before,
        "lobby wyczyszczone w trakcie awarii samego gniazda"
    );

    // Gniazdo wraca: supervisor sam otwiera nowy strumień, a zmiana fazy idzie zdarzeniem.
    harness.mock.set_websocket_refused(false);
    wait_journal(&journal_dir, "stream connected").await;
    harness.mock.set_phase("CheckedIntoTournament").await;
    wait_journal(&journal_dir, "phase CheckedIntoTournament source=event").await;
    harness.task.abort();
}

/// Po powrocie gniazda zdarzeń supervisor od razu pyta klienta o fazę — bez zdarzenia
/// WebSocket i bez czekania na tyknięcie ani `phase_check` (w produkcji do 30 s). Tyknięcie
/// ustawiamy na minutę, więc jedynym sposobem, by nowa faza dotarła do interfejsu, jest odczyt
/// przy ponownym otwarciu strumienia w tle.
#[tokio::test]
async fn a_reconnected_event_stream_reads_the_phase_at_once() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mut slow = timing();
    slow.tick = Duration::from_secs(60);
    let harness = start_timing(MockLcu::start(base_routes()).await, true, slow).await;
    wait_journal(&journal_dir, "client connected stream=events").await;

    // Gniazdo znika wraz ze strumieniem: zostaje odpytywanie, ale następne tyknięcie dopiero
    // za minutę (a `phase_check` w testach to 3600 s).
    harness.mock.set_websocket_refused(true);
    harness.mock.drop_sockets().await;
    wait_journal(&journal_dir, "stream ended").await;

    // Faza zmienia się po cichu — bez zdarzenia w gnieździe (gniazda nie ma).
    harness.mock.set_phase_quiet("ChampSelect").await;
    let seen = || {
        harness
            .events
            .matching("app-state", &|state| state["phase"] == json!("ChampSelect"))
            .len()
    };
    let before = seen();

    // Gniazdo wraca: nowy strumień otwiera zadanie w tle, a supervisor od razu pyta o fazę.
    harness.mock.set_websocket_refused(false);
    wait_journal(&journal_dir, "stream connected").await;

    let deadline = Instant::now() + Duration::from_secs(3);
    while seen() == before {
        assert!(
            Instant::now() < deadline,
            "po powrocie gniazda faza nie została odczytana od razu (czeka na tyknięcie): {:?}",
            harness
                .events
                .timeline()
                .into_iter()
                .filter(|(name, _)| name == "app-state")
                .map(|(_, state)| state["phase"].clone())
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let text = journal_text(&journal_dir);
    assert!(
        text.contains("phase ChampSelect source=connect"),
        "brak wpisu o odczycie fazy po powrocie strumienia:\n{text}"
    );
    harness.task.abort();
}

/// W-3: powtórzone zdarzenie fazy (i `Update` sesji z tą samą fazą) w trakcie bramki
/// `session_reload` nie kasuje zaplanowanego odczytu sesji — drugi odczyt w wyborze postaci
/// przychodzi po przerwie, przed tyknięciem (stary kod resetował liczniki i gubił `pending`).
#[tokio::test]
async fn a_duplicate_phase_event_does_not_cancel_a_scheduled_session_read() {
    let mut timed = timing();
    timed.tick = Duration::from_millis(3000);
    timed.session_reload = Duration::from_millis(300);
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing(mock, true, timed).await;

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    // Duplikat fazy oraz `Update` sesji z tą samą fazą — jak przy zmianach wyboru postaci.
    harness
        .mock
        .send(r#"{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"ChampSelect"}"#)
        .await;
    harness
        .mock
        .send(r#"{"uri":"/lol-gameflow/v1/session","eventType":"Update","data":{"phase":"ChampSelect"}}"#)
        .await;

    wait_hits(&harness, SESSION_PATH, 2).await;
    let times = hit_times(&harness.mock, SESSION_PATH);
    let gap = times[1] - times[0];
    assert!(
        gap >= Duration::from_millis(180),
        "drugi odczyt przyszedł za wcześnie (duplikat zresetował bramkę): {gap:?}"
    );
    assert!(
        gap < Duration::from_millis(1500),
        "drugi odczyt czekał na tyknięcie zamiast na termin: {gap:?}"
    );
    harness.task.abort();
}

/// W-3: powtórzone zdarzenie `Phase("Lobby")` nie resetuje serii ponowień nieudanego odczytu
/// lobby — odczyty ustają po `LOBBY_RETRIES` mimo fali duplikatów fazy.
#[tokio::test]
async fn duplicate_lobby_phase_events_do_not_reset_the_lobby_retry_series() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, b"not json".to_vec()).await;
    let harness = start_timing_at(mock, true, common::retry_timing(), "Lobby").await;

    let sender = harness.mock.sender();
    let chatter = tokio::spawn(async move {
        let mut step = 0u32;
        loop {
            if step.is_multiple_of(2) {
                sender
                    .send(r#"{"uri":"/lol-chat/v1/me","eventType":"Update","data":{}}"#)
                    .await;
            } else {
                sender
                    .send(r#"{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"Lobby"}"#)
                    .await;
            }
            step += 1;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    let tick = common::retry_timing().tick;
    let reads = wait_hits_settle(&harness.mock, LOBBY_PATH, 0, tick * 3).await;
    chatter.abort();
    assert_eq!(
        reads,
        1 + usize::from(LOBBY_RETRIES),
        "duplikaty fazy przedłużyły serię ponowień lobby"
    );
    harness.task.abort();
}

/// W-4: przy `tick` znacznie dłuższym niż `session_reload` drugi odczyt sesji w wyborze
/// postaci wypada po `session_reload` (termin z `select!`), a nie dopiero na następnym tyknięciu.
#[tokio::test]
async fn the_session_reload_gate_reads_on_its_deadline_not_on_the_next_tick() {
    let mut timed = timing();
    timed.tick = Duration::from_millis(3000);
    timed.session_reload = Duration::from_millis(100);
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing(mock, true, timed).await;

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    wait_hits(&harness, SESSION_PATH, 2).await;
    let times = hit_times(&harness.mock, SESSION_PATH);
    let gap = times[1] - times[0];
    assert!(
        gap >= Duration::from_millis(50),
        "drugi odczyt przyszedł natychmiast: {gap:?}"
    );
    assert!(
        gap < Duration::from_millis(1500),
        "drugi odczyt czekał na tyknięcie, nie na bramkę: {gap:?}"
    );
    harness.task.abort();
}

/// W-4: zmiana fazy na grę czyta sesję od razu — `new_phase` zeruje bramkę `session_reload`,
/// więc odczyt po `GameStart` nie czeka na termin ani na następne tyknięcie.
#[tokio::test]
async fn a_phase_change_reads_the_session_at_once_without_waiting_for_the_gate() {
    let mut timed = timing();
    timed.tick = Duration::from_millis(600);
    timed.session_reload = Duration::from_millis(600);
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing(mock, true, timed).await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    let before = harness.mock.hit_count(SESSION_PATH);
    harness
        .mock
        .set(SESSION_PATH, new_game_session("GameStart"))
        .await;
    let started = Instant::now();
    harness.mock.set_phase("GameStart").await;
    wait_hits(&harness, SESSION_PATH, before + 1).await;
    let waited = started.elapsed();
    assert!(
        waited < Duration::from_millis(300),
        "odczyt sesji po zmianie fazy czekał na bramkę/tyknięcie: {waited:?}"
    );
    harness.task.abort();
}

/// W-8: zegar bezczynności „Koniec gry” ma własny termin w `select!` — ekran ustępuje „Teraz”
/// po `postgame_idle`, wyraźnie przed następnym tyknięciem (tu: 120 ms przy tyknięciu 1000 ms).
#[tokio::test]
async fn the_postgame_idle_clock_ends_on_its_deadline_before_the_next_tick() {
    let mut timed = timing();
    timed.tick = Duration::from_millis(1000);
    timed.postgame_idle = Duration::from_millis(120);
    let mock = MockLcu::start(base_routes()).await;
    let harness = prepare_start(mock, true, timed, "Lobby", |_| {}).await;

    // Pierwsze żądanie fazy jest przy połączeniu, drugie to pierwsze tyknięcie — od niego liczymy
    // następne tyknięcie za ~1000 ms.
    wait_hits(&harness, PHASE_PATH, 2).await;
    let tick_at = *hit_times(&harness.mock, PHASE_PATH)
        .last()
        .expect("chwila pierwszego tyknięcia");
    reach_postgame(&harness).await;
    let shown = Instant::now();
    harness.events.first("app-state", left_postgame).await;
    let left = Instant::now();
    let since_shown = left.duration_since(shown);
    let since_tick = left.duration_since(tick_at);
    assert!(
        since_shown < Duration::from_millis(500),
        "„Koniec gry” zniknął dopiero na tyknięciu: {since_shown:?}"
    );
    assert!(
        since_tick < Duration::from_millis(700),
        "przejście na „Teraz” czekało na następne tyknięcie: {since_tick:?}"
    );
    harness.task.abort();
}

/// W-13: spóźniona odpowiedź błędu odczytu sesji z `ChampSelect` nie uzbraja ponowień, gdy faza
/// wróciła do `Lobby` — po wejściu w `Lobby` liczba `GET /session` już nie rośnie.
#[tokio::test]
async fn a_late_session_error_from_champ_select_does_not_arm_reads_in_the_lobby() {
    let mut timed = timing();
    // Tyknięcie 500 ms mieści się w oknie obserwacji (1600 ms), żeby sprawdzić także ścieżkę
    // tyknięcia, a nie tylko timer `pending_at`; fazy zmieniają zdarzenia (albo poll, bez różnicy).
    timed.tick = Duration::from_millis(500);
    timed.session_reload = Duration::from_millis(200);
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing(mock, true, timed).await;
    // Stan Lobby z połączenia musi już być — od niego liczymy kolejne wejście do Lobby.
    harness
        .events
        .first("app-state", |state| state["phase"] == json!("Lobby"))
        .await;
    harness
        .mock
        .set_delayed(SESSION_PATH, b"not json", Duration::from_millis(120))
        .await;

    let lobby_states = harness
        .events
        .matching("app-state", &|state: &Value| {
            state["phase"] == json!("Lobby")
        })
        .len();
    let before = harness.mock.hit_count(SESSION_PATH);
    harness.mock.set_phase("ChampSelect").await;
    wait_hits(&harness, SESSION_PATH, before + 1).await;
    // W trakcie spóźnionego odczytu klient wraca do Lobby.
    harness.mock.set_phase("Lobby").await;
    harness
        .events
        .wait("app-state", lobby_states, |state| {
            state["phase"] == json!("Lobby")
        })
        .await;
    let in_lobby = harness.mock.hit_count(SESSION_PATH);
    tokio::time::sleep(Duration::from_millis(1600)).await;
    assert_eq!(
        harness.mock.hit_count(SESSION_PATH),
        in_lobby,
        "spóźniony błąd z ChampSelect uzbroił odczyty sesji w Lobby"
    );
    harness.task.abort();
}

/// W-12 (decyzja 2026-12-30, opcja A): przy cichym gnieździe siatka bezpieczeństwa §18 [D]
/// sprawdza fazę raz na tyknięcie, a sesja ze znanym składem nie jest czytana bez powodu.
/// Przy produkcyjnym `tick` = 5 s to najwyżej 12 żądań fazy na minutę — świadomy wyjątek od
/// §11 („mniej niż 100 żądań na grę”), opisany w specyfikacji.
#[tokio::test]
async fn a_quiet_socket_game_checks_phase_at_most_once_per_tick() {
    let mut routes = base_routes();
    routes.push((
        "/lol-game-queues/v1/queues".to_string(),
        fixture("queues.json"),
    ));
    let mock = MockLcu::start(routes).await;
    // Faza `None`: lobby nie jest odpytywane w tle.
    let harness = start_timing_at(mock, true, timing(), "None").await;

    // Ruch startowy (uzupełnianie braków i statyczne dane) poza pomiarem.
    let non_phase = || harness.mock.hit_total() - harness.mock.hit_count(PHASE_PATH);
    let mut settled = non_phase();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        tokio::time::sleep(Duration::from_millis(350)).await;
        let now = non_phase();
        if now == settled {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "ruch do klienta na starcie nie ustaje: {now}"
        );
        settled = now;
    }

    // Gra w toku ze znanym składem (postacie niezerowe): sesja nie jest czytana bez powodu.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    harness
        .events
        .first("app-state", |state| state["phase"] == json!("InProgress"))
        .await;
    tokio::time::sleep(timing().tick * 4).await;

    let ticks: u32 = 25;
    let phase_before = harness.mock.hit_count(PHASE_PATH);
    let total_before = harness.mock.hit_total();
    tokio::time::sleep(timing().tick * ticks).await;
    let checks = harness.mock.hit_count(PHASE_PATH) - phase_before;
    let others = (harness.mock.hit_total() - total_before) - checks;

    assert!(
        checks <= ticks as usize + 2,
        "więcej niż jedno sprawdzenie fazy na tyknięcie: {checks}"
    );
    assert_eq!(others, 0, "inne żądania w spokojnej grze: {others}");
    assert!(
        checks >= ticks as usize / 2,
        "siatka bezpieczeństwa nie sprawdza fazy: {checks}"
    );
    harness.task.abort();
}

/// W-7: faza podana zdarzeniem jest bieżąca dla sprawdzenia pollem — zgubione zdarzenie powrotu
/// do Lobby zostaje zauważone przy najbliższym sprawdzeniu w ciszy (stary `polled_phase` zostałby
/// na „Lobby” i automat tkwiłby w „ChampSelect”).
#[tokio::test]
async fn a_phase_changed_by_an_event_is_not_missed_by_the_next_poll() {
    // Tyknięcie dłuższe niż odczyt sesji: między zdarzeniem a cichym sprawdzeniem nie wypada
    // żaden tick, więc tylko porównanie z automatem zauważa powrót do Lobby.
    let mut slow_tick = timing();
    slow_tick.tick = Duration::from_millis(200);
    let harness = start_timing(MockLcu::start(base_routes()).await, true, slow_tick).await;

    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("app-state", |state| state["phase"] == json!("ChampSelect"))
        .await;

    let lobby_states_before = harness
        .events
        .matching("app-state", &|state| state["phase"] == json!("Lobby"))
        .len();
    // Klient wraca do Lobby, ale zdarzenie ginie: odpowiedź o fazę mówi już „Lobby”.
    harness.mock.set_phase_quiet("Lobby").await;
    harness
        .events
        .wait("app-state", lobby_states_before, |state| {
            state["phase"] == json!("Lobby")
        })
        .await;
    harness.task.abort();
}
