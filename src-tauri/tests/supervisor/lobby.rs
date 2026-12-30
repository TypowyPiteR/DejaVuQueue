//! Ekran lobby na serwerze udającym klienta League (spec 2026-12-25: płynne przejścia za klientem).

use super::*;
use crate::aram::{
    CHAMP_SELECT_PATH, aram_champ_select, aram_routes_after_lobby, shows_synthetic_pick,
};
use crate::common::{assert_spaced, lobby_body, retry_timing, solo_lobby, time_routes};

const LOBBY_PATH: &str = "/lol-lobby/v2/lobby";
const QUEUES_PATH: &str = "/lol-game-queues/v1/queues";
const LOBBY_EVENT: &str = r#"{"uri":"/lol-lobby/v2/lobby","eventType":"Update","data":{}}"#;

/// Pytania o nazwy osób lobby idą z przerwą — nie jednym ciągiem; liczba pytań nie przekracza
/// liczby pozostałych osób w lobby.
#[tokio::test]
async fn lobby_name_lookups_are_spaced_and_bounded() {
    let times = Arc::new(Mutex::new(Vec::<Instant>::new()));
    let mut routes = base_routes();
    routes.retain(|(path, _)| !path.starts_with("/lol-summoner/v1/summoners/"));
    routes.push((
        QUEUES_PATH.to_string(),
        br#"[{"id":2400,"description":"ARAM: Chaos","mapId":12}]"#.to_vec(),
    ));
    let mock = MockLcu::start(routes).await;
    let members = [1006, 1007, 1008, 1009];
    let routes: Vec<(String, Vec<u8>)> = name_routes()
        .into_iter()
        .filter(|(path, _)| members.iter().any(|id| path.ends_with(&id.to_string())))
        .collect();
    time_routes(&mock, &routes, &times).await;
    mock.set(LOBBY_PATH, lobby_body(&members)).await;
    let mut spaced = timing();
    spaced.name_pause = Duration::from_millis(30);
    let harness = start_timing_at(mock, true, spaced, "Lobby").await;
    // Nazwy dociąga zadanie w tle — czekamy na obraz lobby z wszystkimi nazwami [W-5].
    harness
        .events
        .first("lobby", |view| {
            view["members"].as_array().is_some_and(|members| {
                members.len() == 5
                    && members.iter().skip(1).all(|member| {
                        member["gameName"]
                            .as_str()
                            .is_some_and(|name| !name.is_empty())
                    })
            })
        })
        .await;

    let times = times.lock().unwrap().clone();
    assert_eq!(times.len(), 4, "pytania o nazwy pozostałych osób lobby");
    assert_spaced(&times, Duration::from_millis(24));
    assert!(
        harness.mock.hit_count("/lol-summoner/v1/summoners/") <= 4,
        "pytania o nazwy ponad lobby"
    );
    harness.task.abort();
}

/// Lobby klienta jest pokazywane na ekranie: użytkownik pierwszy, pozostali z nazwami i historią
/// z bazy; boty i widzowie pomijani, poświadczenia z odpowiedzi klienta nie trafiają do payloadu.
#[tokio::test]
async fn the_lobby_is_shown_with_its_members() {
    use dejavu_queue_lib::lcu::raw::FullMatch;

    let mut routes = base_routes();
    routes.push((
        QUEUES_PATH.to_string(),
        br#"[{"id":2400,"description":"ARAM: Chaos","mapId":12}]"#.to_vec(),
    ));
    let mock = MockLcu::start(routes).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006, 1014])).await;
    let full: FullMatch = serde_json::from_slice(&full_match_for(77)).unwrap();
    let harness = prepare_start(mock, true, timing(), "Lobby", |db| {
        dejavu_queue_lib::matches::save_full_match(db, 77, &full, ME, "").unwrap();
    })
    .await;

    // Nazwy pozostałych osób dociąga zadanie w tle — czekamy na obraz lobby z nazwami [W-5].
    let lobby = harness
        .events
        .first("lobby", |view| {
            view["members"].as_array().is_some_and(|members| {
                members.len() == 3
                    && members.get(1).is_some_and(|m| m["gameName"] == "Gracz0")
                    && members.get(2).is_some_and(|m| m["gameName"] == "Gracz7")
            })
        })
        .await;

    // Para 2400 + KIWI (ARAM: Chaos) z fixture; krótka nazwa kolejki 2400 to „Chaos”.
    assert_eq!(
        (lobby["queueName"].as_str(), lobby["capacity"].as_i64()),
        (Some("Chaos"), Some(5))
    );
    let members = lobby["members"].as_array().unwrap();
    assert_eq!(
        (members[0]["isMe"].as_bool(), members[0]["puuid"].as_str()),
        (Some(true), Some(ME))
    );
    // Pierwsze spotkanie: sama nazwa. Gracz z próbki pełnego meczu ma wspólną historię.
    assert_eq!(members[1]["gameName"], json!("Gracz0"));
    assert!(members[1]["summary"].is_null());
    assert_eq!(members[2]["gameName"], json!("Gracz7"));
    assert_eq!(members[2]["iconId"], json!(29));
    assert_eq!(members[2]["summary"]["matches"], json!(1));
    assert_eq!(members[2]["lastMatch"]["gameId"], json!(77));
    // Bot, widz i człowiek bez `puuid` (nie bot ani widz) są pomijani — filtr nie może opierać
    // się tylko na `isBot`/`isSpectator`.
    assert!(
        members
            .iter()
            .all(|member| member["puuid"] != json!("")
                && member["puuid"] != json!("spectator-puuid")),
        "osoba bez puuid albo widz w lobby: {members:?}"
    );
    assert!(
        !lobby.to_string().contains("SECRET"),
        "poświadczenia z odpowiedzi klienta trafiły do payloadu: {lobby}"
    );
    harness.task.abort();
}

