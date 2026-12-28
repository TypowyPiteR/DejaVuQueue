//! Supervisor — pętla pracy aplikacji — na serwerze udającym klienta League i bazie w pamięci.

#[path = "mock_lcu.rs"]
mod mock_lcu;

// Testy ekranu lobby — w osobnym pliku, z dostępem do pomocników tego pliku.
#[path = "supervisor/lobby.rs"]
mod lobby;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dejavu_queue_lib::db::matches::{get_match, has_match, upsert_full, upsert_skeleton};
use dejavu_queue_lib::db::{Db, open_in_memory};
use dejavu_queue_lib::flow::state::Input;
use dejavu_queue_lib::flow::supervisor::{
    ACCOUNT_RETRIES, Emitter, InputSender, LOBBY_RETRIES, SESSION_RETRIES, Supervisor, Timing,
};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::ws::ReconnectPolicy;
use dejavu_queue_lib::model::MatchRecord;
use mock_lcu::MockLcu;
use serde_json::{Value, json};

const PHASE_PATH: &str = "/lol-gameflow/v1/gameflow-phase";
const SESSION_PATH: &str = "/lol-gameflow/v1/session";
const ME_PATH: &str = "/lol-summoner/v1/current-summoner";
const FULL_MATCH_PATH: &str = "/lol-match-history/v1/games/2";

/// Właściciel w próbkach testowych.
const ME: &str = "fixture-puuid-4";
/// Mecz z próbek — dla aplikacji „stary”.
const OLD_GAME: i64 = 3_000_000_006;
const NEW_GAME: i64 = 2;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name),
    )
    .expect(name)
}

