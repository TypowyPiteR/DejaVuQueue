//! Komendy danych: folder danych, kopie ZIP, „Usuń wszystkie dane” i import historii.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter as _, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::mpsc::UnboundedSender;

use super::settings::{apply_config, settings_view};
use super::{ImportState, Latest, ToMachine};
use crate::config::{self, Config};
use crate::db::Db;
use crate::db::matches::count_matches;
use crate::error::{AppError, AppResult};
use crate::events::event;
use crate::flow::source::{LiveSource, Source};
use crate::flow::state::Input;
use crate::lcu::finder::find_client;
use crate::lcu::raw::CurrentSummoner;
use crate::lcu::ws::ReconnectPolicy;
use crate::model::{Account, RestoreReport, SettingsView};
use crate::sync::{self, account_of};
use crate::texts::text;

/// Zatrzymuje import i czeka, aż zadanie naprawdę się skończy.
pub(super) async fn stop_import(state: &ImportState) {
    let task = state.task.lock().ok().and_then(|mut slot| slot.take());
    if let Some(task) = task {
        task.abort();
        let _ = task.await;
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

/// „Usuń wszystkie dane”: czyści bazę, ikony, kopie poprzednich baz i ustawienia; aplikacja wraca
/// do pierwszego uruchomienia.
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
    let cfg = reset_data_folder(&db, &dir)?;
    // Ustawienia domyślne obowiązują także w działającym programie, nie od następnego startu.
    apply_config(&app, &cfg)?;
    let _ = to_machine.0.send(Input::SetupReset);
    Ok(())
}

/// Część „Usuń wszystkie dane” niezależna od okna: czyści bazę, ikony, kopie poprzednich baz
/// i uszkodzoną konfigurację oraz zapisuje ustawienia domyślne. Dziennik zdarzeń zostaje.
fn reset_data_folder(db: &Db, dir: &Path) -> AppResult<Config> {
    {
        let conn = db.lock()?;
        crate::db::wipe(&conn)?;
    }
    config::remove(&dir.join(config::ICONS_DIR))?;
    remove_leftover_data(dir)?;
    let cfg = Config::default();
    cfg.save(dir)?;
    Ok(cfg)
}

/// Usuwa z folderu danych kopie poprzednich baz (`backup-*.sqlite` wraz z plikami dziennika
/// SQLite) i uszkodzoną konfigurację — po „Usuń wszystkie dane” nie zostaje nic z historii,
/// notatek ani ustawień. Dziennik zdarzeń zostaje.
fn remove_leftover_data(dir: &Path) -> AppResult<()> {
    let _ = config::remove(&dir.join(format!("{}.broken", config::CONFIG_FILE)));
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if is_backup_name(name) {
            let _ = config::remove(&entry.path());
        }
    }
    Ok(())
}

/// Czy plik to kopia bazy (`backup-*.sqlite`) albo jej plik dziennika SQLite (`-wal`, `-shm`).
fn is_backup_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("backup-") else {
        return false;
    };
    rest.ends_with(".sqlite") || rest.ends_with(".sqlite-wal") || rest.ends_with(".sqlite-shm")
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
        &data_dir.join(config::CONFIG_FILE),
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
    import: State<'_, ImportState>,
    latest: State<'_, Arc<Latest>>,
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
    // Import pierwszego uruchomienia nie może dopisać meczów do podmienionej bazy.
    stop_import(&import).await;
    let data_dir = config::active_data_dir()?;
    let latest = latest.inner().clone();
    let report = import_report(
        &db,
        &data_dir,
        &latest,
        &to_machine.0,
        |cfg| apply_config(&handle, cfg),
        |latest| {
            // Baza jest teraz inna: widoki ze starej bazy znikają od razu, zanim przyjdzie stan
            // z supervisora; `Latest` czyści się razem z nimi, żeby gettery nie oddały starych.
            latest.clear_views();
            let _ = handle.emit(event::NOW, serde_json::Value::Null);
            let _ = handle.emit(event::POSTGAME, serde_json::Value::Null);
            let _ = handle.emit(event::LOBBY, serde_json::Value::Null);
        },
        &zip,
    )
    .await?;
    Ok(Some(report))
}