/// Seria zdarzeń lobby (ktoś wchodzi i wychodzi) nie zamienia się w serię żądań: pierwszy odczyt
/// po zdarzeniu, a każdy następny najwcześniej po przerwie.
#[tokio::test]
async fn lobby_reads_keep_a_pause() {
    // Długa przerwa między odczytami (400 ms przy tyknięciu 40 ms): pomiar nie zależy od tempa
    // odpowiedzi serwera-atrapy — liczy się, czy odczyty czekają na przerwę i idą po tyknięciach.
    let mut timing = timing();
    timing.session_reload = Duration::from_millis(400);
    let (pause, tick) = (timing.session_reload, timing.tick);
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing, "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    tokio::time::sleep(pause + Duration::from_millis(20)).await;
    let before = harness.mock.hit_count(LOBBY_PATH);

    let sender = harness.mock.sender();
    for _ in 0..8 {
        sender.send(LOBBY_EVENT).await;
    }
    wait_hits(&harness, LOBBY_PATH, before + 1).await;
    // Przez czas przerwy żadne z pozostałych siedmiu zdarzeń nie daje odczytu.
    tokio::time::sleep(tick * 5).await;
    assert_eq!(
        harness.mock.hit_count(LOBBY_PATH),
        before + 1,
        "zdarzenia w czasie przerwy dały odczyty bez czekania"
    );

    // Po przerwie umówiony odczyt następuje — jeden.
    wait_hits(&harness, LOBBY_PATH, before + 2).await;
    assert!(
        harness.mock.hit_count(LOBBY_PATH) <= before + 2,
        "po przerwie przyszło więcej odczytów niż jeden"
    );
    harness.task.abort();
}

/// Klient mówi „Lobby”, a lobby jeszcze nie istnieje (404): ekran zostaje bez lobby, a lobby jest
/// czytane od nowa, gdy klient je stworzy.
#[tokio::test]
async fn a_missing_lobby_leaves_the_screen_empty_and_is_asked_again() {
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    assert_eq!(harness.events.count("lobby"), 0);

    harness.mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    harness.mock.sender().send(LOBBY_EVENT).await;
    let lobby = harness.events.first("lobby", |view| !view.is_null()).await;
    assert_eq!(lobby["members"].as_array().unwrap().len(), 2);
    harness.task.abort();
}

