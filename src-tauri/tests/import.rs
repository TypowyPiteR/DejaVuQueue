//! Import historii meczów i uzupełnianie braków — na serwerze udającym klienta League i bazie w pamięci.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::MockLcu;
use dejavu_queue_lib::db::matches::{get_match, has_match, upsert_full, upsert_skeleton};
use dejavu_queue_lib::db::{Db, open_in_memory};
use dejavu_queue_lib::flow::source::{LiveSource, Source};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::ws::ReconnectPolicy;
use dejavu_queue_lib::model::{Account, MatchPlayerRecord, MatchRecord};
use dejavu_queue_lib::sync::{
    Filtered, ImportProgress, ImportReport, backfill_missing_filtered, backfill_missing_with,
    import_history_with,
};
use serde_json::{Value, json};

const INDEX_PATH: &str = "/lol-match-history/v1/products/lol/current-summoner/matches";
const FULL_PREFIX: &str = "/lol-match-history/v1/games/";
const QUEUES_PATH: &str = "/lol-game-queues/v1/queues";
/// Właściciel w testach.
const ME: &str = "ja";
const NO_PAUSE: Duration = Duration::ZERO;

/// Strona indeksu od meczu `beg` (jak klient: z indeksami pierwszego i ostatniego meczu strony);
/// mapa 22 to Teamfight Tactics.
fn index_page(beg: usize, ids: &[i64], total: u32) -> Vec<u8> {
    let games: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "gameId": id,
                "gameCreation": 1_700_000_000_000_i64 + id,
                "gameDuration": 1200,
                "queueId": 450,
                "mapId": 12,
                "gameMode": "ARAM",
            })
        })
        .collect();
    let last = ids.len().checked_sub(1).map(|last| json!(beg + last));
    serde_json::to_vec(&json!({
        "games": {
            "gameCount": total,
            "gameIndexBegin": beg,
            "gameIndexEnd": last,
            "games": games,
        }
    }))
    .unwrap()
}

/// Indeks podzielony na strony po 20 (jak klient) i pełny mecz każdego identyfikatora:
/// `others` to pozostali uczestnicy; pusty `puuid` to bot.
async fn mock_with_history(ids: &[i64], others: &[&str]) -> (MockLcu, Db) {
    let total = ids.len() as u32;
    let ids = ids.to_vec();
    let mock = MockLcu::start(
        ids.iter()
            .map(|id| (format!("{FULL_PREFIX}{id}"), full_match(*id, others, 12)))
            .collect(),
    )
    .await;
    mock.respond_with(INDEX_PATH, move |target| {
        let beg = beg_index(target);
        let end = (beg + 20).min(ids.len());
        Some(index_page(beg, &ids[beg..end], total))
    })
    .await;
    let db = open_in_memory().unwrap();
    (mock, db)
}

async fn source(mock: &MockLcu) -> LiveSource {
    LiveSource::open(
        &Credentials {
            port: mock.port,
            token: mock.token.clone(),
        },
        ReconnectPolicy::default(),
        false,
    )
    .await
    .expect("połączenie z klientem")
    .0
}

