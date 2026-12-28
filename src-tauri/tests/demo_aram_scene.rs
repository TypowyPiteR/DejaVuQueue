//! Scena demo `champselect-aram` przez prawdziwy supervisor: wybór postaci ARAM bez sesji
//! gameflow (404) — skład z sesji wyboru, karty „Teraz” z syntetycznym identyfikatorem.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dejavu_queue_lib::db::matches::get_match;
use dejavu_queue_lib::db::open_in_memory;
use dejavu_queue_lib::demo::{Demo, DemoSource, run_scene};
use dejavu_queue_lib::flow::source::Source;
use dejavu_queue_lib::flow::supervisor::{Emitter, Supervisor, Timing};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::ws::ReconnectPolicy;
use serde_json::{Value, json};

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
    fn matching(&self, event: &str, ok: impl Fn(&Value) -> bool) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == event)
            .map(|(_, payload)| serde_json::from_str::<Value>(payload).unwrap_or(Value::Null))
            .filter(|value| ok(value))
            .collect()
    }

    /// Czeka (w czasie rzeczywistym) na pierwsze pasujące zdarzenie `event`.
    async fn first(&self, event: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(value) = self.matching(event, &ok).into_iter().next() {
                return value;
            }
            assert!(Instant::now() < deadline, "brak zdarzenia „{event}” w 8 s");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

fn timing() -> Timing {
    Timing {
        tick: Duration::from_millis(40),
        // Powyżej pierwszego cyklu (9 pytań o nazwy + zapis do bazy): przy 10 ms drugi odczyt
        // sesji potrafił wyprzedzić pierwszy `now` i podmienić postać, zanim test ją zobaczył.
        session_reload: Duration::from_millis(25),
        stats_delays: vec![Duration::from_millis(30); 40],
        account_wait: Duration::from_millis(10),
        name_pause: Duration::ZERO,
        reconnect: ReconnectPolicy {
            initial: Duration::from_millis(5),
            max: Duration::from_millis(20),
            max_failures: 2,
        },
        phase_check: Duration::from_secs(3600),
        absent_after: Duration::from_millis(80),
        postgame_idle: Duration::from_secs(3600),
    }
}

#[tokio::test]
async fn champselect_aram_scene_shows_the_aram_pick_in_now_and_saves_no_finished_match() {
    let scenario = Demo::launch();
    let account = scenario.source().current_summoner().await.unwrap();
    let db = Arc::new(open_in_memory().unwrap());
    let events = Collector::default();
    let supervisor = Supervisor::<DemoSource>::with_source(db.clone(), Arc::new(events.clone()))
        .with_timing(timing())
        .in_demo(true);
    let running = scenario.running_flag();
    let input = supervisor.input();
    let task = tokio::spawn(supervisor.run(Arc::new(move || {
        running.load(Ordering::Relaxed).then(|| Credentials {
            port: 0,
            token: "demo".into(),
        })
    })));

    run_scene("champselect-aram", Some(&input)).await.unwrap();

    let now = events
        .first("now", |now| now["gameId"].as_i64().is_some_and(|id| id < 0))
        .await;
    let game_id = now["gameId"].as_i64().expect("ujemny identyfikator gry");
    assert!(game_id < 0);
    // Lokalna karta to konto — puuid prawdziwy z konta, mimo zaciemnionego w sesji wyboru.
    assert_eq!(now["me"]["puuid"].as_str(), Some(account.puuid.as_str()));
    assert_eq!(
        now["me"]["gameName"].as_str(),
        Some(account.game_name.as_str())
    );
    let me_champion = now["me"]["championId"]
        .as_i64()
        .expect("postać użytkownika");
    assert_ne!(me_champion, 0);
    let allies = now["allies"].as_array().expect("sojusznicy");
    assert_eq!(allies.len(), 4);
    assert!(
        allies
            .iter()
            .all(|ally| ally["championId"].as_i64().is_some_and(|id| id != 0)),
        "sojusznicy bez postaci: {now}"
    );
    let enemies = now["enemies"].as_array().expect("przeciwnicy");
    assert_eq!(enemies.len(), 5);
    assert!(
        enemies
            .iter()
            .all(|enemy| enemy["championId"].as_i64() == Some(0)),
        "przeciwnicy z postacią: {now}"
    );
    // Nazwy sojuszników i przeciwników przyszły z pytań dema o przywoływaczy.
    assert!(
        allies.iter().chain(enemies).all(|player| player["gameName"]
            .as_str()
            .is_some_and(|name| !name.is_empty())),
        "gracz bez nazwy: {now}"
    );

    // Zamiana postaci w sesji wyboru odświeża ekran „Teraz” (ten sam mecz, nowa postać).
    let refreshed = events
        .first("now", |now| {
            now["gameId"] == json!(game_id) && now["me"]["championId"].as_i64() != Some(me_champion)
        })
        .await;
    assert_ne!(refreshed["me"]["championId"], json!(me_champion));
    assert_eq!(refreshed["enemies"].as_array().unwrap().len(), 5);

    // Nic nie jest zapisane jako ukończony mecz — tylko szkielet bieżącego wyboru.
    let conn = db.lock().unwrap();
    let finished: u32 = conn
        .query_row(
            r#"SELECT count(*) FROM "match" WHERE stats_fetched = 1"#,
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(finished, 0, "ukończony mecz w bazie");
    let skeleton = get_match(&conn, game_id).unwrap().expect("szkielet wyboru");
    assert!(!skeleton.stats_fetched);
    assert_eq!(skeleton.players.len(), 10);
    drop(conn);

    task.abort();
}