/// Dane lobby zostają na ekranie przez wybór postaci i ekran ładowania (karty meczu zastępują je
/// bez mignięcia czekania), a znikają, gdy faza przestaje być przedgrą meczu.
#[tokio::test]
async fn the_lobby_stays_until_the_match_cards_and_leaves_after_the_game() {
    let mut routes = base_routes();
    routes.push((FULL_MATCH_PATH.to_string(), full_match_for(NEW_GAME)));
    let mock = MockLcu::start(routes).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    mock.set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness.events.first("lobby", |view| !view.is_null()).await;

    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;
    let reads = harness.mock.hit_count(LOBBY_PATH);
    tokio::time::sleep(timing().tick * 4).await;
    assert_eq!(
        harness.mock.hit_count(LOBBY_PATH),
        reads,
        "w wyborze postaci lobby jest dalej czytane"
    );
    assert!(
        harness
            .events
            .matching("lobby", &|view: &Value| view.is_null())
            .is_empty(),
        "dane lobby zniknęły, zanim przyszły karty meczu"
    );

    // Ekran ładowania (GameStart) też ich nie czyści.
    harness.mock.set_phase("GameStart").await;
    tokio::time::sleep(timing().tick * 2).await;
    assert!(
        harness
            .events
            .matching("lobby", &|view: &Value| view.is_null())
            .is_empty(),
        "ekran ładowania wyczyścił dane lobby"
    );

    harness.mock.set_phase("EndOfGame").await;
    harness.events.first("lobby", |view| view.is_null()).await;
    harness.task.abort();
}

/// Klient znika w lobby: danych nie ma na ekranie klienta wyłączonego; gdy klient wraca, lobby
/// jest czytane od nowa i pokazywane [follow-the-client §6].
#[tokio::test]
async fn the_lobby_leaves_with_the_client_and_is_read_again_when_it_returns() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness.events.first("lobby", |view| !view.is_null()).await;

    *harness.creds.lock().unwrap() = None;

    harness.events.first("lobby", |view| view.is_null()).await;
    let reads = harness.mock.hit_count(LOBBY_PATH);
    let shown = harness
        .events
        .matching("lobby", &|view: &Value| !view.is_null())
        .len();

    // Klient wraca z tym samym lobby: odczyt idzie od nowa, a obraz wraca na ekran.
    *harness.creds.lock().unwrap() = Some(Credentials {
        port: harness.mock.port,
        token: harness.mock.token.clone(),
    });
    let lobby = harness
        .events
        .wait("lobby", shown, |view| !view.is_null())
        .await;
    assert_eq!(lobby["members"].as_array().unwrap().len(), 2);
    wait_hits(&harness, LOBBY_PATH, reads + 1).await;
    harness.task.abort();
}

/// Bez gniazda zdarzeń lobby jest odpytywane co dwa tyknięcia — zmiana składu dociera bez
/// zdarzenia, a odczyty nie są ani rzadsze (co cztery tyknięcia), ani częstsze.
#[tokio::test]
async fn the_lobby_is_read_every_two_ticks_without_a_socket() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, false, timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;

    // Tyknięcia liczone po odczytach fazy: tryb bez gniazda odpytuje fazę raz na tyknięcie,
    // więc okno nie zależy od tempa runnera.
    let phase_before = harness.mock.hit_count(PHASE_PATH);
    wait_hits(&harness, PHASE_PATH, phase_before + 16).await;
    let slow = harness.mock.hit_count(LOBBY_PATH) - 1usize;
    // Oczekiwane osiem odczytów (co dwa tyknięcia z 16); 7–9 mieści spóźnienie odczytu tej
    // samej tyknięcia, a kod czytający co cztery tyknięcia dałby najwyżej pięć.
    assert!(
        (7..=9).contains(&slow),
        "odczyty lobby bez gniazda w 16 tyknięciach: {slow} (oczekiwane 8)"
    );

    harness
        .mock
        .set(LOBBY_PATH, lobby_body(&[1006, 1007]))
        .await;
    let lobby = harness
        .events
        .first("lobby", |view| {
            view["members"].as_array().is_some_and(|members| {
                members.len() == 3 && members.get(2).is_some_and(|m| m["gameName"] == "Gracz1")
            })
        })
        .await;
    assert_eq!(lobby["members"][2]["gameName"], json!("Gracz1"));
    harness.task.abort();
}

