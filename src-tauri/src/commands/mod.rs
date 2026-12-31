//! Komendy wywoływane z interfejsu.
//!
//! Podzielone na podmoduły według obszarów: ustawienia, dane (folder, kopie, reset), aktualizacja
//! i restart, historia oraz zasoby klienta. Publiczne nazwy komend są re-eksportowane tutaj,
//! więc ścieżki `crate::commands::…` i publiczne API komend zostają bez zmian.

pub(crate) mod assets;
pub(crate) mod data;
pub(crate) mod history;
pub(crate) mod machine;
pub(crate) mod settings;
pub(crate) mod update;

pub use assets::{asset_url, champion_names, item_meta, perk_names, spell_names};
pub use data::{
    choose_data_dir, complete_setup, delete_all_data, export_zip, import_zip, move_data_dir,
    open_data_dir,
};
pub use history::{delete_note, match_player_detail, player_page, save_note, search_players};
pub use machine::{
    close_history, demo_scene, get_app_state, get_lobby, get_now, get_postgame, hide_window,
    open_history, postgame_activity, postgame_editing, quit,
};
pub(crate) use settings::apply_startup_effects;
pub use settings::{SoundOnKnownPlayer, WakeOnGame, get_settings, set_settings};
pub use update::{check_update, install_update, pending_update, restart_app};

use std::sync::Mutex;

use tokio::sync::mpsc::UnboundedSender;

use crate::flow::state::Input;
use crate::model::{AppState, LobbyView, NowView, PostgameView};

/// Ostatnio wysłane stan aplikacji i widoki — komendy oddają je bez czekania na zdarzenie.
#[derive(Default)]
pub struct Latest {
    pub app_state: Mutex<Option<AppState>>,
    pub now: Mutex<Option<NowView>>,
    pub postgame: Mutex<Option<PostgameView>>,
    /// Lobby klienta wysłane ostatnio; `None` — lobby nie ma (albo było i zniknęło).
    pub lobby: Mutex<Option<LobbyView>>,
}

impl Latest {
    /// Czyści zapamiętane widoki (nie stan aplikacji) — po podmianie bazy nie mogą zostać na
    /// ekranie dane ze starej bazy.
    pub fn clear_views(&self) {
        if let Ok(mut slot) = self.now.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.postgame.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.lobby.lock() {
            *slot = None;
        }
    }
}

/// Kanał do automatu stanów — tędy przyciski interfejsu podają mu wejścia.
pub struct ToMachine(pub UnboundedSender<Input>);

/// Import historii z pierwszego uruchomienia [D14]: uchwyt zadania w tle — „Usuń wszystkie dane”
/// przerywa je i czeka na koniec, żeby nie dopisało meczów po czyszczeniu [recenzja].
#[derive(Default)]
pub struct ImportState {
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

#[cfg(test)]
mod latest_tests {
    use super::*;

    #[test]
    fn clearing_views_empties_the_remembered_views() {
        let latest = Latest::default();
        *latest.lobby.lock().unwrap() = Some(LobbyView {
            queue_name: "ARAM".into(),
            capacity: 5,
            members: Vec::new(),
        });

        latest.clear_views();

        assert!(latest.lobby.lock().unwrap().is_none());
        assert!(latest.now.lock().unwrap().is_none());
        assert!(latest.postgame.lock().unwrap().is_none());
    }
}