/// `begIndex` z celu żądania.
fn beg_index(target: &str) -> usize {
    target
        .split("begIndex=")
        .nth(1)
        .and_then(|rest| rest.split('&').next())
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

fn full_match(game_id: i64, others: &[&str], map_id: i64) -> Vec<u8> {
    let mut identities = vec![identity(1, ME, "Ja")];
    let mut participants = vec![participant(1, 100)];
    for (index, puuid) in others.iter().enumerate() {
        let id = index as i64 + 2;
        identities.push(identity(id, puuid, &format!("Gracz{id}")));
        participants.push(participant(id, 200));
    }
    serde_json::to_vec(&json!({
        "gameId": game_id,
        "gameCreation": 1_700_000_000_000_i64 + game_id,
        "gameDuration": 1200,
        "gameVersion": "16.24.1",
        "queueId": 450,
        "mapId": map_id,
        "participantIdentities": identities,
        "participants": participants,
        "teams": [{ "teamId": 100, "win": "Win" }, { "teamId": 200, "win": "Fail" }],
    }))
    .unwrap()
}

fn identity(id: i64, puuid: &str, name: &str) -> Value {
    json!({ "participantId": id, "player": { "puuid": puuid, "gameName": name, "tagLine": "T" } })
}

fn participant(id: i64, team: i64) -> Value {
    json!({
        "participantId": id, "championId": id, "spell1Id": 4, "spell2Id": 6, "teamId": team,
        "stats": { "kills": id, "deaths": 1, "assists": 2, "win": team == 100 },
    })
}

fn account() -> Account {
    Account {
        puuid: ME.into(),
        game_name: "Ja".into(),
        tag_line: "T".into(),
        last_seen_ms: 0,
    }
}

fn player(puuid: &str, is_owner: bool, with_stats: bool) -> MatchPlayerRecord {
    MatchPlayerRecord {
        puuid: puuid.into(),
        game_name: Some(format!("Gracz-{puuid}")),
        tag_line: Some("T".into()),
        team: if is_owner { 100 } else { 200 },
        is_owner,
        champion_id: 1,
        kills: with_stats.then_some(1),
        deaths: with_stats.then_some(1),
        assists: with_stats.then_some(1),
        win: with_stats.then_some(is_owner),
        spell1_id: with_stats.then_some(4),
        spell2_id: with_stats.then_some(6),
        perks: None,
        perk_primary_style: None,
        perk_sub_style: None,
        stats_json: None,
    }
}

/// Mecz już zapisany w bazie; bez statystyk — szkielet.
fn stored(game_id: i64, with_stats: bool) -> MatchRecord {
    MatchRecord {
        game_id,
        account_puuid: ME.into(),
        created_at_ms: 1_700_000_000_000 + game_id,
        duration_s: with_stats.then_some(1200),
        queue_id: 450,
        queue_name: if with_stats { "ARAM" } else { "" }.into(),
        map_id: 12,
        owner_team: 100,
        owner_win: with_stats.then_some(true),
        game_version: None,
        stats_fetched: with_stats,
        players: vec![
            player(ME, true, with_stats),
            player("stary", false, with_stats),
        ],
    }
}

fn report(fetched: u32, existing: u32, filtered: u32, new_players: u32) -> ImportReport {
    ImportReport {
        fetched,
        skipped_existing: existing,
        skipped_filtered: filtered,
        new_players,
        failed: 0,
    }
}

async fn import_all(lcu: &LiveSource, db: &Db) -> ImportReport {
    import_history_with(lcu, db, &account(), None, NO_PAUSE, &|_| {})
        .await
        .unwrap()
}

#[tokio::test]
async fn imports_only_missing_matches_and_counts_requests() {
    let ids: Vec<i64> = (1..=25).collect();
    let (mock, db) = mock_with_history(&ids, &["a", "b"]).await;
    let lcu = source(&mock).await;
    for id in 1..=5 {
        upsert_full(&db.lock().unwrap(), &stored(id, true)).unwrap();
    }

    let result = import_all(&lcu, &db).await;

    // W każdym meczu ci sami dwaj gracze: nowych jest dwóch, nie czterdziestu.
    assert_eq!(result, report(20, 5, 0, 2));
    // Dwie strony indeksu i trzecia, pusta, która kończy historię.
    assert_eq!(mock.hit_count(INDEX_PATH), 3);
    assert_eq!(mock.hit_count(FULL_PREFIX), 20);
    {
        let conn = db.lock().unwrap();
        for id in 1..=25 {
            let record = get_match(&conn, id).unwrap().expect("mecz w bazie");
            assert!(record.stats_fetched, "mecz {id} ma statystyki");
        }
        // Nowy mecz ma dane pełnego meczu: wynik, czas i trzech graczy.
        let imported = get_match(&conn, 25).unwrap().unwrap();
        assert_eq!(
            (imported.owner_win, imported.duration_s),
            (Some(true), Some(1200))
        );
        assert_eq!(imported.players.len(), 3);
    }
}

#[tokio::test]
async fn imported_match_gets_the_queue_name_from_the_client() {
    let ids: Vec<i64> = (1..=2).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    mock.set(
        "/lol-game-queues/v1/queues",
        br#"[{"id": 450, "description": "ARAM: Chaos", "mapId": 12}, {"id": 420, "description": "Rankingowa", "mapId": 11}]"#.to_vec(),
    )
    .await;
    let lcu = source(&mock).await;

    import_all(&lcu, &db).await;

    let conn = db.lock().unwrap();
    assert_eq!(
        get_match(&conn, 1).unwrap().unwrap().queue_name,
        "ARAM: Chaos"
    );
}

#[tokio::test]
async fn max_limits_the_number_of_fetched_matches() {
    let ids: Vec<i64> = (1..=60).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    let lcu = source(&mock).await;

    let result = import_history_with(&lcu, &db, &account(), Some(50), NO_PAUSE, &|_| {})
        .await
        .unwrap();

    assert_eq!(result.fetched, 50);
    // 50 pobrań to trzy strony indeksu; najnowsze mecze najpierw.
    assert_eq!(mock.hit_count(INDEX_PATH), 3);
    assert_eq!(mock.hit_count(FULL_PREFIX), 50);
    let conn = db.lock().unwrap();
    assert!(has_match(&conn, 50).unwrap());
    assert!(!has_match(&conn, 51).unwrap());
}

#[tokio::test]
async fn zero_max_makes_no_request() {
    let ids: Vec<i64> = (1..=3).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    let lcu = source(&mock).await;

    let result = import_history_with(&lcu, &db, &account(), Some(0), NO_PAUSE, &|_| {})
        .await
        .unwrap();

    assert_eq!(result, report(0, 0, 0, 0));
    assert_eq!(mock.hit_total(), 0, "żadnego żądania do klienta");
}

#[tokio::test]
async fn bot_only_match_is_skipped_and_counted_as_filtered() {
    let ids: Vec<i64> = (1..=4).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    // Mecz 2: sam użytkownik i cztery boty; w bazie jest już jego szkielet.
    mock.set(
        &format!("{FULL_PREFIX}2"),
        full_match(2, &["", "", "", ""], 12),
    )
    .await;
    upsert_skeleton(&db.lock().unwrap(), &stored(2, false)).unwrap();
    // Mecz 4: Teamfight Tactics — odfiltrowany już po indeksie, bez pytania o pełny mecz.
    mock.respond_with(INDEX_PATH, {
        let ids = ids.clone();
        move |target| {
            let beg = beg_index(target);
            let end = (beg + 20).min(ids.len());
            let mut page: Value =
                serde_json::from_slice(&index_page(beg, &ids[beg..end], 4)).unwrap();
            for game in page["games"]["games"].as_array_mut().unwrap() {
                if game["gameId"] == 4 {
                    game["mapId"] = json!(22);
                }
            }
            Some(serde_json::to_vec(&page).unwrap())
        }
    })
    .await;
    let lcu = source(&mock).await;

    let result = import_all(&lcu, &db).await;

    assert_eq!(result.fetched, 2);
    assert_eq!(result.skipped_filtered, 2);
    assert_eq!(mock.hit_count(FULL_PREFIX), 3);
    let conn = db.lock().unwrap();
    assert!(
        !has_match(&conn, 2).unwrap(),
        "mecz samych botów nie zostaje w bazie"
    );
    assert!(!has_match(&conn, 4).unwrap());
    assert!(has_match(&conn, 1).unwrap() && has_match(&conn, 3).unwrap());
}

#[tokio::test]
async fn skeleton_without_statistics_is_completed() {
    let ids: Vec<i64> = (1..=3).collect();
    let (mock, db) = mock_with_history(&ids, &["a", "b"]).await;
    let lcu = source(&mock).await;
    upsert_skeleton(&db.lock().unwrap(), &stored(2, false)).unwrap();

    let result = import_all(&lcu, &db).await;

    assert_eq!(result, report(3, 0, 0, 2));
    let conn = db.lock().unwrap();
    let completed = get_match(&conn, 2).unwrap().unwrap();
    assert!(completed.stats_fetched);
    assert_eq!(completed.players.len(), 3);
}

#[tokio::test]
async fn backfill_does_not_ask_again_for_a_match_that_is_not_recorded() {
    // Mecz 1 ma w odpowiedzi klienta samego właściciela — nie podlega zapisowi.
    let (mock, db) = mock_with_history(&[1], &[]).await;
    let lcu = source(&mock).await;
    let filtered = Filtered::new();

    let first = backfill_missing_filtered(&lcu, &db, &account(), &filtered)
        .await
        .unwrap();
    // Drugie uzupełnianie — jak po ponownym połączeniu z klientem.
    let second = backfill_missing_filtered(&lcu, &db, &account(), &filtered)
        .await
        .unwrap();

    assert_eq!((first.fetched, first.skipped_filtered), (0, 1));
    assert_eq!((second.fetched, second.skipped_filtered), (0, 1));
    assert_eq!(mock.hit_count(FULL_PREFIX), 1, "o mecz zapytano tylko raz");
}

#[tokio::test]
async fn backfill_stops_at_first_fully_known_page() {
    let ids: Vec<i64> = (1..=60).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    let lcu = source(&mock).await;
    for id in 5..=45 {
        upsert_full(&db.lock().unwrap(), &stored(id, true)).unwrap();
    }

    let result = backfill_missing_with(&lcu, &db, &account(), NO_PAUSE, &|_| {})
        .await
        .unwrap();

    // Strona 1–20: brakuje czterech meczów; strona 21–40 znana w całości — koniec.
    assert_eq!(result.fetched, 4);
    assert_eq!(result.skipped_existing, 36);
    assert_eq!(mock.hit_count(INDEX_PATH), 2);
    assert_eq!(mock.hit_count(FULL_PREFIX), 4);
    let conn = db.lock().unwrap();
    assert!(has_match(&conn, 4).unwrap());
    assert!(!has_match(&conn, 46).unwrap());
}

#[tokio::test]
async fn backfill_fetches_at_most_forty_matches() {
    let ids: Vec<i64> = (1..=60).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    let lcu = source(&mock).await;

    let result = backfill_missing_with(&lcu, &db, &account(), NO_PAUSE, &|_| {})
        .await
        .unwrap();

    assert_eq!(result.fetched, 40);
    assert_eq!(mock.hit_count(FULL_PREFIX), 40);
}

#[tokio::test]
async fn repeated_page_from_the_client_ends_the_import() {
    // Poza końcem załadowanej historii klient oddaje tę samą, pełną stronę zamiast pustej
    // (widziane na żywo: klient z dwudziestoma załadowanymi meczami).
    let ids: Vec<i64> = (1..=20).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    mock.respond_with(INDEX_PATH, move |_| Some(index_page(0, &ids, 20)))
        .await;
    let lcu = source(&mock).await;

    let result = import_all(&lcu, &db).await;

    assert_eq!(result.fetched, 20);
    assert_eq!(
        mock.hit_count(INDEX_PATH),
        2,
        "druga, powtórzona strona kończy import"
    );
    assert_eq!(mock.hit_count(FULL_PREFIX), 20);
}

#[tokio::test]
async fn earlier_page_from_the_client_ends_the_import() {
    // Klient może też oddać stronę wcześniejszą, niż proszono: indeks pierwszego meczu to zdradza.
    let ids: Vec<i64> = (1..=30).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    mock.respond_with(INDEX_PATH, {
        let ids = ids.clone();
        move |target| {
            let beg = beg_index(target);
            let start = if beg >= 20 { 10 } else { beg };
            let end = (start + 20).min(ids.len());
            Some(index_page(start, &ids[start..end], 30))
        }
    })
    .await;
    let lcu = source(&mock).await;

    let result = import_all(&lcu, &db).await;

    // Pierwsza strona wnosi 20 meczów; druga, choć proszono od 21, zaczyna się od meczu 11 — koniec.
    assert_eq!(result.fetched, 20);
    assert_eq!(mock.hit_count(INDEX_PATH), 2);
    assert!(!has_match(&db.lock().unwrap(), 30).unwrap());
}

#[tokio::test]
async fn empty_index_imports_nothing_after_a_few_tries() {
    // Klient bywa jeszcze nie załadował historii; pierwsza strona przychodzi wtedy pusta.
    let mock = MockLcu::start(vec![]).await;
    mock.respond_with(INDEX_PATH, |_| Some(index_page(0, &[], 0)))
        .await;
    let lcu = source(&mock).await;
    let db = open_in_memory().unwrap();

    let result = import_all(&lcu, &db).await;

    assert_eq!(result, report(0, 0, 0, 0));
    assert_eq!(
        mock.hit_count(INDEX_PATH),
        6,
        "pierwsza próba i pięć powtórzeń"
    );
    assert_eq!(mock.hit_count(FULL_PREFIX), 0);
}

/// Pauza importu [design §11]: przerwa przed każdym kolejnym żądaniem — po liście kolejek,
/// między stronami indeksu, przed pełnym meczem i między pełnymi meczami. Mierzalna pauza
/// 25 ms: bez przerwy odstępy byłyby bliskie zeru.
#[tokio::test]
async fn import_keeps_a_pause_between_every_request() {
    let ids: Vec<i64> = (1..=22).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    let lcu = source(&mock).await;
    let pause = Duration::from_millis(25);
    let min_gap = pause - Duration::from_millis(5);

    let result = import_history_with(&lcu, &db, &account(), None, pause, &|_| {})
        .await
        .unwrap();

    assert_eq!(result.fetched, 22);
    let hits = mock.hit_log();
    let kinds: Vec<&str> = hits
        .iter()
        .map(|hit| {
            if hit.target.starts_with(QUEUES_PATH) {
                "queues"
            } else if hit.target.starts_with(INDEX_PATH) {
                "index"
            } else if hit.target.starts_with(FULL_PREFIX) {
                "full"
            } else {
                "inne"
            }
        })
        .collect();
    // Kolejki, pierwsza strona indeksu, 20 pełnych meczów, druga strona, dwa ostatnie mecze,
    // trzecia (pusta) strona, która kończy historię.
    assert_eq!(kinds.len(), 26, "{kinds:?}");
    assert_eq!(kinds[0], "queues");
    assert_eq!(kinds[1], "index");
    assert!(kinds[2..22].iter().all(|kind| *kind == "full"), "{kinds:?}");
    assert_eq!(kinds[22], "index");
    assert_eq!(kinds[23..25], ["full", "full"]);
    assert_eq!(kinds[25], "index");
    assert!(
        hits.iter().all(|hit| hit.method.as_str() == "GET"),
        "import wysłał żądanie metodą inną niż GET"
    );
    // Każda para kolejnych żądań (także queues→indeks, indeks→strona, indeks→pełny mecz,
    // pełny mecz→pełny mecz) z pauzą.
    for pair in hits.windows(2) {
        let gap = pair[1].at.duration_since(pair[0].at);
        assert!(
            gap >= min_gap,
            "przerwa {gap:?} za krótka między {:?} a {:?}",
            pair[0].target,
            pair[1].target
        );
    }
}

#[tokio::test]
async fn progress_is_reported_for_each_match() {
    let ids: Vec<i64> = (1..=3).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    let lcu = source(&mock).await;
    let progress = Arc::new(Mutex::new(Vec::new()));
    let sink = progress.clone();

    import_history_with(&lcu, &db, &account(), None, NO_PAUSE, &move |step| {
        sink.lock().unwrap().push(step);
    })
    .await
    .unwrap();

    assert_eq!(
        *progress.lock().unwrap(),
        [
            ImportProgress { done: 1, total: 3 },
            ImportProgress { done: 2, total: 3 },
            ImportProgress { done: 3, total: 3 },
        ]
    );
}

#[tokio::test]
async fn import_stops_with_an_error_when_the_client_rejects_credentials() {
    let ids: Vec<i64> = (1..=3).collect();
    let (mock, db) = mock_with_history(&ids, &["a"]).await;
    let mut creds = Credentials {
        port: mock.port,
        token: mock.token.clone(),
    };
    let lcu = source(&mock).await;
    // Klient uruchomiony ponownie: stare poświadczenia są odrzucane.
    creds.token = "inny-token".into();
    let restarted = LiveSource::open(&creds, ReconnectPolicy::default(), false)
        .await
        .unwrap()
        .0;

    let denied = import_history_with(&restarted, &db, &account(), None, NO_PAUSE, &|_| {}).await;
    assert!(denied.is_err());
    {
        let conn = db.lock().unwrap();
        assert!(!has_match(&conn, 1).unwrap());
    }

    let ok = import_history_with(&lcu, &db, &account(), None, NO_PAUSE, &|_| {})
        .await
        .unwrap();
    assert_eq!(ok.fetched, 3);
}