/// Po „Koniec gry” powrót klienta do lobby kończy ten ekran od razu [zgłoszenie 22]: „Teraz”
/// pokazuje lobby, które klient ma w tej fazie — bez czekania na czas bezczynności.
#[tokio::test]
async fn the_postgame_screen_leaves_to_the_lobby_that_exists_then() {
    let routes = vec![(LOBBY_PATH.to_string(), lobby_body(&[1006]))];
    // Czas bezczynności praktycznie nie upływa: wyjście z „Koniec gry” może dać tylko faza Lobby.
    let harness = postgame_with(Duration::from_secs(3600), Vec::new(), routes).await;
    let left = |state: &Value| {
        state["view"] == "now" && state["gameId"].is_null() && state["phase"] == "Lobby"
    };
    // Stan sprzed gry też był „Teraz” w fazie `Lobby`: liczy się tylko to, co przyjdzie później.
    let before = harness.events.matching("app-state", &left).len();
    let lobbies = harness
        .events
        .matching("lobby", &|view: &Value| !view.is_null())
        .len();
    assert!(
        !harness
            .events
            .matching("app-state", &|state: &Value| state["view"] == "postgame")
            .is_empty(),
        "brak stanu „Koniec gry” przed powrotem do lobby"
    );

    harness.mock.set_phase("Lobby").await;
    harness.events.wait("app-state", before, &left).await;
    // Lobby czytane przed przełączeniem ekranu: jego zdarzenie jest już wysłane, gdy przychodzi
    // stan „Teraz” — karty lobby są od pierwszej klatki [zgłoszenie 22].
    assert!(
        harness
            .events
            .matching("lobby", &|view: &Value| !view.is_null())
            .len()
            > lobbies,
        "lobby wysłane po stanie ekranu"
    );
    let lobby = harness
        .events
        .wait("lobby", lobbies, |view| {
            view["members"]
                .as_array()
                .is_some_and(|members| members.len() == 2)
        })
        .await;
    assert_eq!(lobby["members"][0]["isMe"], json!(true));
    harness.task.abort();
}

/// Wejście w kolejkę — szukanie gry i sprawdzenie gotowości — kończy „Koniec gry” od razu,
/// nie tylko powrót do lobby [follow-the-client §5, §6].
#[tokio::test]
async fn queue_phases_end_the_postgame_screen_immediately() {
    for phase in ["Matchmaking", "ReadyCheck"] {
        // Czas bezczynności praktycznie nie upływa: wyjście z „Koniec gry” może dać ta faza.
        let harness = postgame_with(Duration::from_secs(3600), Vec::new(), Vec::new()).await;
        let left = |state: &Value| {
            state["view"] == "now" && state["gameId"].is_null() && state["phase"] == phase
        };
        let before = harness.events.matching("app-state", &left).len();
        assert!(
            !harness
                .events
                .matching("app-state", &|state: &Value| state["view"] == "postgame")
                .is_empty(),
            "brak stanu „Koniec gry” przed fazą {phase}"
        );

        harness.mock.set_phase(phase).await;
        let state = harness.events.wait("app-state", before, left).await;
        assert_eq!(state["view"], json!("now"));
        assert!(state["gameId"].is_null());
        harness.task.abort();
    }
}

/// Niepełna odpowiedź lobby (puste `gameConfig`) nie kasuje znanego trybu ARAM [recenzja
/// 0.2.0..0.2.3]: wybór bez przydzielonych jeszcze postaci nadal jest przyjmowany.
#[tokio::test]
async fn an_empty_game_config_does_not_erase_the_known_aram_mode() {
    let mock = MockLcu::start(aram_routes_after_lobby()).await;
    mock.set(CHAMP_SELECT_PATH, aram_champ_select(0, [0, 0, 0, 0]))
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
    harness.mock.set(LOBBY_PATH, solo_lobby(json!({}))).await;
    // Wejście w kolejkę czyta lobby od nowa — tym razem bez pól `gameConfig`.
    harness.mock.set_phase("Matchmaking").await;
    wait_hits(&harness, LOBBY_PATH, 2).await;
    // Ekran nie traci nazwy trybu ani rozmiaru lobby z niepełnego odczytu [recenzja pełna].
    let lobby = harness
        .events
        .matching("lobby", &|view: &Value| !view.is_null())
        .pop()
        .expect("lobby");
    assert_eq!(
        (lobby["queueName"].clone(), lobby["capacity"].clone()),
        (json!("Chaos"), json!(5))
    );

    harness.mock.set_phase("ChampSelect").await;
    harness.events.first("now", shows_synthetic_pick).await;
    harness.task.abort();
}

/// Lobby zniknęło u klienta (404 po tym, jak było pokazane): interfejs dostaje pusty obraz.
#[tokio::test]
async fn a_lobby_that_disappears_clears_the_screen() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness.events.first("lobby", |view| !view.is_null()).await;

    harness.mock.remove(LOBBY_PATH).await;
    harness.mock.sender().send(LOBBY_EVENT).await;

    harness.events.first("lobby", |view| view.is_null()).await;
    harness.task.abort();
}

