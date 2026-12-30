//! Wspólni pomocnicy testów integracyjnych: próbki odpowiedzi klienta, atrapa klienta,
//! zbieracz zdarzeń, odstępy testowe i oczekiwanie na wyniki w czasie rzeczywistym.
#![allow(dead_code)]

#[path = "../mock_lcu.rs"]
pub mod mock_lcu;

#[allow(unused_imports)]
pub use mock_lcu::{Hit, MockLcu, MockSender, free_port};

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dejavu_queue_lib::db::Db;
use dejavu_queue_lib::db::matches::get_match;
use dejavu_queue_lib::flow::supervisor::{Emitter, Timing};
use dejavu_queue_lib::lcu::ws::ReconnectPolicy;
use dejavu_queue_lib::model::MatchRecord;
use serde_json::{Value, json};

/// Próbka odpowiedzi prawdziwego klienta (anonimizowana) z `tests/fixtures`.
pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name),
    )
    .expect(name)
}

/// Zbiera zdarzenia wysyłane interfejsowi przez supervisora.
#[derive(Clone, Default)]
pub struct Collector(Arc<Mutex<Vec<(String, String)>>>);

impl Emitter for Collector {
    fn emit(&self, event: &'static str, payload: &str) {
        self.0
            .lock()
            .unwrap()
            .push((event.to_string(), payload.to_string()));
    }
}

impl Collector {
    pub fn count(&self, event: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == event)
            .count()
    }

    /// Zdarzenia `event` spełniające warunek, w kolejności nadejścia.
    pub fn matching(&self, event: &str, ok: &dyn Fn(&Value) -> bool) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == event)
            .map(|(_, payload)| serde_json::from_str::<Value>(payload).unwrap_or(Value::Null))
            .filter(|value| ok(value))
            .collect()
    }

    /// Wszystkie zdarzenia (nazwa, payload) w kolejności nadejścia.
    pub fn timeline(&self) -> Vec<(String, Value)> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(name, payload)| {
                (
                    name.clone(),
                    serde_json::from_str::<Value>(payload).unwrap_or(Value::Null),
                )
            })
            .collect()
    }

    /// Czeka (w czasie rzeczywistym) na `from + 1`-sze pasujące zdarzenie `event`.
    pub async fn wait(&self, event: &str, from: usize, ok: impl Fn(&Value) -> bool) -> Value {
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

    pub async fn first(&self, event: &str, ok: impl Fn(&Value) -> bool) -> Value {
        self.wait(event, 0, ok).await
    }
}

