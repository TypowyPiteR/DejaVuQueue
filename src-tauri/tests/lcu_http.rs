//! Klient HTTP lokalnego API klienta League, testowany na serwerze udającym klienta.

mod common;

use common::{MockLcu, fixture};
use dejavu_queue_lib::error::{AppError, LcuError};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::http::LcuClient;
use dejavu_queue_lib::lcu::raw::{
    ChampSelectSession, CurrentSummoner, FullMatch, GameflowSession, IndexGame, Lobby, MatchIndex,
    QueueInfo, Summoner, TeamPlayer,
};

const PHASE_PATH: &str = "/lol-gameflow/v1/gameflow-phase";

fn client(port: u16, token: &str) -> LcuClient {
    LcuClient::new(&Credentials {
        port,
        token: token.to_string(),
    })
    .expect("klient LCU")
}

#[tokio::test]
async fn get_json_parses_fixture() {
    let mock = MockLcu::start(vec![(PHASE_PATH.to_string(), fixture("phase.json"))]).await;

    let phase: String = client(mock.port, &mock.token)
        .get_json(PHASE_PATH)
        .await
        .expect("faza gry");

    assert_eq!(phase, "None");
    assert_eq!(mock.targets(), [PHASE_PATH]);
    // Odczyt klienta to wyłącznie `GET` — żadnej zapisowej metody.
    assert_eq!(mock.methods(), ["GET"]);
}

#[tokio::test]
async fn api_methods_request_expected_paths() {
    let mock = MockLcu::start(vec![
        (PHASE_PATH.to_string(), fixture("phase.json")),
        (
            "/lol-gameflow/v1/session".to_string(),
            fixture("session.json"),
        ),
        (
            "/lol-summoner/v1/current-summoner".to_string(),
            fixture("current-summoner.json"),
        ),
        (
            "/lol-summoner/v1/summoners/1006".to_string(),
            fixture("current-summoner.json"),
        ),
        (
            "/lol-match-history/v1/products/lol/current-summoner/matches".to_string(),
            fixture("match-index.json"),
        ),
        (
            "/lol-match-history/v1/games/3000000006".to_string(),
            fixture("full-match.json"),
        ),
        (
            "/lol-game-queues/v1/queues".to_string(),
            fixture("queues.json"),
        ),
    ])
    .await;
    let client = client(mock.port, &mock.token);

    client.phase().await.expect("phase");
    client.session().await.expect("session");
    client.current_summoner().await.expect("current_summoner");
    client.summoner(1006).await.expect("summoner");
    client.match_index(0, 5).await.expect("match_index");
    client.full_match(3_000_000_006).await.expect("full_match");
    client.queues().await.expect("queues");

    assert_eq!(
        mock.targets(),
        [
            PHASE_PATH,
            "/lol-gameflow/v1/session",
            "/lol-summoner/v1/current-summoner",
            "/lol-summoner/v1/summoners/1006",
            "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=5",
            "/lol-match-history/v1/games/3000000006",
            "/lol-game-queues/v1/queues",
        ]
    );
    assert!(
        mock.methods().iter().all(|method| method.as_str() == "GET"),
        "odczyt klienta wysłał metodę inną niż GET: {:?}",
        mock.methods()
    );
}