/// Klient wrócił do menu (faza `None`): danych lobby nie ma na ekranie czekania.
#[tokio::test]
async fn the_lobby_leaves_when_the_client_is_back_at_the_menu() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    harness.events.first("lobby", |view| !view.is_null()).await;

    harness.mock.set_phase("None").await;

    harness.events.first("lobby", |view| view.is_null()).await;
    harness.task.abort();
}

/// Nazwy osób z lobby są pytane raz na osobę, nie przy każdym odczycie lobby (uwaga recenzenta:
/// licznik żądań na trasach przywoływaczy).
#[tokio::test]
async fn lobby_names_are_asked_once_per_person() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006, 1007])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    const NAMES: &str = "/lol-summoner/v1/summoners/";
    // Nazwy są pytane tuż za pierwszym odczytem lobby.
    wait_hits(&harness, NAMES, 2).await;
    let asked = harness.mock.hit_count(NAMES);
    assert_eq!(asked, 2, "każda osoba z lobby ma jedno pytanie o nazwę");

    // Trzy kolejne odczyty tego samego składu — po zdarzeniach z gniazda.
    for _ in 0..3 {
        tokio::time::sleep(timing().session_reload + Duration::from_millis(80)).await;
        harness.mock.sender().send(LOBBY_EVENT).await;
    }
    wait_hits(&harness, LOBBY_PATH, 4).await;
    tokio::time::sleep(Duration::from_millis(80)).await;

    assert_eq!(
        harness.mock.hit_count(NAMES),
        asked,
        "nazwy zostały pytane ponownie przy tym samym składzie"
    );
    harness.task.abort();
}

/// Nieudane pytanie o nazwę daje kartę bez nazwy, a przy następnym odczycie lobby jest próbowane
/// znów — jedna chwilowa porażka nie zostawia osoby bez nazwy do końca lobby.
#[tokio::test]
async fn a_failed_name_lookup_is_tried_again() {
    const MISSING: &str = "/lol-summoner/v1/summoners/1007";
    let mock = MockLcu::start(base_routes()).await;
    mock.remove(MISSING).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006, 1007])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;

    let first = harness.events.first("lobby", |view| !view.is_null()).await;
    assert_eq!(first["members"][2]["gameName"], json!(""));
    // Pierwsze pytania o nazwy muszą się skończyć (Gracz0 doszedł, 1007 odrzucone), zanim
    // trasa zacznie odpowiadać — inaczej porażka nie zostałaby policzona do ponowienia [W-5].
    let settled = harness
        .events
        .first("lobby", |view| {
            view["members"].as_array().is_some_and(|members| {
                members.len() == 3 && members.get(1).is_some_and(|m| m["gameName"] == "Gracz0")
            })
        })
        .await;
    assert_eq!(settled["members"][2]["gameName"], json!(""));

    let name = base_routes()
        .into_iter()
        .find(|(path, _)| path == MISSING)
        .map(|(_, body)| body)
        .unwrap();
    harness.mock.set(MISSING, name).await;
    tokio::time::sleep(timing().session_reload + Duration::from_millis(20)).await;
    harness.mock.sender().send(LOBBY_EVENT).await;

    let again = harness
        .events
        .first("lobby", |view| {
            view["members"][2]["gameName"] == json!("Gracz1")
        })
        .await;
    assert_eq!(again["members"][2]["gameName"], json!("Gracz1"));
    harness.task.abort();
}