/// Ile czasu import czeka na potwierdzenie supervisora, że zadania w tle są wstrzymane,
/// zanim pójdzie dalej mimo braku potwierdzenia (np. gdy supervisor nie działa).
const RESTORE_BEGIN_TIMEOUT: Duration = Duration::from_secs(2);

/// Wstrzymuje automat na czas podmiany bazy: wysyła `RestoreBegin` z jednorazowym
/// potwierdzeniem i czeka na nie z limitem czasu.
async fn pause_machine_for_restore(input: &UnboundedSender<Input>, timeout: Duration) {
    let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
    let _ = input.send(Input::RestoreBegin(ack_tx));
    let _ = tokio::time::timeout(timeout, ack_rx).await;
}

/// Podmienia bazę na kopię i stosuje ustawienia z kopii; gdy baza się zmieniła, czyści widoki
/// starej bazy i każe automatowi przerysować ekrany. Automat dostaje `DatabaseReplaced` także
/// przy nieudanej podmianie, żeby zdjąć z niego wstrzymanie; wtedy baza i widoki zostają.
async fn import_report(
    db: &Db,
    data_dir: &Path,
    latest: &Latest,
    input: &UnboundedSender<Input>,
    apply: impl FnOnce(&Config) -> AppResult<()>,
    on_replaced: impl FnOnce(&Latest),
    zip: &Path,
) -> AppResult<RestoreReport> {
    pause_machine_for_restore(input, RESTORE_BEGIN_TIMEOUT).await;
    let restored = restore_in(db, zip, data_dir);
    let replaced = restored.is_ok();
    let outcome = match restored {
        Ok(report) => Config::load(data_dir).and_then(|cfg| apply(&cfg).map(|()| report)),
        Err(error) => Err(error),
    };
    if replaced {
        on_replaced(latest);
    }
    let _ = input.send(Input::DatabaseReplaced);
    if replaced {
        let _ = input.send(Input::LanguageChanged);
    }
    outcome
}

/// Podmienia bazę na tę z kopii: zamyka bieżącą (zapisuje dziennik i zwalnia plik), wczytuje
/// kopię i otwiera nową bazę. Przy błędzie stara baza wraca do użycia. Blokada bazy trzyma się
/// przez cały czas, więc nikt nie pisze w trakcie. Katalog danych podają wywołujący i testy.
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
                remove_data_items(to);
                return Err(error);
            }
            *conn = connection(fresh);
        }
        Err(error) => {
            // Nowa baza się nie otworzyła: cofnij kopię, stara zostaje w użyciu.
            remove_data_items(to);
            return Err(error);
        }
    }
    drop(conn);
    remove_data_items(from);
    Ok(())
}