/// Sesja nowego meczu (nr 2) w danej fazie — te same drużyny co w próbce.
fn new_game_session(phase: &str) -> Vec<u8> {
    let mut session: Value = serde_json::from_slice(&fixture("session.json")).unwrap();
    session["phase"] = json!(phase);
    session["gameData"]["gameId"] = json!(NEW_GAME);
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

#[derive(Clone, Default)]
struct Collector(Arc<Mutex<Vec<(String, String)>>>);

impl Emitter for Collector {
    fn emit(&self, event: &'static str, payload: &str) {
        self.0
            .lock()
            .unwrap()
            .push((event.to_string(), payload.to_string()));
    }
}

impl Collector {
    fn count(&self, event: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == event)
            .count()
    }

    /// Zdarzenia `event` spełniające warunek, w kolejności nadejścia.
    fn matching(&self, event: &str, ok: &dyn Fn(&Value) -> bool) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == event)
            .map(|(_, payload)| serde_json::from_str::<Value>(payload).unwrap_or(Value::Null))
            .filter(|value| ok(value))
            .collect()
    }

    /// Czeka (w czasie rzeczywistym) na `from + 1`-sze pasujące zdarzenie `event`.
    async fn wait(&self, event: &str, from: usize, ok: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(value) = self.matching(event, &ok).into_iter().nth(from) {
                return value;
            }
            let seen = self
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>();
            assert!(
                Instant::now() < deadline,
                "brak zdarzenia „{event}” w 8 s; zebrane: {seen:?}"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn first(&self, event: &str, ok: impl Fn(&Value) -> bool) -> Value {
        self.wait(event, 0, ok).await
    }
}

struct Harness {
    mock: MockLcu,
    creds: Arc<Mutex<Option<Credentials>>>,
    events: Collector,
    db: Arc<Db>,
    /// Ustawienie „Wzbudź aplikację po wykryciu gry” — domyślnie wyłączone.
    wake: Arc<AtomicBool>,
    /// Kanał wejść automatu — jak przyciski paska okna.
    input: InputSender,
    task: tokio::task::JoinHandle<()>,
}

fn timing() -> Timing {
    Timing {
        tick: Duration::from_millis(40),
        session_reload: Duration::from_millis(10),
        stats_delays: vec![Duration::from_millis(30); 40],
        account_wait: Duration::from_millis(10),
        name_pause: Duration::ZERO,
        reconnect: ReconnectPolicy {
            initial: Duration::from_millis(5),
            max: Duration::from_millis(20),
            max_failures: 2,
        },
        // Okresowe sprawdzanie fazy przy ruchliwym gnieździe: w testach nigdy (sprawdza go
        // osobny test z krótkim odstępem).
        phase_check: Duration::from_secs(3600),
        // Klienta nie ma od 80 ms (dwa tyknięcia) — ekrany gry ustępują ekranowi stanu; test krótkiej
        // przerwy podaje sobie próg 2 s, żeby nie zależał od tempa runnera.
        absent_after: Duration::from_millis(80),
        // „Koniec gry” nie znika z bezczynności, chyba że test sam poda czas (trzy testy pkt 8).
        postgame_idle: Duration::from_secs(3600),
    }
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
    mock.set_phase_quiet(phase).await;
    let creds = Arc::new(Mutex::new(Some(Credentials {
        port: mock.port,
        token: mock.token.clone(),
    })));
    let db = Arc::new(open_in_memory().unwrap());
    prepare(&db);
    let events = Collector::default();
    let wake = Arc::new(AtomicBool::new(false));
    let supervisor = Supervisor::new(db.clone(), Arc::new(events.clone()))
        .with_timing(timing)
        .with_websocket(websocket)
        .with_wake_on_game(wake.clone());
    let source = creds.clone();
    let input = supervisor.input();
    let task = tokio::spawn(supervisor.run(Arc::new(move || source.lock().unwrap().clone())));

    let harness = Harness {
        mock,
        creds,
        events,
        db,
        wake,
        input,
        task,
    };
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
    let events = Collector::default();
    let wake = Arc::new(AtomicBool::new(false));
    let supervisor = Supervisor::new(db.clone(), Arc::new(events.clone()))
        .with_timing(timing())
        .with_websocket(true)
        .with_wake_on_game(wake.clone());
    let source = creds.clone();
    let input = supervisor.input();
    let task = tokio::spawn(supervisor.run(Arc::new(move || source.lock().unwrap().clone())));

    Harness {
        mock,
        creds,
        events,
        db,
        wake,
        input,
        task,
    }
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

/// Czeka (w czasie rzeczywistym), aż mecz `game_id` w bazie spełni warunek.
async fn wait_saved(db: &Db, game_id: i64, ok: impl Fn(&MatchRecord) -> bool) -> MatchRecord {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let found = db
            .lock()
            .ok()
            .and_then(|conn| get_match(&conn, game_id).ok().flatten())
            .filter(|record| ok(record));
        if let Some(record) = found {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "mecze {game_id} nie zapisany w 8 s"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn saved(db: &Db, game_id: i64) -> Option<MatchRecord> {
    db.lock()
        .ok()
        .and_then(|conn| get_match(&conn, game_id).ok().flatten())
}

/// Czeka (w czasie rzeczywistym), aż klient-atrapa dostanie co najmniej `count` żądań od `prefix`.
async fn wait_hits(harness: &Harness, prefix: &str, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while harness.mock.hit_count(prefix) < count {
        assert!(
            Instant::now() < deadline,
            "za mało żądań „{prefix}” w 8 s: {}",
            harness.mock.hit_count(prefix)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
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
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut asked = 0;
    loop {
        tokio::time::sleep(timing().account_wait * 4).await;
        let now = harness.mock.hit_count(ME_PATH);
        if now > 0 && now == asked {
            break;
        }
        asked = now;
        assert!(
            Instant::now() < deadline,
            "pytania o konto nie ustają: {now}"
        );
    }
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
    let mock = MockLcu::start(routes).await;
    mock.set_phase("Lobby").await;
    let creds = Arc::new(Mutex::new(Some(Credentials {
        port: mock.port,
        token: mock.token.clone(),
    })));
    let db = Arc::new(open_in_memory().unwrap());
    let events = Collector::default();
    let wake = Arc::new(AtomicBool::new(false));
    // Długie przerwy między pytaniami o konto: stare zadanie na pewno śpi, gdy klient znika.
    let timing = Timing {
        account_wait: Duration::from_millis(300),
        ..timing()
    };
    let supervisor = Supervisor::new(db, Arc::new(events.clone()))
        .with_timing(timing)
        .with_websocket(true)
        .with_wake_on_game(wake);
    let source = creds.clone();
    let task = tokio::spawn(supervisor.run(Arc::new(move || source.lock().unwrap().clone())));
    events
        .first("app-state", |state| state["clientConnected"] == json!(true))
        .await;

    // Program czeka na konto (pyta ponownie)…
    let deadline = Instant::now() + Duration::from_secs(8);
    while mock.hit_count(ME_PATH) < 2 {
        assert!(Instant::now() < deadline, "brak pytań o konto");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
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
    let deadline = Instant::now() + Duration::from_secs(8);
    while restarted.hit_count(INDEX) < 1 {
        assert!(
            Instant::now() < deadline,
            "nowy klient nie został zapytany o historię: {}",
            restarted.hit_count(INDEX)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // …a po starym połączeniu nie zostaje zgłoszony błąd.
    assert!(
        events
            .matching("app-state", &|state: &Value| !state["problem"].is_null())
            .is_empty(),
        "zgłoszony problem: {:?}",
        events
            .matching("app-state", &|state: &Value| !state["problem"].is_null())
            .first()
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

    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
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
    assert!(last <= 31, "odczytów sesji ponad limit: {last}");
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
    let timeline = || {
        events
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(name, payload)| {
                (
                    name.clone(),
                    serde_json::from_str::<Value>(payload).unwrap_or(Value::Null),
                )
            })
            .collect::<Vec<_>>()
    };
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
    // nazwa kolejki to krótka nazwa trybu, użytkownik jest pierwszy.
    let lobby = events
        .first("lobby", |lobby| {
            lobby["members"]
                .as_array()
                .is_some_and(|members| members.len() == 3)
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

    // Wybór postaci: karty dziewięciu graczy z nazwami.
    let now = events
        .first("now", |now| {
            now["gameId"] != dodged
                && now["allies"]
                    .as_array()
                    .is_some_and(|allies| allies.len() == 4)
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
    dejavu_queue_lib::journal::settle();
    let text =
        std::fs::read_to_string(journal_dir.path().join(dejavu_queue_lib::journal::LOG_FILE))
            .expect("plik dziennika");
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
    task.abort();
}

/// Dziennik jest jeden na proces testów, a `journal::start` przestawia jego katalog: testy, które
/// czytają plik dziennika, idą jedna po drugiej — inaczej jedna przestawiłaby katalog drugiej
/// w trakcie czytania.
static JOURNAL_TURN: AtomicBool = AtomicBool::new(false);

/// Kolej testów czytających dziennik; zwolniona z końcem testu (także paniką).
struct JournalTurn;

impl JournalTurn {
    fn take() -> Self {
        let deadline = Instant::now() + Duration::from_secs(120);
        while JOURNAL_TURN
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            assert!(
                Instant::now() < deadline,
                "poprzedni test czytający dziennik nie kończy się"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        Self
    }
}

impl Drop for JournalTurn {
    fn drop(&mut self) {
        JOURNAL_TURN.store(false, Ordering::Release);
    }
}

/// Katalog dziennika na czas testu, który go sprawdza.
fn journal_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    dejavu_queue_lib::journal::start(dir.path());
    dir
}

/// Treść dziennika po zapisaniu dotychczasowych wpisów.
fn journal_text(dir: &tempfile::TempDir) -> String {
    dejavu_queue_lib::journal::settle();
    std::fs::read_to_string(dir.path().join(dejavu_queue_lib::journal::LOG_FILE))
        .expect("plik dziennika")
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

    // Klient odpowiada kompletnie: mecz zostaje przyjęty.
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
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
    let harness = start_timing_at(mock, true, timing(), "EndOfGame").await;

    // Szybkie próby: pierwsza i tyle ponowień, ile wynosi limit.
    let quick = usize::from(SESSION_RETRIES) + 1;
    wait_hits(&harness, SESSION_PATH, quick).await;
    let account_asks = harness.mock.hit_count(ME_PATH);

    // Potem wolne tempo: w czterdziestu tyknięciach najwyżej nieco ponad połowa odczytów, nie
    // co tyknięcie. Okno jest długie, żeby pomiar nie zależał od tempa runnera.
    tokio::time::sleep(timing().tick * 40).await;
    let slow = harness.mock.hit_count(SESSION_PATH) - quick;
    assert!(
        slow <= 26,
        "bez konta sesja jest czytana co tyknięcie: {slow}"
    );
    let asked = harness.mock.hit_count(ME_PATH) - account_asks;
    assert!(
        asked <= 26,
        "bez identyfikatora program pyta o konto co tyknięcie: {asked}"
    );
    assert_eq!(harness.events.count("postgame"), 0);

    // Klient odpowiada kompletnie: następny wolny odczyt przyjmuje mecz.
    harness
        .mock
        .set(ME_PATH, fixture("current-summoner.json"))
        .await;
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
    assert!(
        slow <= 26,
        "przy pustym składzie sesja jest czytana co tyknięcie: {slow}"
    );
    assert_eq!(harness.events.count("postgame"), 0);
    assert!(!has_match(&harness.db.lock().unwrap(), NEW_GAME).unwrap());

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
    let harness = start_timing_at(mock, true, timing(), "EndOfGame").await;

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
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let text = journal_text(&journal_dir);
        if text.contains("client absent after_s=") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "brak wpisu o nieobecności klienta na starcie:\n{text}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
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
async fn startup_cleanup_removes_only_unfinished_synthetic_skeletons() {
    // Sprzątanie na starcie: szkielet syntetycznego wyboru ARAM (ujemny identyfikator, bez
    // statystyk) znika, a prawdziwy nieukończony szkielet i ukończony mecz zostają.
    let mock = MockLcu::start(base_routes()).await;
    let harness = prepare_start(mock, true, timing(), "Lobby", |db| {
        let conn = db.lock().unwrap();
        upsert_skeleton(&conn, &seeded_skeleton(-42, false)).unwrap();
        upsert_skeleton(&conn, &seeded_skeleton(5, false)).unwrap();
        upsert_full(&conn, &seeded_skeleton(7, true)).unwrap();
    })
    .await;

    let conn = harness.db.lock().unwrap();
    assert!(
        !has_match(&conn, -42).unwrap(),
        "szkielet syntetyczny został"
    );
    assert!(has_match(&conn, 5).unwrap(), "prawdziwy szkielet zniknął");
    assert!(!get_match(&conn, 5).unwrap().unwrap().stats_fetched);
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

/// Ścieżka sesji wyboru postaci u klienta.
const CHAMP_SELECT_PATH: &str = "/lol-champ-select/v1/session";

/// Identyfikator przywoływacza właściciela w próbkach (`current-summoner.json`).
const ME_SUMMONER_ID: i64 = 1005;

/// Odpowiedzi klienta, które potrzebuje wybór postaci ARAM: konto i nazwy graczy. Bez sesji
/// gameflow — ta trasa zostaje nieustawiona, więc klient odpowiada 404.
fn aram_routes() -> Vec<(String, Vec<u8>)> {
    let mut routes = name_routes();
    routes.push((ME_PATH.to_string(), fixture("current-summoner.json")));
    routes
}

/// Sesja wyboru postaci ARAM 5 na 5 w kształcie klienta: komórki 0–4 po obu stronach (te same
/// numery w obu drużynach), lokalny gracz w komórce 3 sojuszników z postacią `my_pick`, pozostali
/// sojusznicy z postaciami `ally_picks` (komórki 0, 1, 2, 4), przeciwnicy bez postaci. Puuidy są
/// zaciemnione i różne od konta, identyfikatory przywoływaczy — różne (1006–1009 i 1011–1015
/// mają trasy z nazwami w `name_routes`).
fn aram_champ_select(my_pick: i64, ally_picks: [i64; 4]) -> Vec<u8> {
    // (komórka, identyfikator przywoływacza, postać)
    let mine = [
        (0, 1006, ally_picks[0]),
        (1, 1007, ally_picks[1]),
        (2, 1008, ally_picks[2]),
        (3, ME_SUMMONER_ID, my_pick),
        (4, 1009, ally_picks[3]),
    ];
    let player = |mine: bool, (cell, summoner_id, champion_id): (i64, i64, i64)| {
        json!({
            "cellId": cell,
            "summonerId": summoner_id,
            "championId": champion_id,
            "puuid": format!("obf-{}-{cell}", if mine { "my" } else { "their" }),
        })
    };
    let theirs = (0..5)
        .map(|cell| player(false, (cell, 1011 + cell, 0)))
        .collect::<Vec<_>>();
    serde_json::to_vec(&json!({
        "localPlayerCellId": 3,
        "myTeam": mine.map(|entry| player(true, entry)),
        "theirTeam": theirs,
    }))
    .unwrap()
}

/// Karty „Teraz” wyboru ARAM: mecz o syntetycznym (ujemnym) identyfikatorze.
fn shows_synthetic_pick(now: &Value) -> bool {
    now["gameId"].as_i64().is_some_and(|id| id < 0)
}

/// Konto odczytane chwilowo nieudanie przy wyborze ARAM: skład nie jest złożony z pustym puuid
/// lokalnego gracza (karta „Ja” nie mignie postacią 0), tylko odczyt powtarza się po koncie.
#[tokio::test]
async fn an_aram_pick_waits_for_the_account_before_composing_the_team() {
    const INDEX: &str = "/lol-match-history/v1/products/lol/current-summoner/matches";
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    mock.set_phase("Lobby").await;
    let harness = start_on(mock, true).await;
    // Uzupełnianie braków na starcie pyta o konto i historię — poczekaj, aż skończy pytać o konto.
    wait_hits(&harness, INDEX, 1).await;

    // Pierwsze pytanie o konto w wyborze kończy się 404, następne już odpowiada.
    harness.mock.remove(ME_PATH).await;
    let remaining = Arc::new(AtomicUsize::new(0));
    let body = fixture("current-summoner.json");
    harness
        .mock
        .respond_with(ME_PATH, move |_| {
            if remaining.fetch_add(1, Ordering::SeqCst) == 0 {
                None
            } else {
                Some(body.clone())
            }
        })
        .await;
    harness.mock.set_phase("ChampSelect").await;

    let now = harness.events.first("now", shows_synthetic_pick).await;
    assert_eq!(now["me"]["puuid"], json!(ME));
    assert_eq!(now["me"]["championId"], json!(42));
    assert_eq!(
        champions(&now, "allies"),
        [91, 17, 23, 51],
        "skład wyboru: {now}"
    );
    let text = journal_text(&journal_dir);
    assert!(
        text.contains("session retry reason=account"),
        "brak w dzienniku: session retry reason=account\n{text}"
    );
    harness.task.abort();
}

/// Pytania o nazwy graczy idą z przerwą — nie jednym ciągiem; liczba pytań nie przekracza
/// liczby pozostałych członków sesji.
#[tokio::test]
async fn session_name_lookups_are_spaced_and_bounded() {
    let times = Arc::new(Mutex::new(Vec::<Instant>::new()));
    let mut routes = aram_routes();
    routes.retain(|(path, _)| !path.starts_with("/lol-summoner/v1/summoners/"));
    let mock = MockLcu::start(routes).await;
    for (path, body) in name_routes() {
        let times = Arc::clone(&times);
        mock.respond_with(&path, move |_| {
            times.lock().unwrap().push(Instant::now());
            Some(body.clone())
        })
        .await;
    }
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let mut spaced = timing();
    spaced.name_pause = Duration::from_millis(30);
    let harness = start_timing_at(mock, true, spaced, "ChampSelect").await;
    harness.events.first("now", shows_synthetic_pick).await;

    let times = times.lock().unwrap().clone();
    assert_eq!(times.len(), 9, "pytania o nazwy pozostałych graczy");
    for pair in times.windows(2) {
        let gap = pair[1] - pair[0];
        assert!(
            gap >= Duration::from_millis(24),
            "przerwa {gap:?} za krótka"
        );
    }
    assert!(
        harness.mock.hit_count("/lol-summoner/v1/summoners/") <= 9,
        "pytania o nazwy ponad skład"
    );
    harness.task.abort();
}

/// Postacie kart „Teraz” po danej stronie, w kolejności.
fn champions(now: &Value, side: &str) -> Vec<i64> {
    now[side]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|player| player["championId"].as_i64().expect("championId"))
        .collect()
}

#[tokio::test]
async fn an_aram_pick_shows_the_team_from_the_champ_select_session() {
    // Zgłoszenie 19: w ARAMie sesja gameflow nie istnieje (404); skład bierze z sesji wyboru
    // postaci — sojusznicy z postaciami przydzielonymi od razu, przeciwnicy bez (do startu
    // meczu); szkielet syntetyczny (ujemny identyfikator) znika przy realnym meczu.
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

    let now = harness.events.first("now", shows_synthetic_pick).await;
    assert_eq!(now["me"]["championId"], json!(42));
    assert_eq!(now["me"]["puuid"], json!(ME));
    assert_eq!(champions(&now, "allies"), [91, 17, 23, 51]);
    assert_eq!(champions(&now, "enemies"), [0; 5]);
    // Szkielet syntetyczny (identyfikator ujemny): zapisany jako nieukończony — karty czytane
    // z bazy; znika przy realnym meczu albo uniku.
    let synthetic = now["gameId"].as_i64().expect("id syntetyczny");
    assert!(synthetic < 0);
    let row = get_match(&harness.db.lock().unwrap(), synthetic)
        .unwrap()
        .expect("szkielet syntetyczny");
    assert!(!row.stats_fetched);
    assert_eq!(row.players.len(), 10);
    // Prawdziwy mecz po wyborze: sesja gameflow z prawdziwym identyfikatorem zastępuje
    // syntetyczną i jej szkielet znika.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("GameStart"))
        .await;
    harness.mock.set_phase("GameStart").await;
    harness
        .events
        .first("now", |now| {
            now["gameId"].as_i64() == Some(NEW_GAME) && !now["enemies"].is_null()
        })
        .await;
    assert!(!has_match(&harness.db.lock().unwrap(), synthetic).unwrap());
    // Sygnał „znaleziono grę” tylko raz: wybór ARAM i jego prawdziwy mecz to jedna gra.
    assert_eq!(harness.events.count("game-found"), 1);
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

    // Odczyt z żywego klienta może znów zapisać szkielet trwającej gry, ale pełny mecz ze
    // statystykami z przerwanego zadania nie może wrócić [recenzja pełna].
    assert!(
        get_match(&harness.db.lock().unwrap(), NEW_GAME)
            .unwrap()
            .is_none_or(|record| !record.stats_fetched),
        "zadanie statystyk dopisało pełny mecz po resecie danych"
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

/// Brak `localPlayerCellId` w odpowiedzi klienta (null) nie wskazuje sojusznika z komórki 0:
/// lokalny gracz jest szukany po identyfikatorze przywoływacza konta [recenzja 0.2.0..0.2.3].
#[tokio::test]
async fn an_aram_pick_without_a_local_cell_finds_the_local_player_by_summoner_id() {
    let mock = MockLcu::start(aram_routes()).await;
    let mut select: Value =
        serde_json::from_slice(&aram_champ_select(42, [91, 17, 23, 51])).unwrap();
    select["localPlayerCellId"] = Value::Null;
    mock.set(CHAMP_SELECT_PATH, serde_json::to_vec(&select).unwrap())
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

    let now = harness.events.first("now", shows_synthetic_pick).await;
    assert_eq!(now["me"]["puuid"], json!(ME));
    assert_eq!(now["me"]["championId"], json!(42));
    assert_eq!(champions(&now, "allies"), [91, 17, 23, 51]);
    assert!(
        now["allies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|player| player["puuid"] != json!(ME)),
        "konto trafiło na obcego sojusznika: {now}"
    );
    harness.task.abort();
}

/// Sesja wyboru bez żadnej wskazówki lokalnego gracza nie składa kart: zamiast sześciu kart
/// z „Ty” bez postaci (albo konta na obcym graczu) odczyt jest ponawiany [recenzja 0.2.0..0.2.3].
#[tokio::test]
async fn an_aram_pick_without_a_recognizable_local_player_shows_no_cards() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mock = MockLcu::start(aram_routes()).await;
    let mut select: Value =
        serde_json::from_slice(&aram_champ_select(42, [91, 17, 23, 51])).unwrap();
    select["localPlayerCellId"] = Value::Null;
    // Konto (1005) nie występuje w `myTeam`: ani komórka, ani identyfikator go nie wskaże.
    for player in select["myTeam"].as_array_mut().unwrap() {
        if player["summonerId"] == json!(ME_SUMMONER_ID) {
            player["summonerId"] = json!(1099);
        }
    }
    mock.set(CHAMP_SELECT_PATH, serde_json::to_vec(&select).unwrap())
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

    tokio::time::sleep(timing().tick * 4).await;

    assert!(
        harness
            .events
            .matching("now", &shows_synthetic_pick)
            .is_empty(),
        "karty mimo nierozpoznanego lokalnego gracza"
    );
    assert!(
        harness
            .events
            .matching("app-state", &|state: &Value| state["gameId"]
                .as_i64()
                .is_some_and(|id| id < 0))
            .is_empty()
    );
    let text = journal_text(&journal_dir);
    assert!(
        text.contains("champ-select rejected local=none"),
        "brak wpisu o odrzuceniu: {text}"
    );
    assert!(
        text.contains("session retry reason=champ-select-no-local"),
        "brak wpisu o ponowieniu: {text}"
    );
    harness.task.abort();
}

/// Syntetyczny wybór ARAM, który dotarł do fazy końca bez prawdziwej sesji, nie pokazuje
/// „Koniec gry” ani nie pyta o statystyki ujemnego id — szkielet znika [recenzja 0.2.0..0.2.3].
#[tokio::test]
async fn a_synthetic_aram_pick_that_reaches_the_end_of_game_leaves_no_postgame() {
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    let now = harness.events.first("now", shows_synthetic_pick).await;
    let synthetic = now["gameId"].as_i64().expect("id syntetyczny");

    harness.mock.set_phase("GameStart").await;
    tokio::time::sleep(timing().tick * 2).await;
    harness.mock.set_phase("EndOfGame").await;

    let state = harness
        .events
        .first("app-state", |state| state["phase"] == json!("EndOfGame"))
        .await;
    assert_eq!(state["view"], json!("now"));
    assert!(state["gameId"].is_null());
    tokio::time::sleep(timing().tick * 3).await;
    assert!(
        harness
            .events
            .matching("app-state", &|state: &Value| state["view"] == "postgame")
            .is_empty(),
        "„Koniec gry” dla syntetycznego wyboru"
    );
    assert_eq!(harness.events.count("postgame"), 0);
    assert!(!has_match(&harness.db.lock().unwrap(), synthetic).unwrap());
    assert_eq!(
        harness.mock.hit_count("/lol-match-history/v1/games/"),
        0,
        "pytania o pełny mecz ujemnego id"
    );
    harness.task.abort();
}

#[tokio::test]
async fn an_aram_dodge_then_repick_gets_a_fresh_synthetic_game() {
    // Zgłoszenie 19 / recenzja: unik w wyborze ARAM i ponowny wybór — kolejny wybór pokazuje
    // drużynę ze świeżym identyfikatorem, nie wpaść w gałąź „ten sam mecz” z pustymi efektami.
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

    let first = harness.events.first("now", shows_synthetic_pick).await;
    let first_id = first["gameId"].as_i64().expect("id syntetyczny");
    assert!(first_id < 0);

    // Unik: klient wraca do lobby (sesja gameflow dalej nie istnieje — trasa nieustawiona).
    harness.mock.set_phase("Lobby").await;
    // Kolejny wybór: ta sama sesja wyboru postaci.
    harness.mock.set_phase("ChampSelect").await;

    let repick = harness
        .events
        .first("now", |now| {
            shows_synthetic_pick(now) && now["gameId"].as_i64() != Some(first_id)
        })
        .await;
    let repick_id = repick["gameId"].as_i64().expect("id ponownego wyboru");
    assert!(
        repick_id < 0 && repick_id != first_id,
        "świeży identyfikator"
    );
    assert_eq!(champions(&repick, "enemies"), [0; 5]);
    // Szkielet po uniku usunięty; nowy istnieje jako nieukończony.
    assert!(!has_match(&harness.db.lock().unwrap(), first_id).unwrap());
    let row = get_match(&harness.db.lock().unwrap(), repick_id)
        .unwrap()
        .expect("szkielet ponownego wyboru");
    assert!(!row.stats_fetched);
    harness.task.abort();
}

#[tokio::test]
async fn an_aram_pick_that_never_reaches_a_real_game_leaves_no_cards() {
    // Wybór ARAM, w którym przyszła faza GameStart bez sesji gameflow (realna gra nigdy nie
    // przyszła), a potem powrót do spoczynku: szkielet syntetyczny znika, a kolejny wybór
    // dostaje świeży identyfikator i własny skład bez scalania z poprzednim.
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    let first = harness.events.first("now", shows_synthetic_pick).await;
    let first_id = first["gameId"].as_i64().expect("id syntetyczny");
    assert!(first_id < 0);

    harness.mock.set_phase("GameStart").await;
    tokio::time::sleep(timing().tick * 5).await;
    harness.mock.set_phase("Lobby").await;
    let state = harness
        .events
        .first("app-state", |state| state["phase"] == json!("Lobby"))
        .await;
    assert_eq!(
        state["gameId"],
        json!(null),
        "mecz syntetyczny nadal bieżący"
    );
    assert!(
        !has_match(&harness.db.lock().unwrap(), first_id).unwrap(),
        "szkielet syntetyczny został po powrocie do spoczynku"
    );
    let synthetic_nows = harness
        .events
        .matching("now", &|now| shows_synthetic_pick(now))
        .len();
    tokio::time::sleep(timing().tick * 3).await;
    assert_eq!(
        harness
            .events
            .matching("now", &|now| shows_synthetic_pick(now))
            .len(),
        synthetic_nows,
        "po fazie Lobby przyszedł „now” z identyfikatorem syntetycznym"
    );

    // Kolejny wybór: ta sama sesja wyboru z innymi puuidami graczy (inny skład).
    let mut next: Value = serde_json::from_slice(&aram_champ_select(42, [64, 17, 23, 51])).unwrap();
    for side in ["myTeam", "theirTeam"] {
        for player in next[side].as_array_mut().unwrap() {
            let puuid = player["puuid"].as_str().unwrap().to_string();
            player["puuid"] = json!(format!("next-{puuid}"));
        }
    }
    harness
        .mock
        .set(CHAMP_SELECT_PATH, serde_json::to_vec(&next).unwrap())
        .await;
    harness.mock.set_phase("ChampSelect").await;
    let repick = harness
        .events
        .first("now", |now| {
            shows_synthetic_pick(now) && now["gameId"].as_i64() != Some(first_id)
        })
        .await;
    let repick_id = repick["gameId"].as_i64().expect("id nowego wyboru");
    assert!(
        repick_id < 0 && repick_id != first_id,
        "świeży identyfikator"
    );
    assert_eq!(champions(&repick, "allies"), [64, 17, 23, 51]);
    let row = get_match(&harness.db.lock().unwrap(), repick_id)
        .unwrap()
        .expect("szkielet nowego wyboru");
    assert_eq!(row.players.len(), 10, "gracze scaleni z poprzednim wyborem");
    assert!(
        row.players
            .iter()
            .all(|player| player.puuid == ME || player.puuid.starts_with("next-obf-")),
        "gracze poprzedniego wyboru: {:?}",
        row.players
            .iter()
            .map(|player| &player.puuid)
            .collect::<Vec<_>>()
    );
    harness.task.abort();
}

/// Komórki powtarzają się między drużynami (0–4 po obu stronach): lokalny gracz jest wśród
/// sojuszników. Przeciwnik z tego samego numeru komórki nie jest użytkownikiem i nie dostaje
/// jego identyfikatora. Wcześniejsza wersja oznaczała lokalnym graczem obu — w szkieletcie dwie
/// osoby miały identyfikator konta, a na ekranie drużyny zamieniały się miejscami.
#[tokio::test]
async fn an_aram_pick_shows_the_user_in_their_own_team_when_cells_repeat() {
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

    let now = harness.events.first("now", shows_synthetic_pick).await;

    assert_eq!(now["me"]["puuid"], json!(ME));
    assert_eq!(now["me"]["championId"], json!(42));
    assert_eq!(champions(&now, "allies"), [91, 17, 23, 51]);
    assert_eq!(champions(&now, "enemies"), [0; 5]);
    assert!(
        now["enemies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|enemy| enemy["puuid"] != json!(ME)),
        "przeciwnik z identyfikatorem konta: {now}"
    );

    // Szkielet: dziesięć osób, identyfikator konta tylko u użytkownika — po stronie sojuszników.
    let synthetic = now["gameId"].as_i64().expect("id syntetyczny");
    let row = get_match(&harness.db.lock().unwrap(), synthetic)
        .unwrap()
        .expect("szkielet syntetyczny");
    assert_eq!(row.players.len(), 10);
    let owners = row
        .players
        .iter()
        .filter(|player| player.puuid == ME)
        .map(|player| row.is_ally(player))
        .collect::<Vec<_>>();
    assert_eq!(owners, [true], "identyfikator konta w szkieletcie");
    assert_eq!(
        row.players
            .iter()
            .filter(|player| row.is_ally(player))
            .count(),
        5
    );
    harness.task.abort();
}

/// Sesja wyboru postaci, której nie da się odczytać (odpowiedź w nieznanym kształcie), jest
/// ponawiana jak brak wyboru — a dziennik mówi o prawdziwej przyczynie. Wcześniejsza wersja
/// zapisywała każdą porażkę jako „brak wyboru”.
#[tokio::test]
async fn an_unreadable_champ_select_is_retried_and_its_cause_is_journaled() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    // Klient nie ma jeszcze sesji wyboru postaci (404).
    let mock = MockLcu::start(aram_routes()).await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    wait_hits(&harness, CHAMP_SELECT_PATH, 2).await;

    // Klient odpowiada, ale nie sesją: odczyt jest ponawiany, a drużyny nie ma.
    harness
        .mock
        .set(
            CHAMP_SELECT_PATH,
            br#"{"localPlayerCellId": "three"}"#.to_vec(),
        )
        .await;
    let before = harness.mock.hit_count(CHAMP_SELECT_PATH);
    wait_hits(&harness, CHAMP_SELECT_PATH, before + 2).await;
    assert_eq!(
        harness.events.count("now"),
        0,
        "karty z odczytu, który się nie udał"
    );

    // Klient odpowiada sesją: drużyna jest.
    harness
        .mock
        .set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let now = harness.events.first("now", shows_synthetic_pick).await;
    assert_eq!(champions(&now, "allies"), [91, 17, 23, 51]);

    let text = journal_text(&journal_dir);
    for expected in ["session retry kind=not-found", "session retry kind=json"] {
        assert!(
            text.contains(expected),
            "brak w dzienniku: {expected}\n{text}"
        );
    }
    harness.task.abort();
}

/// Odpowiedzi klienta dla wyboru ARAM po lobby: jak [`aram_routes`] oraz lobby ARAM: Chaos —
/// kolejka 2400, tryb `KIWI` (para jak w żywym dzienniku zgłoszenia 20) — jego numer jest
/// zapamiętywany na wybór postaci (sesja wyboru go nie niesie).
fn aram_routes_after_lobby() -> Vec<(String, Vec<u8>)> {
    let me = json!({
        "summonerId": ME_SUMMONER_ID,
        "puuid": ME,
        "summonerIconId": 29,
        "isBot": false,
        "isSpectator": false,
    });
    let mut routes = aram_routes();
    routes.push((
        "/lol-lobby/v2/lobby".to_string(),
        serde_json::to_vec(&json!({
            "members": [me],
            "localMember": me,
            "gameConfig": {"queueId": 2400, "maxLobbySize": 5, "gameMode": "KIWI"},
        }))
        .unwrap(),
    ));
    routes
}

/// Diagnostyka wyboru ARAM: dziennik mówi, jak wyglądał wybór — jak poznano lokalnego gracza,
/// ile osób po obu stronach, ile ma już postać i jaka to kolejka — bez identyfikatorów i nazw.
#[tokio::test]
async fn the_journal_describes_the_champ_select_pick() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mock = MockLcu::start(aram_routes_after_lobby()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    // Lobby kolejki 450 przeczytane: jego numer jest zapamiętany na wybór postaci.
    harness
        .events
        .first("lobby", |lobby| {
            lobby["members"]
                .as_array()
                .is_some_and(|members| members.len() == 1)
        })
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness.events.first("now", shows_synthetic_pick).await;

    let text = journal_text(&journal_dir);
    assert!(
        text.contains(
            "champ-select local=by-cell my=5 their=5 my-champions=5 their-champions=0 queue=2400"
        ),
        "brak w dzienniku: champ-select local=by-cell my=5 their=5 my-champions=5 their-champions=0 queue=2400\n{text}"
    );
    harness.task.abort();
}

/// Wybór ARAM: Chaos po lobby ARAM, zanim klient przydzieli postacie (w tym trybie dopiero
/// kilkanaście sekund po starcie wyboru) [zgłoszenie 20]: lobby mówi, że to ARAM (tryb `KIWI`),
/// więc skład z sesji wyboru jest przyjęty od razu — karty pokazują się bez postaci, a postacie
/// dochodzą przy odświeżeniu składu.
#[tokio::test]
async fn an_aram_pick_without_champions_yet_shows_the_team_after_an_aram_lobby() {
    let mock = MockLcu::start(aram_routes_after_lobby()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(0, [0, 0, 0, 0]))
        .await;
    mock.set(SESSION_PATH, previous_game_session("EndOfGame"))
        .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness
        .events
        .first("lobby", |lobby| {
            lobby["members"]
                .as_array()
                .is_some_and(|members| members.len() == 1)
        })
        .await;
    // Klient w wyborze odpowiada jeszcze sesją poprzedniego (skończonego) meczu.
    harness.mock.set_phase("ChampSelect").await;

    let now = harness.events.first("now", shows_synthetic_pick).await;
    assert_eq!(champions(&now, "allies"), [0, 0, 0, 0]);
    assert_eq!(champions(&now, "enemies"), [0; 5]);

    // Postacie przychodzą w trakcie wyboru: te same karty, uzupełnione postacie.
    harness
        .mock
        .set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let filled = harness
        .events
        .first("now", |now| {
            shows_synthetic_pick(now) && now["allies"][0]["championId"] == json!(91)
        })
        .await;
    assert_eq!(champions(&filled, "allies"), [91, 17, 23, 51]);
    harness.task.abort();
}

/// Klasyczny wybór po lobby klasycznym (tryb `CLASSIC`): sojusznicy jeszcze bez postaci, więc
/// sesja wyboru nie jest przyjmowana jako ARAM — złagodzona sygnatura dotyczy tylko lobby ARAM
/// [zgłoszenie 20]. Odrzucenie trafia do dziennika z liczbami.
#[tokio::test]
async fn a_classic_pick_after_a_classic_lobby_waits_for_the_gameflow_session() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let me = json!({
        "summonerId": ME_SUMMONER_ID,
        "puuid": ME,
        "summonerIconId": 29,
        "isBot": false,
        "isSpectator": false,
    });
    let mut routes = aram_routes();
    routes.push((
        "/lol-lobby/v2/lobby".to_string(),
        serde_json::to_vec(&json!({
            "members": [me],
            "localMember": me,
            "gameConfig": {"queueId": 420, "maxLobbySize": 5, "gameMode": "CLASSIC"},
        }))
        .unwrap(),
    ));
    let mock = MockLcu::start(routes).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(0, [0, 0, 0, 0]))
        .await;
    mock.set(SESSION_PATH, previous_game_session("EndOfGame"))
        .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness
        .events
        .first("lobby", |lobby| {
            lobby["members"]
                .as_array()
                .is_some_and(|members| members.len() == 1)
        })
        .await;
    harness.mock.set_phase("ChampSelect").await;

    wait_hits(&harness, CHAMP_SELECT_PATH, 2).await;
    assert!(
        harness
            .events
            .matching("now", &|now| shows_synthetic_pick(now))
            .is_empty(),
        "mecz syntetyczny z klasycznego wyboru"
    );
    let text = journal_text(&journal_dir);
    for expected in [
        "champ-select rejected my=5 their=5 my-champions=0 their-champions=0 queue=420",
        "session retry reason=champ-select-not-aram",
    ] {
        assert!(
            text.contains(expected),
            "brak w dzienniku: {expected}\n{text}"
        );
    }
    harness.task.abort();
}

/// Identyfikator syntetyczny jest stały przez cały wybór: postacie się zmieniają (przetasowanie,
/// zamiana w drużynie), mecz na ekranie — nie. Ten sam `gameId`, sygnał „znaleziono grę” raz.
#[tokio::test]
async fn an_aram_pick_keeps_its_id_while_the_picks_change() {
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

    let first = harness.events.first("now", shows_synthetic_pick).await;
    let id = first["gameId"].as_i64().expect("id syntetyczny");

    // Sojusznik z komórki 1 zamienia postać.
    harness
        .mock
        .set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 64, 23, 51]))
        .await;
    let changed = harness
        .events
        .first("now", |now| {
            shows_synthetic_pick(now) && now["allies"][1]["championId"] == json!(64)
        })
        .await;
    assert_eq!(changed["gameId"].as_i64(), Some(id), "ten sam wybór");
    assert_eq!(champions(&changed, "allies"), [91, 64, 23, 51]);
    // Zapisany szkielet ma nową postać pod tym samym identyfikatorem.
    let row = get_match(&harness.db.lock().unwrap(), id)
        .unwrap()
        .expect("szkielet syntetyczny");
    assert!(row.players.iter().any(|player| player.champion_id == 64));
    // Sygnał „znaleziono grę” raz na mecz: zmiana postaci nie jest nową grą.
    assert_eq!(harness.events.count("game-found"), 1);
    harness.task.abort();
}

/// Ponowny odczyt wyboru z innym składem nie sumuje starych i nowych kart: gracz, którego nie ma
/// w bieżącym odczycie, znika ze szkieletu [recenzja 0.2.0..0.2.3].
#[tokio::test]
async fn an_aram_pick_refresh_does_not_sum_old_and_new_rosters() {
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    let first = harness.events.first("now", shows_synthetic_pick).await;
    let id = first["gameId"].as_i64().expect("id syntetyczny");
    assert_eq!(champions(&first, "allies"), [91, 17, 23, 51]);

    // Sojusznik z komórki 4 ma w nowym odczycie inny puuid — starego nie może zostać.
    let mut select: Value =
        serde_json::from_slice(&aram_champ_select(42, [91, 17, 23, 51])).unwrap();
    select["myTeam"][4]["puuid"] = json!("obf-my-4-new");
    harness
        .mock
        .set(CHAMP_SELECT_PATH, serde_json::to_vec(&select).unwrap())
        .await;
    let refreshed = harness
        .events
        .first("now", |now| {
            shows_synthetic_pick(now)
                && now["allies"].as_array().is_some_and(|allies| {
                    allies.len() == 4
                        && allies
                            .iter()
                            .any(|player| player["puuid"] == json!("obf-my-4-new"))
                })
        })
        .await;
    assert_eq!(refreshed["gameId"].as_i64(), Some(id), "ten sam wybór");
    assert_eq!(refreshed["allies"].as_array().unwrap().len(), 4);
    let row = get_match(&harness.db.lock().unwrap(), id)
        .unwrap()
        .expect("szkielet syntetyczny");
    assert_eq!(row.players.len(), 10, "stare i nowe składy zsumowane");
    harness.task.abort();
}

/// Poprzedni mecz: klient w następnym wyborze postaci odpowiada jeszcze sesją gameflow tego
/// meczu. Nie koliduje z meczami z próbek (`OLD_GAME`, `NEW_GAME`).
const PREVIOUS: i64 = 2_000_000_000;

/// Sesja gameflow poprzedniego meczu w danej fazie.
fn previous_game_session(phase: &str) -> Vec<u8> {
    let mut session: Value = serde_json::from_slice(&fixture("session.json")).unwrap();
    session["phase"] = json!(phase);
    session["gameData"]["gameId"] = json!(PREVIOUS);
    serde_json::to_vec(&session).unwrap()
}

/// Po skończonym meczu klient w następnym wyborze ARAM odpowiada jeszcze sesją tamtego meczu
/// (200, nie 404), a jego identyfikator jest w bazie ze statystykami. Wcześniejsza wersja
/// czytała z tego „mecz skończony — czytaj dalej” i przez cały wybór nie pokazywała nic.
#[tokio::test]
async fn an_aram_pick_right_after_a_finished_game_shows_the_team() {
    use dejavu_queue_lib::lcu::raw::FullMatch;

    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    mock.set(SESSION_PATH, previous_game_session("EndOfGame"))
        .await;
    let full: FullMatch = serde_json::from_slice(&full_match_for(PREVIOUS)).unwrap();
    let harness = prepare_start(mock, true, timing(), "ChampSelect", |db| {
        dejavu_queue_lib::matches::save_full_match(db, PREVIOUS, &full, ME, "").unwrap();
    })
    .await;

    let now = harness.events.first("now", shows_synthetic_pick).await;
    assert_eq!(now["me"]["puuid"], json!(ME));
    assert_eq!(champions(&now, "allies"), [91, 17, 23, 51]);
    assert_eq!(champions(&now, "enemies"), [0; 5]);
    let synthetic = now["gameId"].as_i64().unwrap();

    // Prawdziwy mecz: jego sesja gameflow zastępuje wybór — szkielet syntetyczny znika,
    // tamten mecz zostaje ze statystykami.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("GameStart"))
        .await;
    harness.mock.set_phase("GameStart").await;
    harness
        .events
        .first("now", |now| {
            now["gameId"] == json!(NEW_GAME) && !now["enemies"].is_null()
        })
        .await;
    assert!(
        !has_match(&harness.db.lock().unwrap(), synthetic).unwrap(),
        "szkielet wyboru został przy prawdziwym meczu"
    );
    assert!(has_match(&harness.db.lock().unwrap(), PREVIOUS).unwrap());
    harness.task.abort();
}

/// To samo, gdy sesji poprzedniego meczu nie ma w bazie (program nie widział tamtej gry):
/// wybór ARAM ma karty, a nie ekran „Koniec gry” cudzego meczu.
#[tokio::test]
async fn an_aram_pick_is_shown_while_the_client_still_answers_with_an_ended_game() {
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    mock.set(SESSION_PATH, previous_game_session("EndOfGame"))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

    let now = harness.events.first("now", shows_synthetic_pick).await;
    assert_eq!(champions(&now, "allies"), [91, 17, 23, 51]);
    assert_eq!(champions(&now, "enemies"), [0; 5]);
    assert_eq!(
        harness.events.count("postgame"),
        0,
        "ekran „Koniec gry” tamtej gry"
    );
    harness.task.abort();
}

/// Klasyczny wybór za skończonym meczem: sesja wyboru postaci nie ma kształtu ARAM (sojusznicy
/// jeszcze bez postaci), więc nic z niej nie składamy — bez meczu syntetycznego — a skład
/// przychodzi z sesji gameflow nowego meczu, gdy klient ją poda.
#[tokio::test]
async fn a_classic_pick_behind_a_finished_game_is_left_to_the_gameflow_session() {
    use dejavu_queue_lib::lcu::raw::FullMatch;

    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mock = MockLcu::start(aram_routes()).await;
    let mut classic: Value =
        serde_json::from_slice(&aram_champ_select(42, [91, 17, 23, 51])).unwrap();
    for player in classic["myTeam"].as_array_mut().unwrap() {
        player["championId"] = json!(0);
    }
    mock.set(CHAMP_SELECT_PATH, serde_json::to_vec(&classic).unwrap())
        .await;
    mock.set(SESSION_PATH, previous_game_session("EndOfGame"))
        .await;
    let full: FullMatch = serde_json::from_slice(&full_match_for(PREVIOUS)).unwrap();
    let harness = prepare_start(mock, true, timing(), "ChampSelect", |db| {
        dejavu_queue_lib::matches::save_full_match(db, PREVIOUS, &full, ME, "").unwrap();
    })
    .await;

    // Nic syntetycznego: żadnych kart ani meczu o ujemnym identyfikatorze. Sesja wyboru jest
    // czytana najwyżej raz na odczyt sesji gameflow.
    wait_hits(&harness, CHAMP_SELECT_PATH, 2).await;
    assert_eq!(harness.events.count("now"), 0, "karty z klasycznego wyboru");
    assert!(
        harness
            .events
            .matching("app-state", &|state| shows_synthetic_pick(state))
            .is_empty(),
        "mecz syntetyczny z klasycznego wyboru"
    );
    assert!(
        harness.mock.hit_count(CHAMP_SELECT_PATH) <= harness.mock.hit_count(SESSION_PATH),
        "sesja wyboru czytana częściej niż sesja gameflow"
    );

    // Sesja gameflow nowego meczu: jego karty.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert_eq!(now["me"]["championId"], json!(0));

    let text = journal_text(&journal_dir);
    for expected in [
        "champ-select rejected my=5 their=5 my-champions=0 their-champions=0 queue=0",
        "session retry reason=champ-select-not-aram",
        "session retry reason=finished-game",
    ] {
        assert!(
            text.contains(expected),
            "brak w dzienniku: {expected}\n{text}"
        );
    }
    harness.task.abort();
}

/// Odświeżenie składu własnego, klasycznego wyboru nie pyta o sesję wyboru postaci: odczyt
/// gameflow opisuje bieżący mecz, więc nie jest „starą sesją poprzedniego meczu”. Wcześniej
/// każde odświeżenie wysyłało drugie żądanie i wpisywało mylące `champ-select-not-aram`.
#[tokio::test]
async fn a_draft_pick_refreshes_its_roster_without_asking_for_the_champ_select_session() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mut routes = base_routes();
    routes.push((SESSION_PATH.to_string(), new_game_session("ChampSelect")));
    let mock = MockLcu::start(routes).await;
    // Klasyczny wybór w sesji wyboru postaci: sojusznicy bez postaci (nie ma kształtu ARAM).
    let mut classic: Value =
        serde_json::from_slice(&aram_champ_select(42, [91, 17, 23, 51])).unwrap();
    for player in classic["myTeam"].as_array_mut().unwrap() {
        player["championId"] = json!(0);
    }
    mock.set(CHAMP_SELECT_PATH, serde_json::to_vec(&classic).unwrap())
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    let before = harness.mock.hit_count(SESSION_PATH);
    wait_hits(&harness, SESSION_PATH, before + 2).await;
    assert_eq!(
        harness.mock.hit_count(CHAMP_SELECT_PATH),
        0,
        "odświeżenie własnego wyboru pyta o sesję wyboru postaci"
    );
    let text = journal_text(&journal_dir);
    assert!(
        !text.contains("champ-select-not-aram"),
        "mylący wpis o klasycznym wyborze:\n{text}"
    );
    harness.task.abort();
}

/// Błąd odczytu sesji gameflow inny niż 404 (tu: odpowiedź w nieznanym kształcie) nie pyta
/// dodatkowo o sesję wyboru postaci: klient, który nie odpowiedział na jedno pytanie, nie
/// odpowie i na drugie — od razu idzie dotychczasowa obsługa błędu.
#[tokio::test]
async fn a_session_read_error_other_than_not_found_does_not_ask_for_the_champ_select_session() {
    let mut routes = base_routes();
    routes.push((SESSION_PATH.to_string(), br#"{"phase": "#.to_vec()));
    let mock = MockLcu::start(routes).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    wait_hits(&harness, SESSION_PATH, 1).await;
    // Poczekaj na chwilę, żeby ewentualne drugie pytanie zdążyło pójść.
    tokio::time::sleep(timing().tick * 4).await;
    assert_eq!(
        harness.mock.hit_count(CHAMP_SELECT_PATH),
        0,
        "błąd odczytu sesji gameflow pyta o sesję wyboru postaci"
    );
    harness.task.abort();
}

/// Jedna nieudana próba odczytu sesji wyboru w trakcie wyboru (tu: 404) nie rusza pokazanego
/// wyboru: identyfikator i szkielet zostają, karty wracają z następnym odczytem. Gdyby szkielet
/// był usuwany zaraz po odczycie starej sesji gameflow, karty znikałyby i wracały z nowym
/// identyfikatorem.
#[tokio::test]
async fn one_unreadable_champ_select_does_not_move_a_shown_aram_pick() {
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    mock.set(SESSION_PATH, previous_game_session("EndOfGame"))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    let first = harness.events.first("now", shows_synthetic_pick).await;
    let id = first["gameId"].as_i64().unwrap();
    let idle_states = || {
        harness
            .events
            .matching("app-state", &|state| state["gameId"].is_null())
            .len()
    };
    let idle_before = idle_states();

    // Klient na chwilę nie ma sesji wyboru: następny odczyt dostaje 404…
    harness.mock.remove(CHAMP_SELECT_PATH).await;
    let asked = harness.mock.hit_count(CHAMP_SELECT_PATH);
    wait_hits(&harness, CHAMP_SELECT_PATH, asked + 1).await;
    // …a cykl z tym odczytem się kończy — o tym mówi następne pytanie o sesję gameflow.
    let reads = harness.mock.hit_count(SESSION_PATH);
    wait_hits(&harness, SESSION_PATH, reads + 1).await;
    assert!(
        saved(&harness.db, id).is_some(),
        "szkielet wyboru zniknął po nieudanym odczycie"
    );
    assert_eq!(
        idle_states(),
        idle_before,
        "stan bez bieżącego meczu w trakcie wyboru"
    );

    // Klient odpowiada znowu: ten sam mecz, karty na miejscu.
    harness
        .mock
        .set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 64, 23, 51]))
        .await;
    let back = harness
        .events
        .first("now", |now| {
            shows_synthetic_pick(now) && now["allies"][1]["championId"] == json!(64)
        })
        .await;
    assert_eq!(
        back["gameId"].as_i64(),
        Some(id),
        "zmieniony identyfikator wyboru"
    );
    assert!(saved(&harness.db, id).is_some());
    assert_eq!(harness.events.count("game-found"), 1);
    harness.task.abort();
}

/// Szkielet wyboru znika także wtedy, gdy na starcie meczu klient jeszcze chwilę odpowiada
/// sesją poprzedniego meczu: wtedy identyfikator syntetyczny jest już wyzerowany (faza nie jest
/// już wyborem), a szkielet wciąż czeka na sesję prawdziwego meczu.
#[tokio::test]
async fn the_pick_skeleton_goes_once_the_real_game_arrives_after_a_stale_start() {
    let mock = MockLcu::start(aram_routes()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    mock.set(SESSION_PATH, previous_game_session("EndOfGame"))
        .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    let first = harness.events.first("now", shows_synthetic_pick).await;
    let id = first["gameId"].as_i64().unwrap();

    // Gra startuje, a klient jeszcze odpowiada sesją poprzedniego meczu: odczyt jest ponawiany,
    // karty wyboru zostają.
    harness.mock.set_phase("GameStart").await;
    tokio::time::sleep(timing().tick * 5).await;
    let reads = harness.mock.hit_count(SESSION_PATH);
    wait_hits(&harness, SESSION_PATH, reads + 1).await;
    assert!(saved(&harness.db, id).is_some());

    // Sesja prawdziwego meczu: jego karty, szkielet wyboru znika.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("GameStart"))
        .await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    assert!(
        !has_match(&harness.db.lock().unwrap(), id).unwrap(),
        "szkielet wyboru został przy prawdziwym meczu"
    );
    harness.task.abort();
}