/// [W-5] Nowy mecz nie może przerwać zadania nazw lobby: pytanie o nazwę osoby z lobby
/// rozpoczęte przed wejściem w wybór postaci nowego meczu dochodzi, a po powrocie do lobby
/// ekran dostaje nazwę. Błąd przerywał wszystkie zadania nazw w `note_session_seen` i zostawiał
/// `lobby.in_flight` z wpisem na stałe.
#[tokio::test]
async fn a_new_match_does_not_abandon_the_lobby_name_lookup() {
    const SLOW: &str = "/lol-summoner/v1/summoners/1006";
    let body = name_routes()
        .into_iter()
        .find(|(path, _)| path == SLOW)
        .map(|(_, body)| body)
        .expect("trasa nazwy");
    let mut routes = base_routes();
    routes.retain(|(path, _)| path != SLOW);
    routes.push((
        QUEUES_PATH.to_string(),
        br#"[{"id":2400,"description":"ARAM: Chaos","mapId":12}]"#.to_vec(),
    ));
    let mock = MockLcu::start(routes).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    mock.set_delayed(SLOW, body, Duration::from_millis(250))
        .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;

    // Pierwsze lobby bez nazwy, a pytanie o nazwę wisi w tle (opóźniona odpowiedź).
    let first = harness.events.first("lobby", |view| !view.is_null()).await;
    assert_eq!(first["members"][1]["gameName"], json!(""));
    wait_hits(&harness, SLOW, 1).await;

    // Wejście w wybór postaci nowego meczu: nowy mecz czyści nazwy sesji, ale zadanie nazw
    // lobby musi zostać nietknięte.
    harness
        .mock
        .set(SESSION_PATH, new_game_session("ChampSelect"))
        .await;
    harness.mock.set_phase("ChampSelect").await;
    harness
        .events
        .first("now", |now| now["gameId"] == json!(NEW_GAME))
        .await;

    // Powrót do lobby (unik): nazwa osoby z lobby musi dojść i pojawić się na ekranie.
    harness.mock.set_phase("Lobby").await;
    let lobby = harness
        .events
        .first("lobby", |view| {
            view["members"].as_array().is_some_and(|members| {
                members.len() == 2 && members.get(1).is_some_and(|m| m["gameName"] == "Gracz0")
            })
        })
        .await;
    assert_eq!(lobby["members"][1]["gameName"], json!("Gracz0"));
    harness.task.abort();
}

/// Ten sam skład nie jest wysyłany interfejsowi przy każdym odczycie, a przy żywym, lecz milczącym
/// gnieździe lobby i tak jest czytane wolnym tempem.
#[tokio::test]
async fn an_unchanged_lobby_is_not_sent_again() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    tokio::time::sleep(timing().tick * 12).await;

    let reads = harness.mock.hit_count(LOBBY_PATH);
    assert!(
        reads >= 3,
        "odczyty lobby przy milczącym gnieździe: {reads}"
    );
    // Lobby jest wysyłane, gdy się zmieni, i razem ze stanem aplikacji — nie przy każdym odczycie.
    let sent = harness.events.count("lobby");
    assert!(
        sent < reads,
        "niezmienione lobby wysyłane przy każdym odczycie: {sent} na {reads} odczytów"
    );
    harness.task.abort();
}

/// Przy ruchliwym gnieździe (zdarzenia, ale nie o lobby) lobby jest czytane raz na `phase_check` —
/// siatka bezpieczeństwa na wypadek zgubionego zdarzenia o zmianie lobby.
#[tokio::test]
async fn the_lobby_is_read_now_and_then_even_with_a_busy_socket() {
    let mut timing = timing();
    timing.phase_check = Duration::from_millis(150);
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing, "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;

    let sender = harness.mock.sender();
    tokio::spawn(async move {
        for _ in 0..45 {
            sender
                .send(r#"{"uri":"/lol-chat/v1/me","eventType":"Update","data":{}}"#)
                .await;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    tokio::time::sleep(Duration::from_millis(700)).await;

    assert!(
        harness.mock.hit_count(LOBBY_PATH) >= 3,
        "odczyty lobby przy ruchliwym gnieździe: {}",
        harness.mock.hit_count(LOBBY_PATH)
    );
    harness.task.abort();
}

/// Nieudane pytanie o listę kolejek nie jest powtarzane przy każdym odczycie lobby (to duża
/// odpowiedź); nazwa kolejki jest do tego czasu pusta. Lobby ma nieznaną kolejkę — dla znanej
/// (np. 2400) program podałby krótką nazwę z tłumaczeń także bez listy kolejek.
#[tokio::test]
async fn a_failed_queue_list_is_not_asked_for_at_every_lobby_read() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(
        LOBBY_PATH,
        solo_lobby(json!({
            "queueId": 999,
            "maxLobbySize": 5,
            "gameMode": "ARAM",
            "mapId": 12,
        })),
    )
    .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    // Kilka odczytów w wolnym tempie. Uzupełnianie historii przy połączeniu pyta o listę kolejek
    // na własną rękę — dlatego punkt odniesienia bierze się po chwili spokoju.
    wait_hits(&harness, LOBBY_PATH, 3).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let reads = harness.mock.hit_count(LOBBY_PATH);
    let asked = harness.mock.hit_count(QUEUES_PATH);
    tokio::time::sleep(timing().tick * 10).await;

    assert!(harness.mock.hit_count(LOBBY_PATH) >= reads + 2);
    assert_eq!(
        harness.mock.hit_count(QUEUES_PATH),
        asked,
        "lista kolejek pytana ponownie po nieudanej próbie"
    );
    assert_eq!(
        harness.events.first("lobby", |view| !view.is_null()).await["queueName"],
        json!("")
    );
    harness.task.abort();
}

/// Lobby bez żadnej osoby to brak lobby: interfejs nic nie dostaje.
#[tokio::test]
async fn an_empty_lobby_is_no_lobby() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(
        LOBBY_PATH,
        serde_json::to_vec(&json!({
            "members": [],
            "gameConfig": { "queueId": 2400, "maxLobbySize": 5, "gameMode": "KIWI", "mapId": 12 }
        }))
        .unwrap(),
    )
    .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    tokio::time::sleep(Duration::from_millis(120)).await;

    assert_eq!(harness.events.count("lobby"), 0);
    harness.task.abort();
}

/// Zmiana języka interfejsu: lobby jest wysyłane od nowa razem ze stanem (jak „Teraz” i „Koniec
/// gry”), a przy najbliższym tyknięciu czytane ponownie — nazwa kolejki w nowym języku.
#[tokio::test]
async fn the_lobby_is_sent_again_with_the_screen_and_read_anew() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, lobby_body(&[1006])).await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let (sent, reads) = (
        harness.events.count("lobby"),
        harness.mock.hit_count(LOBBY_PATH),
    );

    harness.input.send(Input::LanguageChanged).unwrap();

    harness.events.wait("lobby", sent, |_| true).await;
    wait_hits(&harness, LOBBY_PATH, reads + 1).await;
    harness.task.abort();
}

