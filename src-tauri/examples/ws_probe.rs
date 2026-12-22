//! Sonda gniazda zdarzeń uruchomionego klienta League: pokazuje, jakie zdarzenia przychodzą
//! i w jakiej kopercie. Treść zdarzeń jest pomijana — może zawierać dane osobowe
//! (czat, lista znajomych); drukowane są tylko nazwa zasobu, typ zdarzenia i rozmiar.
//!
//! Użycie (klient League musi być uruchomiony): `cargo run --example ws_probe [-- sekundy]`

use std::collections::BTreeMap;
use std::time::Duration;

use dejavu_queue_lib::lcu::finder::find_client;
use dejavu_queue_lib::lcu::ws::{LcuEvent, connect, parse_event};
use tokio::time::{Instant, timeout_at};

#[tokio::main]
async fn main() {
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(90);
    let creds = find_client().expect("klient League nie jest uruchomiony");
    let mut stream = connect(&creds).await.expect("gniazdo zdarzeń klienta");
    println!("połączono z gniazdem zdarzeń; nasłuchuję {seconds} s");

    let start = Instant::now();
    let deadline = start + Duration::from_secs(seconds);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut phases = Vec::new();

    while let Ok(Some(text)) = timeout_at(deadline, stream.next_text()).await {
        let value: serde_json::Value =
            serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
        // Koperta klienta to `[kod, "OnJsonApiEvent", {uri, eventType, data}]`.
        let (code, envelope) = match value.as_array().map(Vec::as_slice) {
            Some([code, name, payload, ..]) => (format!("{code} {name}"), payload),
            _ => ("?".to_string(), &value),
        };
        // Adres zasobu bywa osobisty (identyfikator w ścieżce) — bez końcówki po ostatnim `/`.
        let uri = envelope["uri"].as_str().unwrap_or("(brak uri)");
        let (resource, instance) = uri.rsplit_once('/').unwrap_or((uri, ""));
        let kind = format!(
            "{code} | {resource}/{} | {}",
            if instance.is_empty() { "" } else { "…" },
            envelope["eventType"].as_str().unwrap_or("-")
        );
        let count = seen.entry(kind.clone()).or_default();
        *count += 1;
        let elapsed = start.elapsed().as_secs_f64();

        if uri.starts_with("/lol-gameflow/") {
            let summary = envelope["data"]["phase"]
                .as_str()
                .map(|phase| format!("phase={phase}"))
                .unwrap_or_else(|| format!("{} znaków danych", text.chars().count()));
            println!("[{elapsed:>6.1} s] {kind} → {summary}");
        }
        if let LcuEvent::PhaseChanged(phase) = parse_event(&text) {
            println!("            rozpoznana zmiana fazy: {phase}");
            phases.push(phase);
        }
    }

    println!("\n— koniec nasłuchu —");
    println!("rozpoznane zmiany fazy: {phases:?}");
    println!("rodzaje zdarzeń: {}", seen.len());
    for (kind, count) in &seen {
        println!("  {count:>5} × {kind}");
    }
}
