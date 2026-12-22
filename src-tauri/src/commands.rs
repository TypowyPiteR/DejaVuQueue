//! Komendy wywoływane z interfejsu.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::Engine;
use tauri::{AppHandle, Emitter as _, State, Window};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::mpsc::UnboundedSender;

use crate::config::{self, Config};
use crate::db::Db;
use crate::db::matches::count_matches;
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
    RestoreReport, SettingsView,
};
use crate::sync::{self, ImportReport, account_of};
use crate::tray;
use crate::update::{self, PendingUpdate, Progress, ReleaseSource, Stage, Update};

/// Ostatnio wysłane stan aplikacji i widoki — komendy oddają je bez czekania na zdarzenie.
#[derive(Default)]
pub struct Latest {
    pub app_state: Mutex<Option<AppState>>,
    pub now: Mutex<Option<NowView>>,
    pub postgame: Mutex<Option<PostgameView>>,
}

/// Kanał do automatu stanów — tędy przyciski interfejsu podają mu wejścia.
pub struct ToMachine(pub UnboundedSender<Input>);

/// Ustawienia aplikacji i stan pierwszego uruchomienia.
#[tauri::command]
pub fn get_settings() -> AppResult<SettingsView> {
    settings_view()
}

/// Zmienia ustawienia; `None` zostawia wartość bez zmian. Autostart jest od razu dopasowany
/// do nowego ustawienia.
#[tauri::command]
pub fn set_settings(
    app: AppHandle,
    autostart: Option<bool>,
    check_updates: Option<bool>,
) -> AppResult<SettingsView> {
    let data_dir = config::active_data_dir()?;
    let mut cfg = Config::load(&data_dir)?;
    let was_autostart = cfg.autostart;
    if let Some(value) = autostart {
        cfg.autostart = value;
    }
    if let Some(value) = check_updates {
        cfg.check_updates = value;
    }
    cfg.save(&data_dir)?;
    if was_autostart != cfg.autostart && !crate::demo::enabled() {
        tray::sync_autostart(&cfg, &tray::PluginAutostart(app))?;
    }
    settings_view()
}

/// Okno wyboru folderu danych; `None`, gdy użytkownik je zamknął.
#[tauri::command]
pub async fn choose_data_dir(app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Wybierz folder danych Déjà Queue")
            .blocking_pick_folder()
    })
    .await
    .ok()
    .flatten()
    .and_then(|path| path.into_path().ok())
    .map(|path| path.to_string_lossy().into_owned())
}

/// Przenosi dane do `new_dir` i zapamiętuje nowy katalog.
#[tauri::command]
pub async fn move_data_dir(db: State<'_, Arc<Db>>, new_dir: String) -> AppResult<SettingsView> {
    if crate::demo::enabled() {
        return Err(AppError::InvalidData(
            "w trybie demo folderu danych nie da się zmienić".into(),
        ));
    }
    relocate(&db, &new_dir)?;
    settings_view()
}

/// Otwiera folder danych w Eksploratorze.
#[tauri::command]
pub fn open_data_dir(app: AppHandle) -> AppResult<()> {
    let dir = config::active_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|error| AppError::System(format!("otwarcie folderu danych: {error}")))?;
    Ok(())
}

/// Koniec pierwszego uruchomienia [D14]: folder danych (ten sam, gdy `None`) i liczba meczów
/// do zaimportowania — `None` znaczy wszystkie, `0` żadnego. Import rusza w tle; bez klienta
/// League ustawienia i tak są zapisane, a historię da się zaimportować później.
#[tauri::command]
pub async fn complete_setup(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    to_machine: State<'_, ToMachine>,
    data_dir: Option<String>,
    import_count: Option<u32>,
) -> AppResult<()> {
    if let Some(dir) = data_dir.filter(|dir| !dir.is_empty()) {
        relocate(&db, &dir)?;
    }
    let dir = config::active_data_dir()?;
    let mut cfg = Config::load(&dir)?;
    cfg.setup_done = true;
    cfg.save(&dir)?;
    let _ = to_machine.0.send(Input::SetupCompleted);
    if !crate::demo::enabled() && import_count != Some(0) {
        start_import(&app, &db, import_count);
    }
    Ok(())
}