/// Gniazdo ruchliwe przez cały test (zdarzenia, ale nie o lobby): przy milczącym gnieździe program
/// czytałby lobby wolnym tempem i pomiar liczyłby też te odczyty. `ticks` × 20 ms.
fn keep_socket_busy(harness: &Harness, ticks: u64) {
    let sender = harness.mock.sender();
    tokio::spawn(async move {
        for _ in 0..ticks {
            sender
                .send(r#"{"uri":"/lol-chat/v1/me","eventType":"Update","data":{}}"#)
                .await;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
}

/// [zgłoszenie 12, pkt 7] Odczyt lobby, który nie wyszedł z innego powodu niż brak lobby (tu:
/// niepoprawna odpowiedź), jest powtarzany na następnych tyknięciach — po jednym na tyknięcie,
/// najwyżej `LOBBY_RETRIES` razy — a potem program czeka na zdarzenie gniazda albo siatkę co
/// `phase_check`. Dziennik mówi o każdym ponowieniu i ile prób zostało [raport 12 §5.5].
#[tokio::test]
async fn a_failed_lobby_read_is_retried_on_next_ticks_up_to_a_limit() {
    let _turn = JournalTurn::take();
    let journal_dir = journal_dir();
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, b"not json".to_vec()).await;
    let harness = start_timing_at(mock, true, retry_timing(), "Lobby").await;
    keep_socket_busy(&harness, 400);

    // Czeka, aż liczba odczytów przestanie rosnąć.
    let reads = wait_hits_settle(&harness.mock, LOBBY_PATH, 0, retry_timing().tick * 3).await;
    assert_eq!(
        reads,
        1 + usize::from(LOBBY_RETRIES),
        "pierwszy odczyt i ponowienia"
    );
    assert_eq!(harness.events.count("lobby"), 0);
    let text = journal_text(&journal_dir);
    assert!(
        text.contains("lobby retry "),
        "brak wpisu o ponowieniu odczytu lobby:\n{text}"
    );
    for left in [usize::from(LOBBY_RETRIES) - 1, 0] {
        let ending = format!("left={left}");
        assert!(
            text.lines()
                .any(|line| line.contains("lobby retry kind=") && line.ends_with(&ending)),
            "brak wpisu „lobby retry kind=… {ending}” w dzienniku:\n{text}"
        );
    }
    harness.task.abort();
}

/// Klient odpowiada poprawnie przy ponowieniu: lobby pokazuje się bez czekania na zdarzenie gniazda
/// (gniazdo ruchliwe przez cały czas oczekiwania — bez tego wolne odpytywanie przy milczącym
/// gnieździe pokazałoby lobby i bez ponowień).
#[tokio::test]
async fn a_retry_shows_the_lobby_once_the_client_answers() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, b"not json".to_vec()).await;
    let harness = start_timing_at(mock, true, retry_timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    keep_socket_busy(&harness, 400);
    harness.mock.set(LOBBY_PATH, lobby_body(&[1006])).await;

    let lobby = harness.events.first("lobby", |view| !view.is_null()).await;

    assert_eq!(lobby["members"].as_array().unwrap().len(), 2);
    let reads = harness.mock.hit_count(LOBBY_PATH);
    assert!(
        (2..=1 + usize::from(LOBBY_RETRIES)).contains(&reads),
        "odczyty do pokazania lobby: {reads}"
    );
    harness.task.abort();
}

/// Brak lobby (404) nie jest ponawiany szybciej niż dotąd: przy ruchliwym gnieździe jeden odczyt.
#[tokio::test]
async fn a_missing_lobby_is_not_retried_faster() {
    let mock = MockLcu::start(base_routes()).await;
    let harness = start_timing_at(mock, true, retry_timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    keep_socket_busy(&harness, 200);
    tokio::time::sleep(retry_timing().tick * 8).await;

    assert_eq!(
        harness.mock.hit_count(LOBBY_PATH),
        1,
        "brak lobby ponawiany szybciej niż przed zmianą"
    );
    harness.task.abort();
}

/// Błąd bazy przy budowaniu obrazu lobby — po odczycie, który u klienta się powiódł — nie zamienia
/// się w odczyt co tyknięcie (uwaga recenzenta): seria ponowień kończy się razem z tym odczytem.
#[tokio::test]
async fn a_database_error_while_building_the_lobby_ends_the_retry_series() {
    let mock = MockLcu::start(base_routes()).await;
    mock.set(LOBBY_PATH, b"not json".to_vec()).await;
    let harness = start_timing_at(mock, true, retry_timing(), "Lobby").await;
    wait_hits(&harness, LOBBY_PATH, 1).await;
    keep_socket_busy(&harness, 400);
    // Tabela notatek znika: odczyt lobby powiedzie się, ale obrazu lobby nie da się zbudować.
    harness
        .db
        .lock()
        .unwrap()
        .execute_batch("DROP TABLE note")
        .unwrap();
    harness.mock.set(LOBBY_PATH, lobby_body(&[1006])).await;

    // Czeka, aż liczba odczytów przestanie rosnąć (pierwszy odczyt już był — liczy się od 1).
    let reads = wait_hits_settle(&harness.mock, LOBBY_PATH, 1, retry_timing().tick * 3).await;
    assert!(
        reads <= 1 + usize::from(LOBBY_RETRIES),
        "odczytów po błędzie bazy: {reads}"
    );
    assert_eq!(harness.events.count("lobby"), 0);
    harness.task.abort();
}

/// Lista kolejek klienta jest niedostępna: nazwa kolejki bierze się z opisu kolejki w sesji gry
/// (tu nieznana w programie kolejka 450 „ARAM” — spójnie w lobby i w sesji), a sesja jest o to
/// pytana najwyżej raz na połączenie.
#[tokio::test]
async fn a_missing_queue_list_falls_back_to_the_session_queue_description() {
    let mut session: Value = serde_json::from_slice(&fixture("session.json")).unwrap();
    session["gameData"]["gameMode"] = json!("ARAM");
    session["gameData"]["queue"]["id"] = json!(450);
    session["gameData"]["queue"]["description"] = json!("ARAM");
    let mut routes = base_routes();
    routes.push((
        SESSION_PATH.to_string(),
        serde_json::to_vec(&session).unwrap(),
    ));
    let mock = MockLcu::start(routes).await;
    mock.set(
        LOBBY_PATH,
        solo_lobby(json!({
            "queueId": 450,
            "maxLobbySize": 5,
            "gameMode": "ARAM",
            "mapId": 12,
        })),
    )
    .await;
    let harness = start_timing_at(mock, true, timing(), "Lobby").await;

    let lobby = harness.events.first("lobby", |view| !view.is_null()).await;
    assert_eq!(lobby["queueName"], json!("ARAM"));
    wait_hits(&harness, LOBBY_PATH, 2).await;
    assert!(
        harness.mock.hit_count(SESSION_PATH) <= 1,
        "sesja pytana o opis kolejki ponownie: {}",
        harness.mock.hit_count(SESSION_PATH)
    );
    harness.task.abort();
}
