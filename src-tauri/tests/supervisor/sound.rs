//! Pikacz o znanym graczu w supervisorze: klasyczny wybór i gra, wybór ARAM po Riot ID
//! oraz cisza przy wyłączonym ustawieniu.

use super::*;
use crate::aram::{CHAMP_SELECT_PATH, aram_champ_select};
use crate::common::lobby_body;
use dejavu_queue_lib::model::MatchPlayerRecord;

/// Trasy klienta dla klasycznego wyboru i gry: wspólne z lobby plus lista kolejek.
fn classic_routes() -> Vec<(String, Vec<u8>)> {
    let mut routes = base_routes();
    routes.push((
        "/lol-game-queues/v1/queues".to_string(),
        br#"[{"id":2400,"description":"ARAM: Chaos","mapId":12}]"#.to_vec(),
    ));
    routes
}

/// Gracz zapisanego wcześniej meczu.
fn known_player(
    puuid: &str,
    team: i64,
    is_owner: bool,
    game_name: Option<&str>,
    tag_line: Option<&str>,
) -> MatchPlayerRecord {
    MatchPlayerRecord {
        puuid: puuid.into(),
        game_name: game_name.map(str::to_string),
        tag_line: tag_line.map(str::to_string),
        team,
        is_owner,
        champion_id: 0,
        kills: None,
        deaths: None,
        assists: None,
        win: None,
        spell1_id: None,
        spell2_id: None,
        perks: None,
        perk_primary_style: None,
        perk_sub_style: None,
        stats_json: None,
    }
}

/// Właściciel konta w zapisanym wcześniej meczu.
fn owner() -> MatchPlayerRecord {
    known_player(ME, 100, true, None, None)
}

/// Stary, pełny mecz konta `ME` z podanymi graczami.
fn past_game(game_id: i64, players: Vec<MatchPlayerRecord>) -> MatchRecord {
    MatchRecord {
        game_id,
        account_puuid: ME.into(),
        created_at_ms: 1_000,
        duration_s: Some(1_500),
        queue_id: 450,
        queue_name: "ARAM".into(),
        map_id: 12,
        owner_team: 100,
        owner_win: Some(true),
        game_version: Some("16.24.1".into()),
        stats_fetched: true,
        players,
    }
}

/// Czeka do 8 s, aż nagrany odtwarzacz wykona co najmniej `count` dźwięków.
async fn wait_sound(sound: &RecordingSound, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while sound.count() < count {
        assert!(
            Instant::now() < deadline,
            "za mało dźwięków: {} (oczekiwano co najmniej {count})",
            sound.count()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Stary mecz 999 z osobą z lobby (1006), znanym sojusznikiem (1008) i dwoma znanymi wrogami
/// (1011, 1012) — identyfikatory z próbki sesji (`fixture-puuid-*`).
fn seed_classic_known_players(db: &Db) {
    let record = past_game(
        999,
        vec![
            owner(),
            known_player("fixture-puuid-12", 100, false, Some("Gracz0"), Some("EUNE")),
            known_player("fixture-puuid-14", 100, false, Some("Gracz2"), Some("EUNE")),
            known_player("fixture-puuid-16", 200, false, Some("Gracz4"), Some("EUNE")),
            known_player("fixture-puuid-17", 200, false, Some("Gracz5"), Some("EUNE")),
        ],
    );
    upsert_full(&db.lock().unwrap(), &record).unwrap();
}

/// Wybór w grze (`InProgress`) ma niezerowe postacie wrogów — odróżnia „Teraz” gry od wyboru.
fn in_progress_now(now: &Value) -> bool {
    now["gameId"] == json!(NEW_GAME)
        && now["enemies"].as_array().is_some_and(|enemies| {
            enemies.len() == 5
                && enemies.iter().all(|player| {
                    player["championId"]
                        .as_i64()
                        .is_some_and(|champion| champion > 0)
                })
        })
}

#[tokio::test]
async fn known_allies_and_enemies_beep_once_with_the_lobby_left_out() {
    let mock = MockLcu::start(classic_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006, 1007])).await;
    let harness = prepare_start_with_sound(mock, true, timing(), "Lobby", true, |db| {
        seed_classic_known_players(db);
    })
    .await;
    assert!(harness.sound_on.load(Ordering::Relaxed));

    // Lobby z trzema członkami: użytkownik i dwie osoby (1006, 1007) trafiają do wykluczenia.
    harness
        .events
        .first("lobby", |view| {
            view["members"]
                .as_array()
                .is_some_and(|members| members.len() == 3)
        })
        .await;

    // Klasyczny wybór postaci: pika tylko znany sojusznik 1008 spoza lobby; 1006 z lobby
    // i znani wrogowie 1011/1012 w wyborze — cisza.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    wait_sound(&harness.sound, 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        harness.sound.count(),
        1,
        "znany sojusznik spoza lobby pika dokładnie raz"
    );

    // Gra: dwóch znanych wrogów (1011 i 1012) daje jeden zbiorczy dźwięk; sojusznik 1008
    // z wyboru nie powtarza.
    let seen = harness.events.matching("now", &in_progress_now).len();
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    harness.events.wait("now", seen, in_progress_now).await;
    wait_sound(&harness.sound, 2).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        harness.sound.count(),
        2,
        "dwóch znanych wrogów = jeden zbiorczy dźwięk"
    );
    harness.task.abort();
}

#[tokio::test]
async fn aram_pick_beeps_for_a_known_ally_matched_by_riot_id() {
    // Wybór ARAM: brak sesji gameflow (404), tylko konto i nazwy przywoływaczy.
    let mut routes = name_routes();
    routes.push((ME_PATH.to_string(), fixture("current-summoner.json")));
    let mock = MockLcu::start(routes).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let harness = prepare_start_with_sound(mock, true, timing(), "ChampSelect", true, |db| {
        let record = past_game(
            999,
            vec![
                owner(),
                known_player("fixture-puuid-12", 100, false, Some("Gracz0"), Some("EUNE")),
            ],
        );
        upsert_full(&db.lock().unwrap(), &record).unwrap();
    })
    .await;

    // Zaciemnione puuid w wyborze ARAM: dopasowanie po Riot ID Gracz0#EUNE po dojściu nazw;
    // odświeżanie wyboru nie powtarza dźwięku.
    wait_sound(&harness.sound, 1).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(harness.sound.count(), 1);
    harness.task.abort();
}

#[tokio::test]
async fn the_beep_is_silent_when_the_setting_is_off() {
    let mock = MockLcu::start(classic_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006, 1007])).await;
    let harness = prepare_start(mock, true, timing(), "Lobby", |db| {
        seed_classic_known_players(db);
    })
    .await;
    assert!(!harness.sound_on.load(Ordering::Relaxed));

    harness
        .events
        .first("lobby", |view| {
            view["members"]
                .as_array()
                .is_some_and(|members| members.len() == 3)
        })
        .await;

    // Ten sam przebieg co w teście 1: znany sojusznik w wyborze i znani wrogowie w grze,
    // a mimo to żaden dźwięk nie wychodzi.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    let seen = harness.events.matching("now", &in_progress_now).len();
    harness
        .mock
        .set(SESSION_PATH, new_game_session("InProgress"))
        .await;
    harness.mock.set_phase("InProgress").await;
    harness.events.wait("now", seen, in_progress_now).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        harness.sound.count(),
        0,
        "wyłączone ustawienie nie odtwarza dźwięku"
    );
    harness.task.abort();
}
