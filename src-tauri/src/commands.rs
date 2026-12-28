//! Komendy wywoływane z interfejsu.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use tauri::{AppHandle, Emitter as _, Manager as _, State, Window};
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
    AssetCache, AssetKind, ItemMeta, champion_names as cached_champion_names, image_mime,
};
use crate::lcu::finder::find_client;
use crate::lcu::http::LcuClient;
use crate::lcu::ws::ReconnectPolicy;
use crate::model::{
    AppState, LobbyView, MatchPlayerDetail, NoteRecord, NowView, PlayerListRow, PlayerPage,
    PostgameView, RestoreReport, SettingsView,
};
use crate::sync::{self, account_of};
use crate::texts::{Lang, fill, text};
use crate::tray;
use crate::update::{self, PendingUpdate, Progress, ReleaseSource, Stage, Update};
use crate::window_size::WindowSize;

/// Ostatnio wysłane stan aplikacji i widoki — komendy oddają je bez czekania na zdarzenie.
#[derive(Default)]
pub struct Latest {
    pub app_state: Mutex<Option<AppState>>,
    pub now: Mutex<Option<NowView>>,
    pub postgame: Mutex<Option<PostgameView>>,
    /// Lobby klienta wysłane ostatnio; `None` — lobby nie ma (albo było i zniknęło).
    pub lobby: Mutex<Option<LobbyView>>,
}

/// Kanał do automatu stanów — tędy przyciski interfejsu podają mu wejścia.
pub struct ToMachine(pub UnboundedSender<Input>);

