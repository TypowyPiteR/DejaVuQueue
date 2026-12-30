//! Komendy historii: notatki, lista graczy, karta gracza i szczegóły meczu.

use std::sync::Arc;

use tauri::State;

use super::Latest;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::model::{MatchPlayerDetail, NoteRecord, PlayerListRow, PlayerPage};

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

/// Lista „Historia”: przy pustym fragmencie wszyscy gracze z historii (od ostatniego meczu),
/// przy fragmencie nazwy lub tagu (co najmniej 2 znaki) — pasujący.
#[tauri::command]
pub fn search_players(
    db: State<'_, Arc<Db>>,
    query: String,
    limit: Option<u32>,
) -> AppResult<Vec<PlayerListRow>> {
    let conn = db.lock()?;
    let Some(owner) = crate::db::players::owner_puuid(&conn)? else {
        return Ok(Vec::new());
    };
    let limit = limit.unwrap_or(50).clamp(1, 500);
    if query.trim().is_empty() {
        crate::db::players::player_list(&conn, &owner, limit)
    } else {
        crate::db::players::search_players(&conn, &owner, &query, limit)
    }
}

/// Mecz trwający u klienta z ostatniego stanu aplikacji — nie liczy się do „ile gier temu”.
fn in_progress_game(latest: &Latest) -> Option<i64> {
    latest
        .app_state
        .lock()
        .ok()
        .and_then(|state| state.as_ref().and_then(|state| state.in_progress_game_id))
}

/// Strona gracza: dane, podsumowanie i wspólne mecze. Trwająca gra (wybór, start, gra) nie liczy
/// się do „ile gier temu” — to jeszcze nie rozegrana gra [zgłoszenie 21, recenzja].
#[tauri::command]
pub fn player_page(
    latest: State<'_, Arc<Latest>>,
    db: State<'_, Arc<Db>>,
    puuid: String,
) -> AppResult<PlayerPage> {
    let conn = db.lock()?;
    let Some(owner) = crate::db::players::owner_puuid(&conn)? else {
        return Err(AppError::core_not_found_args(
            "core.error.playerNotFound",
            &[&puuid],
        ));
    };
    crate::db::players::player_page(&conn, &owner, &puuid, in_progress_game(&latest))
}

/// Wyposażenie, zaklęcia, runy i statystyki gracza z jednego meczu.
#[tauri::command]
pub fn match_player_detail(
    db: State<'_, Arc<Db>>,
    game_id: i64,
    puuid: String,
) -> AppResult<Option<MatchPlayerDetail>> {
    let conn = db.lock()?;
    crate::db::detail::match_player_detail(&conn, game_id, &puuid)
}

#[cfg(test)]
mod history_tests {
    use super::*;
    use crate::flow::state::View;
    use crate::model::AppState;

    fn state(in_progress_game_id: Option<i64>) -> AppState {
        AppState {
            client_connected: true,
            client_checked: true,
            phase: Some("InProgress".into()),
            view: View::Now,
            setup_done: true,
            demo: false,
            problem: None,
            game_id: None,
            wake_on_game: false,
            outside: None,
            in_progress_game_id,
        }
    }

    #[test]
    fn the_in_progress_game_comes_from_the_state_field() {
        let latest = Latest::default();
        assert_eq!(in_progress_game(&latest), None);
        *latest.app_state.lock().unwrap() = Some(state(None));
        assert_eq!(in_progress_game(&latest), None);
        *latest.app_state.lock().unwrap() = Some(state(Some(42)));
        assert_eq!(in_progress_game(&latest), Some(42));
    }
}