/// „Usuń wszystkie dane”: czyści bazę, ikony i ustawienia; aplikacja wraca do pierwszego uruchomienia.
#[tauri::command]
pub fn delete_all_data(db: State<'_, Arc<Db>>, to_machine: State<'_, ToMachine>) -> AppResult<()> {
    let dir = config::active_data_dir()?;
    {
        let conn = db.lock()?;
        crate::db::wipe(&conn)?;
    }
    config::remove(&dir.join("ikony"))?;
    Config::default().save(&dir)?;
    let _ = to_machine.0.send(Input::SetupReset);
    Ok(())
}

/// Zapisuje kopię danych do pliku ZIP wybranego w oknie zapisu; `None`, gdy użytkownik je zamknął.
#[tauri::command]
pub async fn export_zip(app: AppHandle) -> AppResult<Option<String>> {
    let data_dir = config::active_data_dir()?;
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Zapisz kopię danych Déjà Queue")
            .set_file_name("deja-queue-dane.zip")
            .add_filter("Kopia danych", &["zip"])
            .blocking_save_file()
    })
    .await
    .ok()
    .flatten()
    .and_then(|path| path.into_path().ok());
    let Some(dest) = chosen else {
        return Ok(None);
    };
    crate::backup::export_zip(
        &crate::db::db_path(&data_dir),
        &data_dir.join("config.json"),
        &dest,
    )?;
    Ok(Some(dest.to_string_lossy().into_owned()))
}

/// Wczytuje dane z pliku ZIP wybranego w oknie; `None`, gdy użytkownik je zamknął. Poprzednia
/// baza zostaje pod nazwą `backup-….sqlite`.
#[tauri::command]
pub async fn import_zip(
    db: State<'_, Arc<Db>>,
    app: AppHandle,
    to_machine: State<'_, ToMachine>,
) -> AppResult<Option<RestoreReport>> {
    if crate::demo::enabled() {
        return Err(AppError::InvalidData(
            "w trybie demo nie wczytuje się kopii danych".into(),
        ));
    }
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Wybierz kopię danych Déjà Queue")
            .add_filter("Kopia danych", &["zip"])
            .blocking_pick_file()
    })
    .await
    .ok()
    .flatten()
    .and_then(|path| path.into_path().ok());
    let Some(zip) = chosen else {
        return Ok(None);
    };
    let report = restore(&db, &zip)?;
    // Baza jest teraz inna: ekrany trzeba pokazać od nowa.
    let _ = to_machine.0.send(Input::BackfillDone);
    Ok(Some(report))
}

/// Zapisuje token GitHuba w Menedżerze poświadczeń Windows [D7].
#[tauri::command]
pub fn set_github_token(token: String) -> AppResult<SettingsView> {
    update::set_github_token(&token)?;
    settings_view()
}

/// Usuwa token GitHuba z Menedżera poświadczeń.
#[tauri::command]
pub fn clear_github_token() -> AppResult<SettingsView> {
    update::clear_github_token()?;
    settings_view()
}

/// Sprawdza teraz, czy jest nowa wersja; wynikiem jest jej numer.
#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    source: State<'_, Arc<ReleaseSource>>,
) -> AppResult<Option<String>> {
    let _ = app.emit(
        "update-progress",
        Progress {
            stage: Stage::Checking,
            detail: None,
        },
    );
    let token = update::load_github_token()?;
    let found = update::check(&source, token.as_deref(), crate::VERSION).await?;
    let version = found.as_ref().map(|update| update.version.clone());
    update::remember(&app, found);
    let _ = app.emit(
        "update-progress",
        Progress {
            stage: Stage::None,
            detail: None,
        },
    );
    Ok(version)
}

/// Wersja znaleziona przez ostatnie sprawdzenie, jeśli jest nowsza od tej; strona pyta o nią
/// po zapisaniu się na zdarzenia, bo sprawdzenie przy starcie bywa szybsze niż strona.
#[tauri::command]
pub fn pending_update(pending: State<'_, PendingUpdate>) -> Option<String> {
    pending
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|update| update.version.clone()))
}