/// Odstępy pętli supervisora w testach: milisekundy zamiast sekund produkcyjnych.
pub fn timing() -> Timing {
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
            // Krótszy limit niż produkcyjne 5 s, ale z zapasem dla wolnego runnera CI.
            handshake_timeout: Duration::from_millis(500),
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

/// Odstępy pętli dla scen demo: odświeżanie sesji dłuższe niż w [`timing`] — przy 10 ms drugi
/// odczyt sesji potrafił wyprzedzić pierwszy `now` (pierwszy cykl to dziewięć pytań o nazwy
/// i zapis do bazy) i podmienić postać, zanim test ją zobaczył.
pub fn demo_scene_timing() -> Timing {
    Timing {
        session_reload: Duration::from_millis(25),
        ..timing()
    }
}

/// Odstępy dla testów serii ponowień: tyknięcie 160 ms, żeby gniazdo uznane za milczące (brak
/// wiadomości przez całe tyknięcie) wymagało prawdziwej ciszy — przy krótkim tyknięciu i dużym
/// obciążeniu procesora „ruchliwe” gniazdo potrafiło milczeć jedno tyknięcie i program robił
/// wolny odczyt z odpytywania, który test liczył jako ponowienie.
pub fn retry_timing() -> Timing {
    let mut timing = timing();
    timing.tick = Duration::from_millis(160);
    timing
}

/// Identyfikator przywoływacza właściciela w próbkach (`current-summoner.json`).
pub const OWNER_SUMMONER_ID: u64 = 1005;
/// Właściciel w próbkach testowych (`current-summoner.json`).
pub const OWNER_PUUID: &str = "fixture-puuid-4";

/// `puuid` gracza o danym identyfikatorze przywoływacza — z próbki pełnego meczu, gdy tam jest
/// (z nim liczy się wspólna historia); inaczej jak w próbce sesji.
pub fn fixture_puuid(summoner_id: u64) -> String {
    let full: Value = serde_json::from_slice(&fixture("full-match.json")).unwrap();
    full["participantIdentities"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|identity| {
            let player = &identity["player"];
            (player["summonerId"].as_u64() == Some(summoner_id))
                .then(|| player["puuid"].as_str().unwrap().to_string())
        })
        .unwrap_or_else(|| format!("fixture-puuid-{}", summoner_id - 994))
}

/// Osoba lobby w kształcie odpowiedzi klienta.
pub fn lobby_member(summoner_id: u64, puuid: &str) -> Value {
    json!({
        "summonerId": summoner_id,
        "puuid": puuid,
        "summonerIconId": 29,
        "isBot": false,
        "isSpectator": false,
    })
}

/// Odpowiedź `/lol-lobby/v2/lobby` z podaną konfiguracją gry i listą osób; `localMember` to
/// pierwsza osoba. Jak prawdziwa odpowiedź zawiera pola-poświadczenia czatu — nie mogą trafić
/// do payloadu aplikacji.
pub fn lobby_with(game_config: Value, members: Vec<Value>) -> Vec<u8> {
    let local = members
        .first()
        .cloned()
        .unwrap_or_else(|| lobby_member(OWNER_SUMMONER_ID, OWNER_PUUID));
    serde_json::to_vec(&json!({
        "members": members,
        "localMember": local,
        "gameConfig": game_config,
        "canStartActivity": true,
        "partyType": "open",
        "multiUserChatPassword": "SECRET-chat-password",
        "mucJwtDto": { "jwt": "SECRET.jwt.value", "domain": "chat" },
        "invitations": []
    }))
    .unwrap()
}

/// Odpowiedź lobby z samym użytkownikiem i podaną konfiguracją gry (kolejka, tryb).
pub fn solo_lobby(game_config: Value) -> Vec<u8> {
    lobby_with(
        game_config,
        vec![lobby_member(OWNER_SUMMONER_ID, OWNER_PUUID)],
    )
}

/// Lobby klienta-atrapy: użytkownik, gracze o podanych identyfikatorach przywoływaczy (1006–1009
/// i 1011–1015 mają trasy z nazwami w `name_routes`), a także bot, widz i człowiek bez `puuid`
/// (nie bot ani widz) — wszyscy mają być pomijani. Odpowiedź zawiera pola-poświadczenia jak
/// prawdziwa: nie mogą trafić do payloadu.
///
/// Kolejka i tryb to para z żywego klienta dla ARAM: Chaos (zgłoszenie 20): `queueId` 2400
/// i `gameMode` „KIWI” na mapie 12 (jak w `tests/fixtures/queues.json` i `session.json`).
pub fn lobby_body(others: &[u64]) -> Vec<u8> {
    let leader = |summoner_id: u64, puuid: &str, leader: bool| {
        let mut member = lobby_member(summoner_id, puuid);
        member["isLeader"] = json!(leader);
        member
    };
    let mut members = vec![leader(OWNER_SUMMONER_ID, OWNER_PUUID, true)];
    for (index, summoner_id) in others.iter().enumerate() {
        members.push(leader(
            *summoner_id,
            &fixture_puuid(*summoner_id),
            index == 0,
        ));
    }
    members.push(json!({ "summonerId": 0, "puuid": "", "isBot": true, "isSpectator": false }));
    members.push(json!({
        "summonerId": 1099,
        "puuid": "spectator-puuid",
        "isBot": false,
        "isSpectator": true
    }));
    members.push(lobby_member(1098, ""));
    lobby_with(
        json!({ "queueId": 2400, "maxLobbySize": 5, "gameMode": "KIWI", "mapId": 12 }),
        members,
    )
}

/// Czeka (w czasie rzeczywistym), aż klient-atrapa dostanie co najmniej `count` żądań od `prefix`.
pub async fn wait_hits(mock: &MockLcu, prefix: &str, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while mock.hit_count(prefix) < count {
        assert!(
            Instant::now() < deadline,
            "za mało żądań „{prefix}” w 8 s: {}",
            mock.hit_count(prefix)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Czeka, aż liczba żądań od `prefix` przestanie rosnąć (i jest większa niż `above`);
/// zwraca ustaloną liczbę żądań.
pub async fn wait_hits_settle(mock: &MockLcu, prefix: &str, above: usize, step: Duration) -> usize {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut reads = 0;
    loop {
        tokio::time::sleep(step).await;
        let now = mock.hit_count(prefix);
        if now > above && now == reads {
            return now;
        }
        reads = now;
        assert!(
            Instant::now() < deadline,
            "żądania „{prefix}” nie ustają: {now}"
        );
    }
}

/// Czeka (w czasie rzeczywistym), aż mecz `game_id` w bazie spełni warunek.
pub async fn wait_saved(db: &Db, game_id: i64, ok: impl Fn(&MatchRecord) -> bool) -> MatchRecord {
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
            "meczu {game_id} nie zapisano w 8 s"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Odstępy między kolejnymi chwilami nie mogą być krótsze niż `min_gap`.
pub fn assert_spaced(times: &[Instant], min_gap: Duration) {
    for pair in times.windows(2) {
        let gap = pair[1] - pair[0];
        assert!(gap >= min_gap, "przerwa {gap:?} za krótka");
    }
}

/// Podmienia odpowiedzi tras na notujące czas każdego żądania (do sprawdzania przerw).
pub async fn time_routes(
    mock: &MockLcu,
    routes: &[(String, Vec<u8>)],
    times: &Arc<Mutex<Vec<Instant>>>,
) {
    for (path, body) in routes {
        let times = Arc::clone(times);
        let body = (*body).clone();
        mock.respond_with(path, move |_| {
            times.lock().unwrap().push(Instant::now());
            Some(body.clone())
        })
        .await;
    }
}

/// Dziennik jest jeden na proces testów, a `journal::start` przestawia jego katalog: testy, które
/// czytają plik dziennika, idą jedna po drugiej — inaczej jedna przestawiłaby katalog drugiej
/// w trakcie czytania.
static JOURNAL_TURN: AtomicBool = AtomicBool::new(false);

/// Kolej testów czytających dziennik; zwolniona z końcem testu (także paniką).
pub struct JournalTurn;

impl JournalTurn {
    pub fn take() -> Self {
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
pub fn journal_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    dejavu_queue_lib::journal::start(dir.path());
    dir
}

/// Treść dziennika po zapisaniu dotychczasowych wpisów.
pub fn journal_text(dir: &tempfile::TempDir) -> String {
    dejavu_queue_lib::journal::settle();
    std::fs::read_to_string(dir.path().join(dejavu_queue_lib::journal::LOG_FILE))
        .expect("plik dziennika")
}

/// Czeka (w czasie rzeczywistym), aż w dzienniku pojawi się `needle`; zwraca całą treść.
pub async fn wait_journal(dir: &tempfile::TempDir, needle: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let text = journal_text(dir);
        if text.contains(needle) {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "brak w dzienniku: {needle}\n{text}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
