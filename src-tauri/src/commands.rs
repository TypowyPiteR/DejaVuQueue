//! Komendy wywoływane z interfejsu.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine;
use tauri::{AppHandle, Emitter as _, State, Window};
use tokio::sync::mpsc::UnboundedSender;

use crate::db::Db;
use crate::error::{AppError, AppResult, LcuError};
use crate::flow::source::{LiveSource, Source};
use crate::flow::state::Input;
use crate::lcu::assets::{
    AssetCache, AssetKind, ItemMeta, champion_names as cached_champion_names,
};
use crate::lcu::finder::find_client;
use crate::lcu::http::LcuClient;
use crate::lcu::ws::ReconnectPolicy;
use crate::model::{
    AppState, MatchPlayerDetail, NoteRecord, NowView, PlayerListRow, PlayerPage, PostgameView,
};
use crate::sync::{self, ImportReport, account_of};

/// Ostatnio wysłane stan aplikacji i widoki — komendy oddają je bez czekania na zdarzenie.
#[derive(Default)]
pub struct Latest {
    pub app_state: Mutex<Option<AppState>>,
    pub now: Mutex<Option<NowView>>,
    pub postgame: Mutex<Option<PostgameView>>,
}

/// Kanał do automatu stanów — tędy przyciski interfejsu podają mu wejścia.
pub struct ToMachine(pub UnboundedSender<Input>);

/// Katalog danych aplikacji — w nim leży pamięć podręczna ikon.
pub struct DataDir(pub PathBuf);

#[tauri::command]
pub fn get_app_state(latest: State<'_, Arc<Latest>>) -> Option<AppState> {
    latest.app_state.lock().ok().and_then(|state| state.clone())
}

#[tauri::command]
pub fn get_now(latest: State<'_, Arc<Latest>>) -> Option<NowView> {
    latest.now.lock().ok().and_then(|view| view.clone())
}

#[tauri::command]
pub fn get_postgame(latest: State<'_, Arc<Latest>>) -> Option<PostgameView> {
    latest.postgame.lock().ok().and_then(|view| view.clone())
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

/// Lista „Historia”: przy pustym fragmencie wszyscy gracze z historii (najwięcej meczów
/// na początku), przy fragmencie nazwy lub tagu (co najmniej 2 znaki) — pasujący.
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

/// Strona gracza: dane, podsumowanie i wspólne mecze.
#[tauri::command]
pub fn player_page(db: State<'_, Arc<Db>>, puuid: String) -> AppResult<PlayerPage> {
    let conn = db.lock()?;
    let Some(owner) = crate::db::players::owner_puuid(&conn)? else {
        return Err(AppError::NotFound(format!("gracz {puuid}")));
    };
    crate::db::players::player_page(&conn, &owner, &puuid)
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

/// Nazwy zaklęć przywoływacza.
#[tauri::command]
pub async fn spell_names(db: State<'_, Arc<Db>>) -> AppResult<BTreeMap<i64, String>> {
    let spells = crate::lcu::assets::summoner_spells(&db, &client)
        .await
        .unwrap_or_default();
    Ok(spells
        .into_iter()
        .map(|spell| (spell.id, spell.name))
        .collect())
}

/// Nazwy run.
#[tauri::command]
pub async fn perk_names(db: State<'_, Arc<Db>>) -> AppResult<BTreeMap<i64, String>> {
    let perks = crate::lcu::assets::perks(&db, &client)
        .await
        .unwrap_or_default();
    Ok(perks.into_iter().map(|perk| (perk.id, perk.name)).collect())
}

/// Import historii: `count` najnowszych meczów, których baza nie ma (albo ma bez statystyk);
/// `None` — wszystkie. Postęp idzie zdarzeniem `import-progress`, wynik zdarzeniem `import-done`.
#[tauri::command]
pub async fn run_import(
    db: State<'_, Arc<Db>>,
    app: AppHandle,
    count: Option<u32>,
) -> AppResult<ImportReport> {
    let creds = find_client().ok_or(LcuError::NotFound)?;
    let (source, _) = LiveSource::open(&creds, ReconnectPolicy::default(), false).await?;
    let account = account_of(&source.current_summoner().await?);
    let report = sync::import_history(&source, &db, &account, count, &|step| {
        let _ = app.emit("import-progress", step);
    })
    .await?;
    let _ = app.emit("import-done", report);
    Ok(report)
}

/// Klient League do jednorazowych odczytów; `NotFound`, gdy klient nie działa.
fn client() -> AppResult<LcuClient> {
    let creds = find_client().ok_or(LcuError::NotFound)?;
    LcuClient::new(&creds)
}

/// Ikona jako adres `data:image/png;base64,…`. Bez klienta League i bez ikony w pamięci
/// podręcznej odpowiada `NotFound` — interfejs pokazuje wtedy kafelek z literą.
#[tauri::command]
pub async fn asset_url(
    db: State<'_, Arc<Db>>,
    dirs: State<'_, DataDir>,
    kind: String,
    id: i64,
) -> AppResult<String> {
    let kind = AssetKind::parse(&kind)
        .ok_or_else(|| AppError::InvalidData(format!("nieznany rodzaj ikony: {kind}")))?;
    let cache = AssetCache::new(&dirs.0);
    let path = match cache.cached(kind, id) {
        Some(path) => path,
        None => {
            let lcu = joined(tokio::task::spawn_blocking(client).await)?;
            cache.ensure(&lcu, &db, kind, id).await?
        }
    };
    let bytes = joined(tokio::task::spawn_blocking(move || std::fs::read(path)).await)?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Wynik zadania w tle; jego niedokończenie też jest błędem aplikacji.
fn joined<T, E: Into<AppError>>(
    result: Result<Result<T, E>, tokio::task::JoinError>,
) -> AppResult<T> {
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(error.into()),
        Err(error) => Err(AppError::InvalidData(format!(
            "zadanie w tle nie doszło do skutku: {error}"
        ))),
    }
}

/// Nazwa i cena przedmiotu z pamięci podręcznej (co tydzień odświeżanej z klienta).
#[tauri::command]
pub async fn item_meta(db: State<'_, Arc<Db>>, id: i64) -> AppResult<Option<ItemMeta>> {
    crate::lcu::assets::item_meta(&db, id, &client).await
}

/// Identyfikatory postaci z nazwami; w trybie demo uzupełnione nazwami z wbudowanej tabeli,
/// bo demo nie ma klienta, z którego można by je pobrać.
#[tauri::command]
pub async fn champion_names(db: State<'_, Arc<Db>>) -> AppResult<BTreeMap<i64, String>> {
    let mut names = cached_champion_names(&db, &client)
        .await
        .unwrap_or_default();
    if crate::demo::enabled() {
        names.extend(crate::demo::champion_names().map(|(id, name)| (id, name.to_string())));
    }
    Ok(names)
}