/// Pobiera nową wersję, weryfikuje podpis, podmienia program i restartuje aplikację. Komenda
/// wraca od razu; postęp idzie zdarzeniami `update-progress` i `update-failed`.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    source: State<'_, Arc<ReleaseSource>>,
    pending: State<'_, PendingUpdate>,
) -> AppResult<()> {
    let update = pending
        .lock()?
        .take()
        .ok_or_else(|| AppError::Message("najpierw sprawdź, czy jest nowa wersja".into()))?;
    let source = source.inner().clone();
    tokio::spawn(async move {
        let installed = install_checked(&app, &source, &update).await;
        match installed {
            Ok(()) => restart(&app),
            Err(error) => {
                let _ = app.emit("update-failed", error.to_string());
            }
        }
    });
    Ok(())
}

async fn install_checked(
    app: &AppHandle,
    source: &ReleaseSource,
    update: &Update,
) -> AppResult<()> {
    let progress = |stage: Stage, detail: Option<u32>| {
        let _ = app.emit("update-progress", Progress { stage, detail });
    };
    progress(Stage::Downloading, Some(0));
    let reporting = app.clone();
    let bytes = update::download(
        source,
        update::load_github_token()?.as_deref(),
        update,
        &move |percent| {
            let _ = reporting.emit(
                "update-progress",
                Progress {
                    stage: Stage::Downloading,
                    detail: Some(percent),
                },
            );
        },
    )
    .await?;
    progress(Stage::Installing, None);
    update::verify(&source.public_key, &bytes, &update.signature)?;
    let name = std::env::current_exe()?
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::Message("nieznana nazwa programu".into()))?;
    update::install(&update::extract_executable(&bytes, &name)?).map(|_| ())
}

/// Startuje nowy program i kończy ten; nowy czeka na zakończenie starego (`--after-pid`).
fn restart(app: &AppHandle) {
    let failed = |message: String| {
        let _ = app.emit("update-failed", message);
    };
    let Ok(exe) = std::env::current_exe() else {
        return failed("nieznany plik programu".into());
    };
    let mut command = std::process::Command::new(&exe);
    command
        .arg("--after-pid")
        .arg(std::process::id().to_string());
    if std::env::args().any(|argument| argument == "--autostart") {
        command.arg("--autostart");
    }
    match command.spawn() {
        Ok(_) => app.exit(0),
        Err(error) => failed(format!(
            "nie udało się uruchomić nowej wersji: {error}. Uruchom aplikację jeszcze raz."
        )),
    }
}

/// Podmienia bazę na tę z kopii: zamyka bieżącą (zapisuje dziennik i zwalnia plik), wczytuje
/// kopię i otwiera nową bazę. Przy błędzie stara baza wraca do użycia. Blokada bazy trzyma się
/// przez cały czas, więc nikt nie pisze w trakcie.
fn restore(db: &Db, zip: &Path) -> AppResult<RestoreReport> {
    let data_dir = config::active_data_dir()?;
    let mut conn = db.lock()?;
    let old = std::mem::replace(&mut *conn, rusqlite::Connection::open_in_memory()?);
    drop(old);
    let backup_file = match crate::backup::import_zip(zip, &data_dir) {
        Ok(backup_file) => backup_file,
        Err(error) => {
            *conn = reopen(&data_dir)?;
            return Err(error);
        }
    };
    match crate::db::open(&data_dir) {
        Ok(fresh) => {
            let matches = fresh
                .lock()
                .and_then(|guard| count_matches(&guard))
                .unwrap_or(0);
            *conn = connection(fresh);
            Ok(RestoreReport {
                matches,
                backup_file,
            })
        }
        Err(error) => {
            // Nowa baza się nie otworzyła: wraca poprzednia spod nazwy kopii.
            if let Some(name) = &backup_file {
                undo_restore(&data_dir, name);
            }
            *conn = reopen(&data_dir)?;
            Err(error)
        }
    }
}

fn connection(db: crate::db::Db) -> rusqlite::Connection {
    db.0.into_inner().expect("świeżo otwarta baza bez blokady")
}

fn reopen(data_dir: &Path) -> AppResult<rusqlite::Connection> {
    Ok(connection(crate::db::open(data_dir)?))
}

/// Cofnięcie nieudanego wczytania: baza z kopii znika, poprzednia wraca na swoje miejsce.
fn undo_restore(data_dir: &Path, backup_file: &str) {
    const SIDES: [&str; 3] = ["", "-wal", "-shm"];
    for suffix in SIDES {
        let _ = config::remove(&data_dir.join(format!("{}{suffix}", crate::db::DB_FILE)));
        let _ = std::fs::rename(
            data_dir.join(format!("{backup_file}{suffix}")),
            data_dir.join(format!("{}{suffix}", crate::db::DB_FILE)),
        );
    }
}

