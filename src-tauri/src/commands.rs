//! Komendy wywoływane z interfejsu.

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, State, Window};
use tokio::sync::mpsc::UnboundedSender;

use crate::db::Db;
use crate::error::AppResult;
use crate::flow::state::Input;
use crate::model::{AppState, NoteRecord, NowView, PostgameView};

/// Ostatnio wysłane stan aplikacji i widok „Teraz” — komendy oddają je bez czekania na zdarzenie.
#[derive(Default)]
pub struct Latest {
    pub app_state: Mutex<Option<AppState>>,
    pub now: Mutex<Option<NowView>>,
    pub postgame: Mutex<Option<PostgameView>>,
}

/// Kanał do automatu stanów — tędy przyciski interfejsu podają mu wejścia.
pub struct ToMachine(pub UnboundedSender<Input>);

#[tauri::command]
pub fn get_app_state(latest: State<'_, Arc<Latest>>) -> Option<AppState> {
    latest.app_state.lock().ok().and_then(|state| state.clone())
}

#[tauri::command]
pub fn get_now(latest: State<'_, Arc<Latest>>) -> Option<NowView> {
    latest.now.lock().ok().and_then(|view| view.clone())
}

/// Chowa okno (krzyżyk); aplikacja dalej działa w tle [D8].
#[tauri::command]
pub fn get_postgame(latest: State<'_, Arc<Latest>>) -> Option<PostgameView> {
    latest.postgame.lock().ok().and_then(|view| view.clone())
}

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

#[tauri::command]
pub fn save_note(
    db: State<'_, Arc<Db>>,
    puuid: String,
    game_id: i64,
    text: String,
) -> AppResult<NoteRecord> {
    let conn = db.lock()?;
    crate::db::notes::save_note(&conn, &puuid, game_id, &text)
}

#[tauri::command]
pub fn delete_note(db: State<'_, Arc<Db>>, puuid: String, game_id: i64) -> AppResult<bool> {
    let conn = db.lock()?;
    crate::db::notes::delete_note(&conn, &puuid, game_id)
}
