//! Zdarzenia wysyłane z rdzenia do interfejsu.

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter as _};

use super::commands::Latest;
use super::flow::supervisor::Emitter;

/// Nazwy zdarzeń wysyłanych do interfejsu — jedyne miejsce z ich napisami.
pub mod event {
    pub const APP_STATE: &str = "app-state";
    pub const NOW: &str = "now";
    pub const POSTGAME: &str = "postgame";
    pub const LOBBY: &str = "lobby";
    pub const ERROR: &str = "error";
    pub const WINDOW_SIZE: &str = "window-size";
    pub const UPDATE_AVAILABLE: &str = "update-available";
    pub const UPDATE_PROGRESS: &str = "update-progress";
    pub const UPDATE_FAILED: &str = "update-failed";
    pub const SHOW_WINDOW: &str = "show-window";
    pub const GAME_FOUND: &str = "game-found";
    pub const OPEN_SETTINGS: &str = "open-settings";

    /// Wszystkie znane nazwy zdarzeń — do rozpoznania literówki w nazwie.
    pub const ALL: [&str; 12] = [
        APP_STATE,
        NOW,
        POSTGAME,
        LOBBY,
        ERROR,
        WINDOW_SIZE,
        UPDATE_AVAILABLE,
        UPDATE_PROGRESS,
        UPDATE_FAILED,
        SHOW_WINDOW,
        GAME_FOUND,
        OPEN_SETTINGS,
    ];

    /// Czy to znana nazwa zdarzenia.
    pub fn is_known(name: &str) -> bool {
        ALL.contains(&name)
    }
}

/// Który widok pamięta `Latest` pod daną nazwą zdarzenia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Remembered {
    AppState,
    Now,
    Postgame,
    Lobby,
}

impl Remembered {
    fn of(name: &str) -> Option<Self> {
        match name {
            event::APP_STATE => Some(Self::AppState),
            event::NOW => Some(Self::Now),
            event::POSTGAME => Some(Self::Postgame),
            event::LOBBY => Some(Self::Lobby),
            _ => None,
        }
    }
}

/// Emituje zdarzenia do okna i zapamiętuje ostatni stan, żeby komendy mogły go od razu oddać.
pub struct AppEmitter {
    pub app: AppHandle,
    pub latest: Arc<Latest>,
}

impl Emitter for AppEmitter {
    fn emit(&self, name: &'static str, payload: &str) {
        // Ładunek jest parsowany raz: do zapamiętania widoku i do wysłania jako obiekt JSON.
        let value = serde_json::from_str::<serde_json::Value>(payload)
            .unwrap_or_else(|_| serde_json::Value::String(payload.to_string()));
        match Remembered::of(name) {
            Some(Remembered::AppState) => remember(&self.latest.app_state, &value),
            Some(Remembered::Now) => remember(&self.latest.now, &value),
            Some(Remembered::Postgame) => remember(&self.latest.postgame, &value),
            Some(Remembered::Lobby) => remember(&self.latest.lobby, &value),
            None if !event::is_known(name) => {
                // Literówka w nazwie nie może po cichu wypaść z pamięci ekranów.
                eprintln!("Zdarzenie: nieznana nazwa {name}");
            }
            None => {}
        }
        // Interfejs ma dostać obiekt JSON, nie jego tekst.
        let _ = self.app.emit(name, value);
    }
}

fn remember<T: serde::de::DeserializeOwned>(slot: &Mutex<Option<T>>, value: &serde_json::Value) {
    // `null` znaczy „nie ma”: pusty slot, a nie poprzednia wartość.
    let stored = if value.is_null() {
        Some(None)
    } else {
        serde_json::from_value::<T>(value.clone()).ok().map(Some)
    };
    if let Some(stored) = stored
        && let Ok(mut slot) = slot.lock()
    {
        *slot = stored;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_event_names_are_recognised_and_a_typo_is_not() {
        assert!(event::is_known(event::APP_STATE));
        assert!(event::is_known(event::WINDOW_SIZE));
        assert!(event::is_known(event::UPDATE_PROGRESS));
        assert!(!event::is_known("appstate"));
        assert!(!event::is_known(""));
    }

    #[test]
    fn the_remembered_view_follows_the_event_name() {
        assert_eq!(Remembered::of(event::APP_STATE), Some(Remembered::AppState));
        assert_eq!(Remembered::of(event::NOW), Some(Remembered::Now));
        assert_eq!(Remembered::of(event::POSTGAME), Some(Remembered::Postgame));
        assert_eq!(Remembered::of(event::LOBBY), Some(Remembered::Lobby));
        // Literówka nie trafia do żadnego widoku.
        assert_eq!(Remembered::of("ap-state"), None);
    }

    #[test]
    fn remembering_a_view_parses_its_json_and_null_clears_it() {
        let slot = Mutex::new(Some(1u32));
        let value = serde_json::from_str::<serde_json::Value>("2").unwrap();
        remember(&slot, &value);
        assert_eq!(*slot.lock().unwrap(), Some(2));

        remember(&slot, &serde_json::Value::Null);
        assert_eq!(*slot.lock().unwrap(), None);
    }
}