/// Usuwa z folderu dane aplikacji (bazę, konfigurację i ikony) — przy cofaniu przenosin,
/// gdy nowe miejsce nie zostało przyjęte albo baza się w nim nie otworzyła.
fn remove_data_items(dir: &Path) {
    for name in config::DATA_ITEMS {
        let _ = config::remove(&dir.join(name));
    }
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
            let summoner = source.current_summoner().await?;
            let Some(account) = import_account(&summoner) else {
                return Ok(None);
            };
            sync::import_history(&source, &db, &account, Some(sync::FIRST_IMPORT), &|_| {})
                .await
                .map(Some)
        }
        .await;
        match &imported {
            Ok(Some(report)) => crate::journal::log(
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
            Ok(None) => {
                // Konto bez identyfikatora to brak konta [zgłoszenie 12, pkt 2] — historię dopełni
                // uzupełnianie braków, a mecz bez właściciela nie łamie CHECK w bazie.
                eprintln!("Import historii: konto klienta nie ma identyfikatora");
                crate::journal::log("import", "account-missing");
            }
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

/// Konto z odpowiedzi klienta; `None`, gdy odpowiedź nie ma identyfikatora (to samo, co brak
/// konta) — import nie może zapisać meczu z pustym właścicielem.
fn import_account(summoner: &CurrentSummoner) -> Option<Account> {
    (!summoner.puuid.trim().is_empty()).then(|| account_of(summoner))
}

#[cfg(test)]
fn folder() -> tempfile::TempDir {
    tempfile::TempDir::new().unwrap()
}

#[cfg(test)]
fn data_folder(id: i64) -> (tempfile::TempDir, Db) {
    use crate::db::matches::upsert_full;
    use crate::db::testdata::{OWNER, record, spec};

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

#[cfg(test)]
mod data_tests {
    use super::*;
    use crate::db::matches::has_match;

    const OK: fn(&Path) -> AppResult<()> = |_| Ok(());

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
            &other.path().join(config::CONFIG_FILE),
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

    #[test]
    fn an_account_without_an_identifier_is_not_imported() {
        assert!(import_account(&CurrentSummoner::default()).is_none());
        assert!(
            import_account(&CurrentSummoner {
                puuid: "  ".into(),
                ..CurrentSummoner::default()
            })
            .is_none()
        );
        let account = import_account(&CurrentSummoner {
            puuid: "konto".into(),
            game_name: "Nick".into(),
            tag_line: "TAG".into(),
            summoner_id: 7,
        })
        .unwrap();
        assert_eq!(
            (account.puuid.as_str(), account.game_name.as_str()),
            ("konto", "Nick")
        );
    }

    #[test]
    fn backups_are_recognised_with_their_sqlite_side_files() {
        assert!(is_backup_name("backup-20260101-000000.sqlite"));
        assert!(is_backup_name("backup-20260101-000000.sqlite-wal"));
        assert!(is_backup_name("backup-20260101-000000.sqlite-shm"));
        assert!(!is_backup_name("dejavu-queue.sqlite"));
        assert!(!is_backup_name("dejavu-queue.sqlite-wal"));
        assert!(!is_backup_name("config.json.broken"));
        assert!(!is_backup_name("backup-20260101-000000.txt"));
    }

    #[test]
    fn deleting_all_data_also_removes_backups_and_the_broken_config_but_keeps_the_journal() {
        let (current, db) = data_folder(1);
        let dir = current.path();
        let icons = dir.join(config::ICONS_DIR);
        std::fs::create_dir(&icons).unwrap();
        std::fs::write(icons.join("champion-1.png"), b"png").unwrap();
        for name in [
            "backup-20260101-000000.sqlite",
            "backup-20260101-000000.sqlite-wal",
            "backup-20260101-000000.sqlite-shm",
        ] {
            std::fs::write(dir.join(name), b"kopia").unwrap();
        }
        let broken = dir.join(format!("{}.broken", config::CONFIG_FILE));
        std::fs::write(&broken, b"{").unwrap();
        std::fs::write(dir.join(crate::journal::LOG_FILE), b"dziennik").unwrap();

        let cfg = reset_data_folder(&db, dir).unwrap();

        assert_eq!(cfg, Config::default());
        assert_eq!(Config::load(dir).unwrap(), Config::default());
        assert!(!has_match(&db.lock().unwrap(), 1).unwrap());
        assert!(!icons.exists());
        assert!(files_with(dir, "backup-").is_empty());
        assert!(!broken.exists());
        // Dziennik zdarzeń zostaje na dysku.
        assert!(dir.join(crate::journal::LOG_FILE).exists());
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;
    use crate::db::matches::has_match;
    use crate::model::LobbyView;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    fn input_label(input: &Input) -> &'static str {
        match input {
            Input::RestoreBegin(_) => "restore-begin",
            Input::DatabaseReplaced => "database-replaced",
            Input::LanguageChanged => "language-changed",
            _ => "other",
        }
    }

    /// Symuluje supervisora: odbiera `RestoreBegin`, potwierdza po `delay` i zbiera nazwy wejść,
    /// które przyszły po nim (najwyżej dwa).
    async fn answer_restore(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<Input>,
        delay: Duration,
        confirmed: Arc<AtomicBool>,
    ) -> Vec<&'static str> {
        let Some(Input::RestoreBegin(ack)) = rx.recv().await else {
            panic!("import nie wysłał RestoreBegin");
        };
        tokio::time::sleep(delay).await;
        confirmed.store(true, Ordering::SeqCst);
        let _ = ack.send(());
        let mut labels = Vec::new();
        while labels.len() < 2 {
            match tokio::time::timeout(Duration::from_millis(150), rx.recv()).await {
                Ok(Some(input)) => labels.push(input_label(&input)),
                _ => break,
            }
        }
        labels
    }

    #[tokio::test]
    async fn stop_import_aborts_and_waits_for_the_task() {
        let state = ImportState::default();
        let wrote = Arc::new(AtomicBool::new(false));
        let flag = wrote.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            flag.store(true, Ordering::Relaxed);
        });
        *state.task.lock().unwrap() = Some(handle);

        stop_import(&state).await;
        tokio::time::sleep(Duration::from_millis(120)).await;

        assert!(
            !wrote.load(Ordering::Relaxed),
            "zadanie importu dobiegło po zatrzymaniu"
        );
    }

    #[tokio::test]
    async fn restoring_goes_on_when_the_machine_does_not_answer() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<Input>();
        let started = std::time::Instant::now();

        pause_machine_for_restore(&tx, Duration::from_millis(30)).await;

        assert!(started.elapsed() >= Duration::from_millis(20));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn import_replaces_the_database_after_the_machine_confirms_and_redraws_once() {
        let (other, _other_db) = data_folder(2);
        let zips = folder();
        let zip = zips.path().join("kopia.zip");
        crate::backup::export_zip(
            &other.path().join(crate::db::DB_FILE),
            &other.path().join(config::CONFIG_FILE),
            &zip,
        )
        .unwrap();
        let (current, db) = data_folder(1);
        let latest = Latest::default();
        *latest.lobby.lock().unwrap() = Some(LobbyView {
            queue_name: "ARAM".into(),
            capacity: 5,
            members: Vec::new(),
        });
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Input>();
        let confirmed = Arc::new(AtomicBool::new(false));
        let applied = Arc::new(AtomicUsize::new(0));
        let reset = Arc::new(AtomicUsize::new(0));
        let seen_confirmed = Arc::new(AtomicBool::new(false));
        let apply_state = (applied.clone(), seen_confirmed.clone(), confirmed.clone());
        let reset_state = reset.clone();
        let import = import_report(
            &db,
            current.path(),
            &latest,
            &tx,
            move |_cfg| {
                apply_state.0.fetch_add(1, Ordering::SeqCst);
                apply_state
                    .1
                    .store(apply_state.2.load(Ordering::SeqCst), Ordering::SeqCst);
                Ok(())
            },
            move |latest| {
                reset_state.fetch_add(1, Ordering::SeqCst);
                latest.clear_views();
            },
            &zip,
        );
        let answer = answer_restore(&mut rx, Duration::from_millis(30), confirmed.clone());
        let (outcome, labels) = tokio::join!(import, answer);

        assert_eq!(outcome.unwrap().matches, 1);
        assert!(
            seen_confirmed.load(Ordering::SeqCst),
            "baza zmieniła się przed potwierdzeniem supervisora"
        );
        assert_eq!(applied.load(Ordering::SeqCst), 1);
        assert_eq!(reset.load(Ordering::SeqCst), 1);
        assert!(latest.lobby.lock().unwrap().is_none());
        assert_eq!(labels, ["database-replaced", "language-changed"]);
        let conn = db.lock().unwrap();
        assert!(has_match(&conn, 2).unwrap());
        assert!(!has_match(&conn, 1).unwrap());
    }

    #[tokio::test]
    async fn a_damaged_copy_keeps_the_database_and_still_releases_the_machine() {
        let (current, db) = data_folder(1);
        let zips = folder();
        let zip = zips.path().join("uszkodzona.zip");
        std::fs::write(&zip, b"to nie jest archiwum").unwrap();
        let latest = Latest::default();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Input>();
        let confirmed = Arc::new(AtomicBool::new(false));
        let applied = Arc::new(AtomicBool::new(false));
        let reset = Arc::new(AtomicBool::new(false));
        let apply_flag = applied.clone();
        let reset_flag = reset.clone();
        let import = import_report(
            &db,
            current.path(),
            &latest,
            &tx,
            move |_cfg| {
                apply_flag.store(true, Ordering::SeqCst);
                Ok(())
            },
            move |_latest| reset_flag.store(true, Ordering::SeqCst),
            &zip,
        );
        let answer = answer_restore(&mut rx, Duration::from_millis(1), confirmed);
        let (outcome, labels) = tokio::join!(import, answer);

        assert!(outcome.is_err());
        assert!(!applied.load(Ordering::SeqCst));
        assert!(!reset.load(Ordering::SeqCst));
        assert_eq!(labels, ["database-replaced"]);
        assert!(has_match(&db.lock().unwrap(), 1).unwrap());
    }
}