fn settings_view() -> AppResult<SettingsView> {
    let data_dir = config::active_data_dir()?;
    let cfg = Config::load(&data_dir)?;
    Ok(SettingsView {
        autostart: cfg.autostart,
        check_updates: cfg.check_updates,
        data_dir: data_dir.to_string_lossy().into_owned(),
        setup_done: cfg.setup_done,
        github_token_set: update::load_github_token()?.is_some(),
        version: crate::VERSION.to_string(),
    })
}

/// Rzeczy, z których składają się dane aplikacji.
const DATA_ITEMS: [&str; 3] = [crate::db::DB_FILE, "config.json", "ikony"];

/// Przenosi dane do `to`: kopiuje pliki, przestawia otwarte połączenie bazy i zapamiętuje nowy
/// katalog w rejestrze. Pliki ze starego miejsca znikają dopiero, gdy baza otworzy się w nowym.
fn relocate(db: &Db, dir: &str) -> AppResult<()> {
    // Pełna ścieżka w jednym zapisie: te same ukośniki, bez kropek i podwójnych separatorów.
    let to: PathBuf = Path::new(dir).components().collect();
    config::require_absolute(&to)?;
    let from = config::active_data_dir()?;
    if from == to {
        return Ok(());
    }
    // Blokada trzyma się do przestawienia: w tym czasie nikt nie zapisuje do bazy.
    let mut conn = db.lock()?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    config::move_data_dir(&from, &to)?;
    match crate::db::open(&to) {
        Ok(fresh) => {
            config::set_data_dir(&to)?;
            *conn = fresh
                .0
                .into_inner()
                .expect("świeżo otwarta baza bez blokady");
        }
        Err(error) => {
            // Nowa baza się nie otworzyła: cofnij kopię, stara zostaje w użyciu.
            for name in DATA_ITEMS {
                let _ = config::remove(&to.join(name));
            }
            return Err(error);
        }
    }
    drop(conn);
    for name in DATA_ITEMS {
        let _ = config::remove(&from.join(name));
    }
    Ok(())
}

/// Import w tle z postępem do interfejsu: `import-progress`, potem `import-done` albo `import-failed`.
fn start_import(app: &AppHandle, db: &Arc<Db>, count: Option<u32>) {
    let app = app.clone();
    let db = db.clone();
    tokio::spawn(async move {
        let reported = async {
            let creds = find_client().ok_or_else(|| AppError::Message(NO_CLIENT.into()))?;
            let (source, _) = LiveSource::open(&creds, ReconnectPolicy::default(), false).await?;
            let account = account_of(&source.current_summoner().await?);
            sync::import_history(&source, &db, &account, count, &|step| {
                let _ = app.emit("import-progress", step);
            })
            .await
        }
        .await;
        match reported {
            Ok(report) => {
                let _ = app.emit("import-done", report);
            }
            Err(error) => {
                let _ = app.emit("import-failed", error.to_string());
            }
        }
    });
}

/// Komunikat, gdy import jest niemożliwy, bo klient League nie działa.
const NO_CLIENT: &str =
    "Klient League nie jest uruchomiony — uruchom go i zaimportuj historię w ustawieniach.";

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
/// `None` — wszystkie. Postęp idzie zdarzeniem `import-progress`.
#[tauri::command]
pub async fn run_import(
    db: State<'_, Arc<Db>>,
    app: AppHandle,
    count: Option<u32>,
) -> AppResult<ImportReport> {
    let creds = find_client().ok_or_else(|| AppError::Message(NO_CLIENT.into()))?;
    let (source, _) = LiveSource::open(&creds, ReconnectPolicy::default(), false).await?;
    let account = account_of(&source.current_summoner().await?);
    let report = sync::import_history(&source, &db, &account, count, &|step| {
        let _ = app.emit("import-progress", step);
    })
    .await?;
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
pub async fn asset_url(db: State<'_, Arc<Db>>, kind: String, id: i64) -> AppResult<String> {
    let kind = AssetKind::parse(&kind)
        .ok_or_else(|| AppError::InvalidData(format!("nieznany rodzaj ikony: {kind}")))?;
    let data_dir = config::active_data_dir()?;
    let cache = AssetCache::new(&data_dir);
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