/// Import historii z pierwszego uruchomienia [D14]: uchwyt zadania w tle — „Usuń wszystkie dane”
/// przerywa je i czeka na koniec, żeby nie dopisało meczów po czyszczeniu [recenzja].
#[derive(Default)]
pub struct ImportState {
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// Zatrzymuje import i czeka, aż zadanie naprawdę się skończy.
async fn stop_import(state: &ImportState) {
    let task = state.task.lock().ok().and_then(|mut slot| slot.take());
    if let Some(task) = task {
        task.abort();
        let _ = task.await;
    }
}

/// Czy przy znalezieniu gry okno ma się pokazać i dostać fokus (ustawienie „Pokaż okno aplikacji
/// po wykryciu gry”); wspólne dla polecenia ustawień i automatu, bo zmienia się w trakcie.
pub struct WakeOnGame(pub Arc<AtomicBool>);

/// Ustawienia aplikacji i stan pierwszego uruchomienia.
#[tauri::command]
pub fn get_settings(app: AppHandle) -> AppResult<SettingsView> {
    settings_view(&app)
}

/// Zmienia ustawienia; `None` zostawia wartość bez zmian. Autostart jest od razu dopasowany
/// do nowego ustawienia, a zmiana języka od razu zastosowana (także w menu zasobnika). Rozmiar
/// okna [zgłoszenie 15, pkt 2]: pusty napis znaczy „największy mieszczący się na monitorze”, a wybrany
/// rozmiar jest od razu zastosowany do okna.
#[tauri::command]
pub fn set_settings(
    app: AppHandle,
    autostart: Option<bool>,
    check_updates: Option<bool>,
    language: Option<String>,
    wake_on_game: Option<bool>,
    window_size: Option<String>,
) -> AppResult<SettingsView> {
    let data_dir = config::active_data_dir()?;
    let mut cfg = Config::load(&data_dir)?;
    let was_autostart = cfg.autostart;
    let window_size_changed = window_size.is_some();
    let was_lang = cfg.lang();
    if let Some(value) = autostart {
        cfg.autostart = value;
    }
    if let Some(value) = check_updates {
        cfg.check_updates = value;
    }
    if let Some(value) = &language {
        cfg.language = Some(parse_lang(value)?);
    }
    if let Some(value) = &window_size {
        cfg.window_size = parse_window_size(value)?.map(|size| size.key());
    }
    if let Some(value) = wake_on_game {
        cfg.wake_on_game = value;
        if let Some(flag) = app.try_state::<WakeOnGame>() {
            flag.0.store(value, AtomicOrdering::Relaxed);
        }
    }
    cfg.save(&data_dir)?;
    if was_autostart != cfg.autostart && !crate::demo::enabled() {
        tray::sync_autostart(&cfg, &tray::PluginAutostart(app.clone()))?;
    }
    if cfg.lang() != was_lang {
        crate::texts::set_lang(cfg.lang());
        tray::set_language(&app);
        // Ekrany idą od nowa: krótkie nazwy trybów i przykładowe notatki demo są w nowym języku.
        if let Some(input) = app.try_state::<ToMachine>() {
            let _ = input.0.send(Input::LanguageChanged);
        }
        // Przykładowe notatki demo idą za językiem interfejsu, żeby ekrany demo były w jednym języku.
        if crate::demo::enabled()
            && let Some(db) = app.try_state::<Arc<Db>>()
        {
            let _ = crate::demo::relabel_notes(&db, cfg.lang());
        }
    }
    // Rozmiar okna: wybrany w ustawieniach jest stosowany od razu — także w demie sterowanym
    // skryptem (skrypt sam może chcieć to sprawdzić); tylko przy starcie takiego demy okno zostaje
    // skryptowi.
    if window_size_changed {
        let (chosen, _) = window_choices(&app, &cfg)?;
        if let Some(window) = app.get_webview_window("main") {
            let size = chosen.as_deref().and_then(WindowSize::from_key);
            crate::window_size::apply(&window, size)
                .map_err(|error| AppError::Message(error.to_string().into()))?;
        }
        let _ = app.emit("window-size", chosen);
    }
    settings_view(&app)
}

/// Rozmiar okna z ustawień [zgłoszenie 15, pkt 2] — nazwa jednego z trzech stałych rozmiarów albo
/// pusty napis (największy mieszczący się na monitorze); każda inna jest błędem.
fn parse_window_size(value: &str) -> AppResult<Option<WindowSize>> {
    match value {
        "" => Ok(None),
        other => WindowSize::from_key(other)
            .map(Some)
            .ok_or_else(|| AppError::core_args("core.error.unknownWindowSize", &[other])),
    }
}

/// Rozmiar okna zastosowany teraz (nazwa; `None` — okno swobodne) i rozmiary do wyboru w
/// ustawieniach — według monitora, na którym stoi okno główne.
fn window_choices(app: &AppHandle, cfg: &Config) -> AppResult<(Option<String>, Vec<String>)> {
    let monitor = app
        .get_webview_window("main")
        .and_then(|window| window.current_monitor().ok().flatten())
        .map(|monitor| *monitor.size());
    let chosen = crate::window_size::from_config(cfg, monitor).map(|size| size.key());
    let offered = crate::window_size::offered(monitor)
        .into_iter()
        .map(|size| size.key())
        .collect();
    Ok((chosen, offered))
}

/// Język z ustawień: „pl” albo „en”; każdy inny jest błędem.
fn parse_lang(value: &str) -> AppResult<Lang> {
    match value {
        "pl" => Ok(Lang::Pl),
        "en" => Ok(Lang::En),
        other => Err(AppError::core_args("core.error.unknownLanguage", &[other])),
    }
}

/// Okno wyboru folderu danych; `None`, gdy użytkownik je zamknął.
#[tauri::command]
pub async fn choose_data_dir(app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title(text("core.dialog.pickDataDir"))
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
pub async fn move_data_dir(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    new_dir: String,
) -> AppResult<SettingsView> {
    if crate::demo::enabled() {
        return Err(AppError::core_invalid("core.error.demoNoDataDirChange"));
    }
    relocate(&db, &new_dir)?;
    settings_view(&app)
}

/// Otwiera folder danych w Eksploratorze.
#[tauri::command]
pub fn open_data_dir(app: AppHandle) -> AppResult<()> {
    let dir = config::active_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|error| {
            AppError::core_system_args("core.error.openDataDir", &[&error.to_string()])
        })?;
    Ok(())
}

/// Koniec pierwszego uruchomienia [D14]: folder danych (ten sam, gdy `None`). Import
/// najnowszych meczów rusza w tle; bez klienta League ustawienia i tak są zapisane, a historię
/// dopełnia uzupełnianie braków przy pierwszym połączeniu z klientem.
#[tauri::command]
pub async fn complete_setup(
    db: State<'_, Arc<Db>>,
    to_machine: State<'_, ToMachine>,
    import: State<'_, ImportState>,
    data_dir: Option<String>,
) -> AppResult<()> {
    if let Some(dir) = data_dir.filter(|dir| !dir.is_empty()) {
        // Tryb demo nie rusza wskaźnika folderu danych w rejestrze — z niego korzysta prawdziwa
        // aplikacja; jak przy zmianie folderu w ustawieniach.
        if crate::demo::enabled() {
            return Err(AppError::core_invalid("core.error.demoNoDataDirChange"));
        }
        relocate(&db, &dir)?;
    }
    let dir = config::active_data_dir()?;
    let mut cfg = Config::load(&dir)?;
    cfg.setup_done = true;
    cfg.save(&dir)?;
    let _ = to_machine.0.send(Input::SetupCompleted);
    if !crate::demo::enabled() {
        start_import(&db, &import);
    }
    Ok(())
}

/// „Usuń wszystkie dane”: czyści bazę, ikony i ustawienia; aplikacja wraca do pierwszego uruchomienia.
#[tauri::command]
pub async fn delete_all_data(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    to_machine: State<'_, ToMachine>,
    import: State<'_, ImportState>,
) -> AppResult<()> {
    // Import pierwszego uruchomienia nie może dopisać meczów po czyszczeniu.
    stop_import(&import).await;
    let dir = config::active_data_dir()?;
    {
        let conn = db.lock()?;
        crate::db::wipe(&conn)?;
    }
    config::remove(&dir.join("ikony"))?;
    let cfg = Config::default();
    cfg.save(&dir)?;
    // Ustawienia domyślne obowiązują także w działającym programie, nie od następnego startu.
    apply_config(&app, &cfg)?;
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
            .set_title(text("core.dialog.saveBackup"))
            .set_file_name("deja-queue-dane.zip")
            .add_filter(text("core.dialog.zipFilter"), &["zip"])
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
        return Err(AppError::core_invalid("core.error.demoNoRestore"));
    }
    // Uchwyt do ustawień po imporcie: `app` przechodzi do zamknięcia okna dialogowego.
    let handle = app.clone();
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title(text("core.dialog.pickBackup"))
            .add_filter(text("core.dialog.zipFilter"), &["zip"])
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
    // Kopia niesie własne ustawienia: język rdzenia, zasobnik i autostart idą za nią.
    let cfg = Config::load(&config::active_data_dir()?)?;
    apply_config(&handle, &cfg)?;
    // Baza jest teraz inna: ekrany trzeba pokazać od nowa.
    let _ = to_machine.0.send(Input::BackfillDone);
    let _ = to_machine.0.send(Input::LanguageChanged);
    Ok(Some(report))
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
    let found = update::check(&source, crate::VERSION).await?;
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
        .ok_or_else(|| AppError::core("core.error.checkUpdateFirst"))?;
    let source = source.inner().clone();
    tokio::spawn(async move {
        match install_checked(&app, &source, &update).await {
            Ok(()) => restart(&app),
            Err(error) => {
                // Nieudane pobranie/weryfikacja: znaleziona wersja wraca do slotu, żeby ponowne
                // „Pobierz i zainstaluj” działało bez nowego sprawdzania [recenzja pełna].
                if let Some(slot) = app.try_state::<PendingUpdate>()
                    && let Ok(mut slot) = slot.lock()
                {
                    *slot = Some(update);
                }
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
    let bytes = update::download(update, &move |percent| {
        let _ = reporting.emit(
            "update-progress",
            Progress {
                stage: Stage::Downloading,
                detail: Some(percent),
            },
        );
    })
    .await?;
    progress(Stage::Installing, None);
    update::verify(&source.public_key, &bytes, &update.signature)?;
    let name = std::env::current_exe()?
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::core("core.error.unknownProgramName"))?;
    update::install(&update::extract_executable(&bytes, &name)?).map(|_| ())
}

/// Argumenty startowe programu po restarcie: te, którymi uruchomiono bieżący proces, bez
/// `--after-pid` i jego wartości — demo zostaje demem, autostart autostartem.
fn restart_args(args: impl IntoIterator<Item = String>, autostart: bool) -> Vec<String> {
    let mut kept = Vec::new();
    let mut skip_value = false;
    for argument in args {
        if skip_value {
            skip_value = false;
        } else if argument == "--after-pid" {
            skip_value = true;
        } else if !autostart && argument == "--autostart" {
            // „Restartuj” z okna: użytkownik siedzi przy oknie, więc nowy program ma je pokazać.
        } else {
            kept.push(argument);
        }
    }
    kept
}

/// Startuje nowy program i kończy ten; nowy czeka na zakończenie starego (`--after-pid`).
/// Po aktualizacji program startuje tak jak przed nią — także z `--autostart`, jeśli tak działał.
fn restart(app: &AppHandle) {
    let failed = |message: String| {
        let _ = app.emit("update-failed", message);
    };
    let Ok(exe) = std::env::current_exe() else {
        return failed(text("core.error.unknownProgramFile"));
    };
    match spawn_replacement(exe, true) {
        Ok(_) => app.exit(0),
        Err(error) => failed(fill(
            &text("core.error.restartFailed"),
            &[&error.to_string()],
        )),
    }
}

/// Nowy proces tego programu: dostał argumenty startowe bieżącego i czeka na jego zamknięcie.
fn spawn_replacement(exe: PathBuf, autostart: bool) -> std::io::Result<std::process::Child> {
    let mut command = std::process::Command::new(exe);
    command.args(restart_args(std::env::args().skip(1), autostart));
    command
        .arg("--after-pid")
        .arg(std::process::id().to_string());
    command.spawn()
}

/// „Restartuj” z paska okna [zgłoszenie 9, pkt 1]: restart całego programu. Nieudany start
/// zgłasza ekran „Coś poszło nie tak” z przyczyną. W budowaniu deweloperskim zakończenie procesu
/// kończyłoby sesję deweloperską (`tauri dev` gasi wtedy serwer, z którego ładuje się interfejs),
/// więc tam przeładowywany jest sam interfejs.
#[tauri::command]
pub fn restart_app(app: AppHandle, to_machine: State<'_, ToMachine>) {
    // Stała, nie `cfg`: obie gałęzie mają być zawsze kompilowane i sprawdzane.
    const DEV_BUILD: bool = cfg!(dev);
    if DEV_BUILD {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.eval("window.location.reload()");
        }
        return;
    }
    let failed = |message: String| {
        let _ = to_machine.0.send(Input::Problem(message));
    };
    let Ok(exe) = std::env::current_exe() else {
        return failed(text("core.error.unknownProgramFile"));
    };
    // Bez `--autostart`: ktoś kliknął „Restartuj” w oknie i chce je zobaczyć po restarcie.
    match spawn_replacement(exe, false) {
        Ok(_) => app.exit(0),
        Err(error) => failed(fill(
            &text("core.error.restartFailed"),
            &[&error.to_string()],
        )),
    }
}

/// Podmienia bazę na tę z kopii: zamyka bieżącą (zapisuje dziennik i zwalnia plik), wczytuje
/// kopię i otwiera nową bazę. Przy błędzie stara baza wraca do użycia. Blokada bazy trzyma się
/// przez cały czas, więc nikt nie pisze w trakcie.
fn restore(db: &Db, zip: &Path) -> AppResult<RestoreReport> {
    let data_dir = config::active_data_dir()?;
    restore_in(db, zip, &data_dir)
}

/// Jak [`restore`], w podanym katalogu danych — testy podają folder tymczasowy.
fn restore_in(db: &Db, zip: &Path, data_dir: &Path) -> AppResult<RestoreReport> {
    let mut conn = db.lock()?;
    let old = std::mem::replace(&mut *conn, rusqlite::Connection::open_in_memory()?);
    drop(old);
    let backup_file = match crate::backup::import_zip(zip, data_dir) {
        Ok(backup_file) => backup_file,
        Err(error) => {
            *conn = reopen(data_dir)?;
            return Err(error);
        }
    };
    match crate::db::open(data_dir) {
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
                undo_restore(data_dir, name);
            }
            *conn = reopen(data_dir)?;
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

fn settings_view(app: &AppHandle) -> AppResult<SettingsView> {
    let data_dir = config::active_data_dir()?;
    let cfg = Config::load(&data_dir)?;
    let (window_size, window_sizes) = window_choices(app, &cfg)?;
    Ok(SettingsView {
        autostart: cfg.autostart,
        check_updates: cfg.check_updates,
        data_dir: data_dir.to_string_lossy().into_owned(),
        setup_done: cfg.setup_done,
        language: cfg.lang(),
        wake_on_game: cfg.wake_on_game,
        window_size,
        window_sizes,
        version: crate::VERSION.to_string(),
    })
}

/// Dopasowuje działający program do zapisanej konfiguracji: język rdzenia i zasobnika,
/// pokazywanie okna po wykryciu gry i autostart (poza trybem demo, który nie dotyka autostartu
/// użytkownika).
fn apply_config(app: &AppHandle, cfg: &Config) -> AppResult<()> {
    crate::texts::set_lang(cfg.lang());
    tray::set_language(app);
    if let Some(flag) = app.try_state::<WakeOnGame>() {
        flag.0.store(cfg.wake_on_game, AtomicOrdering::Relaxed);
    }
    if !crate::demo::enabled() {
        tray::sync_autostart(cfg, &tray::PluginAutostart(app.clone()))?;
    }
    Ok(())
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
    relocate_in(db, &from, &to, &config::set_data_dir)?;
    // Dziennik zdarzeń pisze się od teraz do nowego folderu; stary plik zostaje w poprzednim.
    crate::journal::start(&to);
    crate::journal::log("data-dir", "changed");
    Ok(())
}

/// Przenosi dane z `from` do `to` i przestawia otwarte połączenie na nową bazę; `remember`
/// zapamiętuje nowy katalog (w rejestrze). Gdy to się nie uda, w `to` nie zostaje nic.
/// Testy podają foldery tymczasowe i `remember`, który zawsze się uda.
fn relocate_in(
    db: &Db,
    from: &Path,
    to: &Path,
    remember: &dyn Fn(&Path) -> AppResult<()>,
) -> AppResult<()> {
    if from == to {
        return Ok(());
    }
    // Blokada trzyma się do przestawienia: w tym czasie nikt nie zapisuje do bazy.
    let mut conn = db.lock()?;
    // Punkt kontrolny dziennika przed kopią: „zajęte” znaczy, że ktoś jeszcze czyta bazę i plik
    // główny byłby niepełny.
    let (busy, _, _): (i64, i64, i64) =
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    if busy != 0 {
        return Err(AppError::core("core.error.databaseBusy"));
    }
    config::move_data_dir(from, to)?;
    match crate::db::open(to) {
        Ok(fresh) => {
            if let Err(error) = remember(to) {
                // Bez wpisu w rejestrze program szukałby danych w starym miejscu: w nowym
                // nie może zostać połowa przeniesionych danych.
                drop(fresh);
                for name in DATA_ITEMS {
                    let _ = config::remove(&to.join(name));
                }
                return Err(error);
            }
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

/// Import najnowszych meczów przy pierwszym uruchomieniu, w tle. Błąd trafia tylko do wyjścia
/// błędów: historię dopełnia uzupełnianie braków przy pierwszym połączeniu z klientem.
fn start_import(db: &Arc<Db>, state: &ImportState) {
    if let Some(previous) = state.task.lock().ok().and_then(|mut slot| slot.take()) {
        previous.abort();
    }
    let db = db.clone();
    let handle = tokio::spawn(async move {
        let Some(creds) = tokio::task::spawn_blocking(find_client)
            .await
            .ok()
            .flatten()
        else {
            eprintln!("Import historii: klient League nie jest uruchomiony");
            crate::journal::log("import", "no-client");
            return;
        };
        let imported = async {
            let (source, _) = LiveSource::open(&creds, ReconnectPolicy::default(), false).await?;
            let account = account_of(&source.current_summoner().await?);
            sync::import_history(&source, &db, &account, Some(sync::FIRST_IMPORT), &|_| {}).await
        }
        .await;
        match &imported {
            Ok(report) => crate::journal::log(
                "import",
                format!(
                    "fetched={} existing={} filtered={} new_players={} failed={}",
                    report.fetched,
                    report.skipped_existing,
                    report.skipped_filtered,
                    report.new_players,
                    report.failed
                ),
            ),
            Err(error) => {
                eprintln!("Import historii: {error}");
                crate::journal::log("import", format!("failed kind={}", error.kind()));
            }
        }
    });
    if let Ok(mut slot) = state.task.lock() {
        *slot = Some(handle);
    }
}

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

/// Lobby klienta ostatnio wysłane interfejsowi; `None`, gdy klient nie ma lobby.
#[tauri::command]
pub fn get_lobby(latest: State<'_, Arc<Latest>>) -> Option<LobbyView> {
    latest.lobby.lock().ok().and_then(|view| view.clone())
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
    let in_progress = latest.app_state.lock().ok().and_then(|state| {
        state.as_ref().and_then(|state| {
            matches!(
                state.phase.as_deref(),
                Some("ChampSelect" | "GameStart" | "InProgress" | "Reconnect")
            )
            .then_some(state.game_id)
            .flatten()
        })
    });
    crate::db::players::player_page(&conn, &owner, &puuid, in_progress)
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
    let names = perks.into_iter().map(|perk| (perk.id, perk.name)).collect();
    // Znane runy nazywa wbudowana tabela w języku interfejsu; resztę klient [zgłoszenie 5, pkt 10].
    Ok(crate::runes::merged(crate::texts::lang(), names))
}

/// Klient League do jednorazowych odczytów; `NotFound`, gdy klient nie działa.
fn client() -> AppResult<LcuClient> {
    let creds = find_client().ok_or(LcuError::NotFound)?;
    LcuClient::new(&creds)
}

/// Scena trybu demo po nazwie — narzędzie do testów przez port debugowania, nie przycisk
/// programu: `invoke("demo_scene", { name: "game5" })` ustawia stan źródła demo od razu i go
/// trzyma, aż inna scena albo `cycle` go zmieni. Poza trybem demo błąd jak dla innych poleceń
/// demo; nieznana nazwa — `core.error.unknownDemoScene`.
#[tauri::command]
pub async fn demo_scene(to_machine: State<'_, ToMachine>, name: String) -> AppResult<()> {
    crate::demo::run_scene(&name, Some(&to_machine.0)).await
}

/// Ikona jako adres `data:image/…;base64,…` (portrety postaci to PNG, ikony przywoływaczy JPEG).
/// Bez klienta League i bez ikony w pamięci podręcznej odpowiada `NotFound` — interfejs pokazuje
/// wtedy kafelek z literą.
#[tauri::command]
pub async fn asset_url(db: State<'_, Arc<Db>>, kind: String, id: i64) -> AppResult<String> {
    let kind = AssetKind::parse(&kind)
        .ok_or_else(|| AppError::core_invalid_args("core.error.unknownAssetKind", &[&kind]))?;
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
        "data:{};base64,{}",
        image_mime(kind, &bytes),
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
        Err(error) => Err(AppError::core_invalid_args(
            "core.error.backgroundTaskFailed",
            &[&error.to_string()],
        )),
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

#[cfg(test)]
mod data_tests {
    use super::*;
    use crate::db::matches::{has_match, upsert_full};
    use crate::db::testdata::{OWNER, record, spec};

    const OK: fn(&Path) -> AppResult<()> = |_| Ok(());

    fn folder() -> tempfile::TempDir {
        tempfile::TempDir::new().unwrap()
    }

    #[test]
    fn a_restart_hands_the_new_program_the_arguments_this_one_was_started_with() {
        // Demo ma zostać demem; `--after-pid` z wartością odpada.
        let args = || {
            [
                "--demo",
                "--after-pid",
                "4242",
                "--demo-debug-port=9222",
                "--autostart",
            ]
            .map(String::from)
        };

        // Po aktualizacji program startuje tak jak przed nią: autostart zostaje.
        assert_eq!(
            restart_args(args(), true),
            ["--demo", "--demo-debug-port=9222", "--autostart"]
        );
        // „Restartuj” z okna: użytkownik siedzi przy oknie, więc nowy program ma je pokazać —
        // `--autostart` odpada, bo inaczej okno zniknęłoby do zasobnika zaraz po restarcie
        // (uwaga recenzenta).
        assert_eq!(
            restart_args(args(), false),
            ["--demo", "--demo-debug-port=9222"]
        );
        // `--after-pid` na końcu bez wartości też nic nie psuje.
        assert_eq!(
            restart_args(["--demo".into(), "--after-pid".into()], true),
            ["--demo"]
        );
    }

    fn data_folder(id: i64) -> (tempfile::TempDir, Db) {
        let dir = folder();
        let db = crate::db::open(dir.path()).unwrap();
        upsert_full(
            &db.lock().unwrap(),
            &record(
                id,
                1000 + id,
                Some(true),
                &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
            ),
        )
        .unwrap();
        (dir, db)
    }

    fn files_with(dir: &Path, part: &str) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(part))
            .collect()
    }

    #[test]
    fn relocation_moves_the_data_and_reopens_the_database() {
        let to = folder();
        let (from, db) = data_folder(1);

        relocate_in(&db, from.path(), to.path(), &OK).unwrap();

        assert!(has_match(&db.lock().unwrap(), 1).unwrap());
        assert!(to.path().join(crate::db::DB_FILE).exists());
        assert!(!from.path().join(crate::db::DB_FILE).exists());
    }

    #[test]
    fn relocation_leaves_nothing_in_the_new_folder_when_it_cannot_be_remembered() {
        let to = folder();
        let (from, db) = data_folder(1);
        let refusing = |_: &Path| Err(AppError::core("core.error.dataDirAbsolute"));

        let outcome = relocate_in(&db, from.path(), to.path(), &refusing);

        assert!(outcome.is_err());
        assert!(files_with(to.path(), "sqlite").is_empty());
        // Stara baza zostaje w użyciu.
        assert!(has_match(&db.lock().unwrap(), 1).unwrap());
        assert!(from.path().join(crate::db::DB_FILE).exists());
    }

    #[test]
    fn relocation_refuses_a_folder_that_already_has_a_database() {
        let (to, _other) = data_folder(2);
        let (from, db) = data_folder(1);

        let outcome = relocate_in(&db, from.path(), to.path(), &OK);

        assert!(outcome.is_err());
        assert!(has_match(&db.lock().unwrap(), 1).unwrap());
        assert!(from.path().join(crate::db::DB_FILE).exists());
    }

    #[test]
    fn relocation_to_the_same_folder_changes_nothing() {
        let (from, db) = data_folder(1);

        relocate_in(&db, from.path(), from.path(), &OK).unwrap();

        assert!(has_match(&db.lock().unwrap(), 1).unwrap());
    }

    #[test]
    fn restore_replaces_the_database_and_keeps_the_previous_one_as_a_backup() {
        let (other, _other_db) = data_folder(2);
        let zips = folder();
        let zip = zips.path().join("kopia.zip");
        let (current, db) = data_folder(1);
        crate::backup::export_zip(
            &other.path().join(crate::db::DB_FILE),
            &other.path().join("config.json"),
            &zip,
        )
        .unwrap();

        let report = restore_in(&db, &zip, current.path()).unwrap();

        assert_eq!(report.matches, 1);
        let conn = db.lock().unwrap();
        assert!(has_match(&conn, 2).unwrap());
        assert!(!has_match(&conn, 1).unwrap());
        drop(conn);
        assert_eq!(files_with(current.path(), "backup-").len(), 1);
    }

    #[test]
    fn restore_of_a_damaged_copy_leaves_the_database_as_it_was() {
        let zips = folder();
        let zip = zips.path().join("uszkodzona.zip");
        let (current, db) = data_folder(1);
        std::fs::write(&zip, b"to nie jest archiwum").unwrap();

        let outcome = restore_in(&db, &zip, current.path());

        assert!(outcome.is_err());
        assert!(has_match(&db.lock().unwrap(), 1).unwrap());
        assert!(files_with(current.path(), "backup-").is_empty());
    }

    #[test]
    fn undo_restore_brings_the_previous_database_back() {
        let dir = folder();
        let db_file = dir.path().join(crate::db::DB_FILE);
        std::fs::write(
            dir.path().join("backup-20260101-000000.sqlite"),
            b"poprzednia",
        )
        .unwrap();
        std::fs::write(&db_file, b"nowa").unwrap();

        undo_restore(dir.path(), "backup-20260101-000000.sqlite");

        assert_eq!(std::fs::read(&db_file).unwrap(), b"poprzednia");
        assert!(!dir.path().join("backup-20260101-000000.sqlite").exists());
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn a_window_size_setting_is_one_of_the_three_sizes_or_automatic() {
        use crate::window_size::SIZES;

        assert_eq!(parse_window_size("").unwrap(), None);
        assert_eq!(parse_window_size("1344x840").unwrap(), Some(SIZES[0]));
        assert_eq!(parse_window_size("2688x1680").unwrap(), Some(SIZES[2]));
        let error = parse_window_size("1920x1080").unwrap_err();
        assert_eq!(error.to_string(), "nieznany rozmiar okna: 1920x1080");
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[tokio::test]
    async fn stop_import_aborts_and_waits_for_the_task() {
        let state = ImportState::default();
        let wrote = Arc::new(AtomicBool::new(false));
        let flag = wrote.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
            flag.store(true, Ordering::Relaxed);
        });
        *state.task.lock().unwrap() = Some(handle);

        stop_import(&state).await;
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;

        assert!(
            !wrote.load(Ordering::Relaxed),
            "zadanie importu dobiegło po zatrzymaniu"
        );
    }
}
