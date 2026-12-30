//! Testy wyboru postaci ARAM: skład z sesji wyboru, syntetyczny identyfikator meczu,
//! przejście do prawdziwego meczu i dziennik diagnostyczny [zgłoszenie 19, 20].

use super::*;
use crate::common::{OWNER_SUMMONER_ID, assert_spaced, solo_lobby, time_routes};

use std::sync::atomic::{AtomicUsize, Ordering};

/// Ścieżka sesji wyboru postaci u klienta.
pub(super) const CHAMP_SELECT_PATH: &str = "/lol-champ-select/v1/session";

/// Identyfikator przywoływacza właściciela w próbkach (`current-summoner.json`).
const ME_SUMMONER_ID: i64 = OWNER_SUMMONER_ID as i64;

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
pub(super) fn aram_champ_select(my_pick: i64, ally_picks: [i64; 4]) -> Vec<u8> {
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
pub(super) fn shows_synthetic_pick(now: &Value) -> bool {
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
    time_routes(&mock, &name_routes(), &times).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(42, [91, 17, 23, 51]))
        .await;
    let mut spaced = timing();
    spaced.name_pause = Duration::from_millis(30);
    let harness = start_timing_at(mock, true, spaced, "ChampSelect").await;
    // Nazwy dociąga zadanie w tle — czekamy na karty „Teraz” z nazwami wszystkich dziewięciu
    // pozostałych graczy [W-5].
    harness
        .events
        .first("now", |now| {
            shows_synthetic_pick(now)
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

    let times = times.lock().unwrap().clone();
    assert_eq!(times.len(), 9, "pytania o nazwy pozostałych graczy");
    assert_spaced(&times, Duration::from_millis(24));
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

/// Odpowiedzi klienta dla wyboru po lobby: jak [`aram_routes`] oraz lobby z podaną kolejką
/// i trybem gry — numer kolejki z lobby jest zapamiętywany na wybór postaci (sesja wyboru go
/// nie niesie).
fn lobby_routes(queue_id: i64, game_mode: &str) -> Vec<(String, Vec<u8>)> {
    let mut routes = aram_routes();
    routes.push((
        "/lol-lobby/v2/lobby".to_string(),
        solo_lobby(json!({
            "queueId": queue_id,
            "maxLobbySize": 5,
            "gameMode": game_mode,
        })),
    ));
    routes
}

/// Lobby ARAM: Chaos — kolejka 2400, tryb `KIWI` (para jak w żywym dzienniku zgłoszenia 20).
pub(super) fn aram_routes_after_lobby() -> Vec<(String, Vec<u8>)> {
    lobby_routes(2400, "KIWI")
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
    let mock = MockLcu::start(lobby_routes(420, "CLASSIC")).await;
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
    // W-4: odczyty sesji po zmianie fazy idą w rytmie `session_reload` (nie tyknięcia), więc
    // przerwa dłuższa niż w `timing()` zostawia kilka ponowień na odpowiedź po naprawie sesji.
    let mut pacing = timing();
    pacing.session_reload = Duration::from_millis(150);
    let harness = start_timing_at(mock, true, pacing, "ChampSelect").await;
    let first = harness.events.first("now", shows_synthetic_pick).await;
    let id = first["gameId"].as_i64().unwrap();

    // Gra startuje, a klient jeszcze odpowiada sesją poprzedniego meczu: odczyt jest ponawiany,
    // karty wyboru zostają. Czekamy na odczyt nowej fazy i co najmniej jedno jego powtórzenie.
    let reads = harness.mock.hit_count(SESSION_PATH);
    harness.mock.set_phase("GameStart").await;
    wait_hits(&harness, SESSION_PATH, reads + 2).await;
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
