//! Areny: znacznik `arena` w widoku „Teraz” i tria użytkownika jako sojusznicy po meczu
//! [zgłoszenie 12, pkt 8; D17, D18].

use super::*;

/// Identyfikator meczu Areny w testach (nie koliduje z meczami z próbek).
const ARENA_GAME: i64 = 4_100_000_001;

/// `puuid` gracza Areny o danym numerze miejsca (`0` to użytkownik).
fn arena_puuid(index: i64) -> String {
    if index == 0 {
        ME.to_string()
    } else {
        format!("arena-puuid-{index}")
    }
}

/// Sesja Areny w kształcie klienta: tryb gry z parametru, kolejka z parametru, wszyscy gracze
/// na pierwszej liście (`teamOne`), druga pusta — klient nie dzieli Areny na drużyny [D18].
fn arena_session(queue_id: i64, game_mode: &str, queue_name: &str, phase: &str) -> Vec<u8> {
    let team_one: Vec<Value> = (0..18_i64)
        .map(|index| {
            json!({
                "puuid": arena_puuid(index),
                "summonerId": if index == 0 { 1005 } else { 2000 + index },
                "championId": 0,
            })
        })
        .collect();
    serde_json::to_vec(&json!({
        "phase": phase,
        "gameData": {
            "gameId": ARENA_GAME,
            "gameMode": game_mode,
            "queue": { "id": queue_id, "description": queue_name, "mapId": 30 },
            "teamOne": team_one,
            "teamTwo": [],
        }
    }))
    .unwrap()
}

/// Pełny mecz Areny: sześć trii po trzy osoby (`playerSubteamId` 1–6), pierwsza tria należy
/// do użytkownika (miejsce 0) i jego dwóch partnerów (miejsca 1 i 2). Tria 1–3 wygrywają,
/// tria 4–6 przegrywają — wynik każdej osoby jest w jej własnych statystykach.
fn arena_full_match() -> Vec<u8> {
    let mut identities = Vec::new();
    let mut participants = Vec::new();
    for index in 0..18_i64 {
        let participant_id = index + 1;
        let subteam = index / 3 + 1;
        let won = subteam <= 3;
        identities.push(json!({
            "participantId": participant_id,
            "player": {
                "puuid": arena_puuid(index),
                "gameName": format!("Arena{index}"),
                "tagLine": "EUNE",
            },
        }));
        participants.push(json!({
            "participantId": participant_id,
            "championId": 1 + index,
            "spell1Id": 4,
            "spell2Id": 6,
            "teamId": if won { 100 } else { 200 },
            "stats": {
                "kills": index,
                "deaths": 1,
                "assists": 2,
                "win": won,
                "playerSubteamId": subteam,
            },
        }));
    }
    serde_json::to_vec(&json!({
        "gameId": ARENA_GAME,
        "gameCreation": 1_700_000_000_000_i64,
        "gameDuration": 900,
        "gameVersion": "16.24.1",
        "queueId": 1700,
        "mapId": 30,
        "participantIdentities": identities,
        "participants": participants,
        "teams": [{ "teamId": 100, "win": "Win" }, { "teamId": 0, "win": "Fail" }],
    }))
    .unwrap()
}

