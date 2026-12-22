//! Pobiera odpowiedzi z uruchomionego klienta League i zapisuje je jako anonimizowane próbki testowe.
//!
//! Użycie (klient League musi być uruchomiony): `cargo run --example capture_fixtures`
//! Surowe odpowiedzi zostają w pamięci; na dysk trafiają tylko po podmianie danych osobowych.

use std::collections::{BTreeSet, HashMap};

use dejavu_queue_lib::lcu::finder::find_client;
use dejavu_queue_lib::lcu::http::LcuClient;
use serde_json::Value;

const FIXTURES: [(&str, &str); 5] = [
    ("phase.json", "/lol-gameflow/v1/gameflow-phase"),
    ("session.json", "/lol-gameflow/v1/session"),
    ("current-summoner.json", "/lol-summoner/v1/current-summoner"),
    (
        "match-index.json",
        "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=5",
    ),
    ("queues.json", "/lol-game-queues/v1/queues"),
];

/// Kolejki zachowywane w próbce (cała lista ma setki pozycji).
const KEPT_QUEUES: [i64; 8] = [83, 420, 430, 440, 450, 1700, 2400, 900];

/// Pola usuwane bez zastępowania.
const REMOVED_KEYS: [&str; 2] = ["chatRoomPassword", "chatRoomName"];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Rule {
    Puuid,
    Name,
    Tag,
    Number,
}

fn rule_for(key: &str) -> Option<Rule> {
    match key {
        "puuid" => Some(Rule::Puuid),
        "gameName" | "summonerName" | "internalName" | "displayName" | "riotIdName" => {
            Some(Rule::Name)
        }
        "tagLine" | "riotIdTagLine" => Some(Rule::Tag),
        "summonerId" | "accountId" | "currentAccountId" => Some(Rule::Number),
        _ => None,
    }
}

/// Ta sama wartość dostaje ten sam numer w całym zbiorze próbek.
#[derive(Default)]
struct Anonymizer {
    ids: HashMap<(Rule, String), usize>,
    next: usize,
}

impl Anonymizer {
    fn scrub(&mut self, key: &str, value: &Value) -> Option<Value> {
        let rule = rule_for(key)?;
        let original = match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        let next = self.next;
        let number = *self.ids.entry((rule, original)).or_insert_with(|| {
            self.next += 1;
            next + 1
        });
        Some(match (rule, value.is_number()) {
            (Rule::Puuid, _) => Value::String(format!("fixture-puuid-{number}")),
            (Rule::Name, _) => Value::String(format!("fixture-name-{number}")),
            (Rule::Tag, _) => Value::String(format!("fixture-tag-{number}")),
            (_, true) => Value::Number((1000 + number).into()),
            (_, false) => Value::String(format!("fixture-account-{number}")),
        })
    }

    fn walk(&mut self, value: &mut Value) {
        match value {
            Value::Object(map) => {
                for key in REMOVED_KEYS {
                    map.remove(key);
                }
                for (key, value) in map.iter_mut() {
                    match self.scrub(key, value) {
                        Some(replacement) => *value = replacement,
                        None => self.walk(value),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.walk(item)),
            _ => {}
        }
    }
}

fn keys(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                out.insert(key.clone());
                keys(value, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys(item, out)),
        _ => {}
    }
}

async fn capture(client: &LcuClient, path: &str) -> Option<Value> {
    match client.get_json(path).await {
        Ok(value) => Some(value),
        Err(error) => {
            eprintln!("  pomijam {path}: {error}");
            None
        }
    }
}

fn trim_queues(queues: &mut Value) {
    if let Some(list) = queues.as_array_mut() {
        list.retain(|queue| {
            queue["id"]
                .as_i64()
                .is_some_and(|id| KEPT_QUEUES.contains(&id))
        });
    }
}

#[tokio::main]
async fn main() {
    let creds = find_client().expect("klient League nie jest uruchomiony");
    let client = LcuClient::new(&creds).expect("klient HTTP");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures");
    std::fs::create_dir_all(&dir).expect("katalog tests/fixtures");

    let mut samples: Vec<(&str, Value)> = Vec::new();
    for (file, path) in FIXTURES {
        let mut value = capture(&client, path).await;
        if file == "queues.json"
            && let Some(queues) = value.as_mut()
        {
            trim_queues(queues);
        }
        if let Some(value) = value {
            samples.push((file, value));
        }
    }

    let game_id = samples
        .iter()
        .find(|(file, _)| *file == "match-index.json")
        .and_then(|(_, value)| value["games"]["games"].as_array())
        .and_then(|games| games.first())
        .and_then(|game| game["gameId"].as_i64());
    if let Some(game_id) = game_id {
        let value = capture(&client, &format!("/lol-match-history/v1/games/{game_id}")).await;
        if let Some(value) = value {
            samples.push(("full-match.json", value));
        }
    }

    let mut anonymizer = Anonymizer::default();
    for (file, value) in &mut samples {
        anonymizer.walk(value);
        let json = serde_json::to_string_pretty(value).expect("serializacja");
        std::fs::write(dir.join(*file), &json).expect("zapis próbki");
        let mut names = BTreeSet::new();
        keys(value, &mut names);
        println!("{file}: {} bajtów, {} kluczy", json.len(), names.len());
        println!("  {}", names.into_iter().collect::<Vec<_>>().join(", "));
    }
}