#[tokio::test]
async fn wrong_token_is_unauthorized() {
    let mock = MockLcu::start(vec![(PHASE_PATH.to_string(), br#""Lobby""#.to_vec())]).await;

    let error = client(mock.port, "zly-token")
        .get_json::<serde_json::Value>(PHASE_PATH)
        .await
        .expect_err("błędny token");

    assert!(matches!(error, AppError::Lcu(LcuError::Unauthorized)));
}

#[tokio::test]
async fn missing_endpoint_is_not_found() {
    let mock = MockLcu::start(vec![]).await;

    let error = client(mock.port, &mock.token)
        .get_json::<serde_json::Value>(PHASE_PATH)
        .await
        .expect_err("brak trasy");

    assert!(matches!(error, AppError::Lcu(LcuError::NotFound)));
}

#[tokio::test]
async fn unreachable_client_is_transport_error() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("wolny port");
        listener.local_addr().expect("adres lokalny").port()
    };

    let error = client(port, "token")
        .get_json::<serde_json::Value>(PHASE_PATH)
        .await
        .expect_err("nic nie nasłuchuje");

    assert!(matches!(error, AppError::Lcu(LcuError::Transport(_))));
}

#[tokio::test]
async fn get_bytes_returns_raw_body() {
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let path = "/lol-game-data/assets/v1/champion-icons/4.png";
    let mock = MockLcu::start(vec![(path.to_string(), png.to_vec())]).await;

    let bytes = client(mock.port, &mock.token)
        .get_bytes(path)
        .await
        .expect("ikona");

    assert_eq!(bytes, png);
}

#[test]
fn each_fixture_deserializes() {
    let phase: String = serde_json::from_slice(&fixture("phase.json")).unwrap();
    assert_eq!(phase, "None");
    let session: GameflowSession = serde_json::from_slice(&fixture("session.json")).unwrap();
    assert_eq!(session.phase, "Lobby");
    let summoner: CurrentSummoner =
        serde_json::from_slice(&fixture("current-summoner.json")).unwrap();
    assert_eq!(summoner.puuid, "fixture-puuid-4");
    assert_eq!(summoner.summoner_id, 1005);
    let index: MatchIndex = serde_json::from_slice(&fixture("match-index.json")).unwrap();
    assert_eq!(index.games.len(), 6);
    let full: FullMatch = serde_json::from_slice(&fixture("full-match.json")).unwrap();
    assert_eq!(full.participants.len(), 10);
    let queues: Vec<QueueInfo> = serde_json::from_slice(&fixture("queues.json")).unwrap();
    assert_eq!(queues.len(), 7);
    let lobby: Lobby = serde_json::from_slice(&fixture("lobby.json")).unwrap();
    assert_eq!(lobby.members.len(), 4);
    let select: ChampSelectSession = serde_json::from_slice(&fixture("champ-select.json")).unwrap();
    assert_eq!((select.my_team.len(), select.their_team.len()), (5, 5));
}

#[test]
fn lobby_fixture_maps_members_and_game_config() {
    let lobby: Lobby = serde_json::from_slice(&fixture("lobby.json")).unwrap();

    assert_eq!(lobby.local_member.summoner_id, 1005);
    assert_eq!(lobby.local_member.puuid, "fixture-puuid-4");
    assert_eq!(lobby.local_member.summoner_icon_id, 29);
    assert_eq!(
        (
            lobby.game_config.queue_id,
            lobby.game_config.max_lobby_size,
            lobby.game_config.game_mode.as_str()
        ),
        (2400, 5, "KIWI")
    );
    let bot = &lobby.members[2];
    assert!(bot.is_bot && bot.puuid.is_empty());
    let spectator = &lobby.members[3];
    assert!(spectator.is_spectator && spectator.summoner_id == 1099);
    // Poświadczenia czatu z odpowiedzi klienta nie są nigdzie trzymane.
    let debug = format!("{lobby:?}");
    assert!(!debug.contains("fixture-jwt"), "{debug}");
    assert!(!debug.contains("fixture-chat-password"), "{debug}");
}

#[test]
fn champ_select_fixture_maps_the_aram_shape() {
    let select: ChampSelectSession = serde_json::from_slice(&fixture("champ-select.json")).unwrap();

    assert_eq!(select.local_player_cell_id, Some(3));
    let mine = &select.my_team[3];
    assert_eq!(
        (mine.cell_id, mine.summoner_id, mine.champion_id),
        (3, 1005, 42)
    );
    // Przeciwnicy nie mają jeszcze przydzielonych postaci.
    assert!(
        select
            .their_team
            .iter()
            .all(|player| player.champion_id == 0)
    );
    // Komórki powtarzają się po obu stronach (0–4 w każdej drużynie).
    assert_eq!(
        select
            .their_team
            .iter()
            .map(|player| player.cell_id)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
}

#[test]
fn session_after_game_still_has_game_id() {
    let session: GameflowSession = serde_json::from_slice(&fixture("session.json")).unwrap();

    assert_eq!(session.game_data.game_id, 3_000_000_006);
    assert_eq!(session.game_data.queue.description, "ARAM: Chaos");
    assert_eq!(session.game_data.team_one.len(), 5);
    assert_eq!(session.game_data.team_two.len(), 5);
}

#[test]
fn match_index_reads_nested_games_page() {
    let index: MatchIndex = serde_json::from_slice(&fixture("match-index.json")).unwrap();
    let first = &index.games[0];

    assert_eq!(index.game_count, 6);
    assert_eq!(first.game_id, 3_000_000_006);
    assert_eq!(first.created_at_ms, 1_797_885_469_907);
    assert_eq!(first.duration_s, 1188);
    assert_eq!(
        (first.queue_id, first.map_id, first.game_mode.as_str()),
        (2400, 12, "KIWI")
    );
}

#[test]
fn full_match_links_participants_to_identities() {
    let full: FullMatch = serde_json::from_slice(&fixture("full-match.json")).unwrap();
    let first = &full.participants[0];
    let identity = full
        .participant_identities
        .iter()
        .find(|identity| identity.participant_id == first.participant_id)
        .expect("tożsamość uczestnika");

    assert_eq!(
        (full.game_id, full.queue_id, full.map_id),
        (3_000_000_006, 2400, 12)
    );
    assert_eq!(full.game_duration, 1188);
    assert_eq!(full.game_creation, 1_797_885_469_907);
    assert_eq!(
        full.teams
            .iter()
            .map(|team| team.win.as_str())
            .collect::<Vec<_>>(),
        ["Fail", "Win"]
    );
    assert_eq!(identity.player.puuid, "fixture-puuid-9");
    assert_eq!(first.stats["kills"].as_i64(), Some(17));
    assert_eq!(first.stats["win"].as_bool(), Some(false));
    assert_eq!(first.stats["item0"].as_i64(), Some(6676));
}

#[test]
fn durations_given_as_fractions_are_rounded() {
    let game: IndexGame = serde_json::from_value(serde_json::json!({
        "gameId": 1, "gameCreation": 2, "gameDuration": 1188.7, "queueId": 450
    }))
    .unwrap();

    assert_eq!(game.duration_s, 1189);
}

#[test]
fn missing_fields_default_so_bots_and_early_games_parse() {
    let player: TeamPlayer = serde_json::from_str("{}").unwrap();
    assert_eq!(player, TeamPlayer::default());
    assert_eq!(player.puuid, "");

    let session: GameflowSession = serde_json::from_str(r#"{"phase":"ChampSelect"}"#).unwrap();
    assert_eq!(session.phase, "ChampSelect");
    assert_eq!(session.game_data.game_id, 0);

    let queue: QueueInfo =
        serde_json::from_str(r#"{"id":450,"description":"ARAM","mapId":12}"#).unwrap();
    assert_eq!(queue.map_id, 12);

    let summoner: Summoner =
        serde_json::from_str(r#"{"puuid":"p","gameName":"N","tagLine":"T"}"#).unwrap();
    assert_eq!(
        (summoner.puuid.as_str(), summoner.game_name.as_str()),
        ("p", "N")
    );
}