/// `NowView.arena`: Arena to kolejka 1700 albo 1710 (także gdy klient nie podał trybu `CHERRY`),
/// a zwykły ARAM takiego znacznika nie dostaje [design §5.7].
#[tokio::test]
async fn an_arena_pick_is_marked_in_the_now_view() {
    for (queue_id, game_mode, queue_name, expected) in [
        (1700, "", "Arena", true),
        (1710, "CHERRY", "Arena", true),
        (1700, "ARAM", "Arena", true),
        (450, "ARAM", "ARAM", false),
    ] {
        let mock = MockLcu::start(base_routes()).await;
        mock.set(
            SESSION_PATH,
            arena_session(queue_id, game_mode, queue_name, "ChampSelect"),
        )
        .await;
        let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;

        let now = harness
            .events
            .first("now", |now| now["gameId"] == json!(ARENA_GAME))
            .await;
        assert_eq!(
            now["arena"],
            json!(expected),
            "kolejka {queue_id}, tryb {game_mode}: {now}"
        );
        assert_eq!(now["me"]["puuid"], json!(ME));
        let allies = now["allies"].as_array().expect("sojusznicy");
        let enemies = now["enemies"].as_array().expect("przeciwnicy");
        if expected {
            // W Arenie klient nie dzieli graczy na drużyny: w trakcie meczu tylko użytkownik
            // jest swoim sojusznikiem, pozostali czekają po stronie przeciwników.
            assert!(allies.is_empty(), "sojusznicy Areny: {now}");
            assert_eq!(enemies.len(), 17, "przeciwnicy Areny: {now}");
        } else {
            assert_eq!((allies.len(), enemies.len()), (17, 0), "{now}");
        }
        harness.task.abort();
    }
}

/// Pełny mecz Areny: po meczu „Koniec gry” pokazuje dwóch partnerów z trii użytkownika wśród
/// sojuszników (nie całą połowę lobby), a wynik każdego gracza pochodzi z jego trii [D18].
#[tokio::test]
async fn an_arena_match_shows_the_owner_trio_as_allies_after_the_game() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(
        SESSION_PATH,
        arena_session(1700, "CHERRY", "Arena", "ChampSelect"),
    )
    .await;
    mock.set(
        &format!("/lol-match-history/v1/games/{ARENA_GAME}"),
        arena_full_match(),
    )
    .await;
    let harness = start_timing_at(mock, true, timing(), "ChampSelect").await;
    let now = harness
        .events
        .first("now", |now| now["gameId"] == json!(ARENA_GAME))
        .await;
    assert_eq!(now["arena"], json!(true));

    for phase in ["GameStart", "InProgress", "EndOfGame"] {
        harness
            .mock
            .set(SESSION_PATH, arena_session(1700, "CHERRY", "Arena", phase))
            .await;
        harness.mock.set_phase(phase).await;
    }

    let postgame = harness
        .events
        .first("postgame", |view| {
            view["gameId"] == json!(ARENA_GAME)
                && view["players"]
                    .as_array()
                    .is_some_and(|players| players.iter().all(|player| !player["kills"].is_null()))
        })
        .await;
    assert_eq!(postgame["queueName"], json!("Arena"));
    let players = postgame["players"].as_array().expect("karty graczy");
    assert_eq!(players.len(), 17);
    let allies: Vec<&str> = players
        .iter()
        .filter(|player| player["isAlly"] == json!(true))
        .map(|player| player["puuid"].as_str().expect("puuid"))
        .collect();
    assert_eq!(
        allies,
        ["arena-puuid-1", "arena-puuid-2"],
        "partnerzy z trii użytkownika są sojusznikami: {postgame}"
    );
    // Wynik każdego gracza z jego własnej trii: użytkownik i partnerzy wygrywają, a przeciwnik
    // z przegranej trii ma własny wynik — nie wynik użytkownika.
    assert_eq!(postgame["me"]["win"], json!(true));
    for partner in players
        .iter()
        .filter(|player| player["puuid"] == json!("arena-puuid-1"))
    {
        assert_eq!(partner["win"], json!(true), "{partner}");
    }
    let rival = players
        .iter()
        .find(|player| player["puuid"] == json!("arena-puuid-9"))
        .expect("przeciwnik z trii 4");
    assert_eq!(rival["isAlly"], json!(false));
    assert_eq!(rival["win"], json!(false));

    let record = wait_saved(&harness.db, ARENA_GAME, |record| record.stats_fetched).await;
    assert_eq!((record.owner_team, record.owner_win), (1, Some(true)));
    assert_eq!(record.players.len(), 18);
    harness.task.abort();
}
