//! Zdarzenia wysyłane z rdzenia do interfejsu.

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter as _};

use super::commands::Latest;
use super::flow::supervisor::Emitter;

/// Emituje zdarzenia do okna i zapamiętuje ostatni stan, żeby komendy mogły go od razu oddać.
pub struct AppEmitter {
    pub app: AppHandle,
    pub latest: Arc<Latest>,
}

impl Emitter for AppEmitter {
    fn emit(&self, event: &'static str, payload: &str) {
        match event {
            "app-state" => remember(&self.latest.app_state, payload),
            "now" => remember(&self.latest.now, payload),
            "postgame" => remember(&self.latest.postgame, payload),
            "lobby" => remember(&self.latest.lobby, payload),
            _ => {}
        }
        // Interfejs ma dostać obiekt JSON, nie jego tekst.
        let value = serde_json::from_str::<serde_json::Value>(payload)
            .unwrap_or_else(|_| serde_json::Value::String(payload.to_string()));
        let _ = self.app.emit(event, value);
    }
}

fn remember<T: serde::de::DeserializeOwned>(slot: &Mutex<Option<T>>, payload: &str) {
    // `null` znaczy „nie ma”: pusty slot, a nie poprzednia wartość.
    let value = if payload == "null" {
        Some(None)
    } else {
        serde_json::from_str::<T>(payload).ok().map(Some)
    };
    if let Some(value) = value
        && let Ok(mut slot) = slot.lock()
    {
        *slot = value;
    }
}
