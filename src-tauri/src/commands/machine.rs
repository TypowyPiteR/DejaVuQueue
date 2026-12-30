//! Komendy stanu automatu i okna: ostatnie widoki, sterowanie ekranem, notatki „Koniec gry”.

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, State, Window};

use super::{Latest, ToMachine};
use crate::error::AppResult;
use crate::flow::state::Input;
use crate::model::{AppState, LobbyView, NowView, PostgameView};

/// Ostatnia zapamiętana wartość widoku.
fn latest_view<T: Clone>(slot: &Mutex<Option<T>>) -> Option<T> {
    slot.lock().ok().and_then(|value| value.clone())
}

#[tauri::command]
pub fn get_app_state(latest: State<'_, Arc<Latest>>) -> Option<AppState> {
    latest_view(&latest.app_state)
}

#[tauri::command]
pub fn get_now(latest: State<'_, Arc<Latest>>) -> Option<NowView> {
    latest_view(&latest.now)
}

#[tauri::command]
pub fn get_postgame(latest: State<'_, Arc<Latest>>) -> Option<PostgameView> {
    latest_view(&latest.postgame)
}

/// Lobby klienta ostatnio wysłane interfejsowi; `None`, gdy klient nie ma lobby.
#[tauri::command]
pub fn get_lobby(latest: State<'_, Arc<Latest>>) -> Option<LobbyView> {
    latest_view(&latest.lobby)
}

/// Chowa okno (krzyżyk); aplikacja dalej działa w tle [D8].
#[tauri::command]
pub fn hide_window(window: Window) -> Result<(), String> {
    window.hide().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn open_history(to_machine: State<'_, ToMachine>) {
    let _ = to_machine.0.send(Input::OpenHistory);
}

#[tauri::command]
pub fn close_history(to_machine: State<'_, ToMachine>) {
    let _ = to_machine.0.send(Input::CloseHistory);
}

/// Akcja gracza przy polu notatki na „Koniec gry” — otwarcie, wpisywanie, zamknięcie: rdzeń liczy
/// czas bezczynności tego ekranu od nowa [zgłoszenie 9, pkt 8].
#[tauri::command]
pub fn postgame_activity(to_machine: State<'_, ToMachine>) {
    let _ = to_machine.0.send(Input::PostgameActivity);
}

/// Jakiekolwiek pole notatki na „Koniec gry” zostało otwarte (`open = true`) albo zamknięte:
/// otwarte pole wstrzymuje w rdzeniu zegar bezczynności tego ekranu, a po zamknięciu zegar
/// startuje od nowa (słowa użytkownika z 2026-12-23).
#[tauri::command]
pub fn postgame_editing(to_machine: State<'_, ToMachine>, open: bool) {
    let _ = to_machine.0.send(Input::PostgameEditing(open));
}

/// Scena trybu demo po nazwie — narzędzie do testów przez port debugowania, nie przycisk
/// programu: `invoke("demo_scene", { name: "game5" })` ustawia stan źródła demo od razu i go
/// trzyma, aż inna scena albo `cycle` go zmieni. Poza trybem demo błąd jak dla innych poleceń
/// demo; nieznana nazwa — `core.error.unknownDemoScene`.
#[tauri::command]
pub async fn demo_scene(to_machine: State<'_, ToMachine>, name: String) -> AppResult<()> {
    crate::demo::run_scene(&name, Some(&to_machine.0)).await
}

#[cfg(test)]
mod machine_tests {
    use super::*;

    #[test]
    fn the_latest_view_comes_from_its_slot() {
        assert_eq!(latest_view(&Mutex::new(Some(7i64))), Some(7));
        assert_eq!(latest_view(&Mutex::new(None::<i64>)), None);
    }
}
