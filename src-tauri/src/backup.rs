//! Kopia zapasowa danych w jednym pliku ZIP: migawka bazy, konfiguracja i numer wersji formatu.
//! Eksport i import odbywają się lokalnie — plik nie jest nigdzie wysyłany.

use std::io::{Read, Write, copy};
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{AppError, AppResult};
use crate::journal::civil_from_days;

/// Wpisy pliku ZIP; baza leży w katalogu danych pod tą samą nazwą.
const DATABASE: &str = crate::db::DB_FILE;
const CONFIG: &str = crate::config::CONFIG_FILE;
const VERSION_FILE: &str = "wersja.txt";
/// Pliki bazy: sam plik główny i jego dziennik WAL. Razem wędrują pod nazwę kopii i z powrotem.
const SIDES: [&str; 3] = ["", "-wal", "-shm"];
/// Wersja formatu kopii zapisywana przez tę wersję aplikacji — tylko taką import umie czytać.
const VERSION: &str = "1";
/// Górny limit małych wpisów kopii (konfiguracja, numer wersji) — większych nie czytamy do pamięci.
const MAX_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
/// Górny limit bazy w kopii — znacznie więcej, niż zajmuje historia jednego gracza.
const MAX_DATABASE_BYTES: u64 = 512 * 1024 * 1024;
/// Tabele aplikacji, które musi mieć baza z kopii.
const TABLES: [&str; 6] = [
    "account",
    "player",
    "match",
    "match_player",
    "note",
    "game_data",
];

/// Zapisuje kopię danych do `dest`: migawkę bazy, konfigurację (jeśli jest) i numer wersji formatu.
/// Migawka powstaje przez `VACUUM INTO` z osobnego połączenia tylko do odczytu — jest spójna
/// nawet wtedy, gdy aplikacja właśnie pisze do bazy.
pub fn export_zip(db_path: &Path, config_path: &Path, dest: &Path) -> AppResult<()> {
    let snapshot = tempfile::NamedTempFile::new()?;
    let source = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let quoted = snapshot.path().to_string_lossy().replace('\'', "''");
    source.execute(&format!("VACUUM INTO '{quoted}'"), [])?;
    drop(source);

    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // Piszemy do pliku tymczasowego obok celu i podmieniamy na końcu: błąd w trakcie nie
    // zostawia uciętej kopii zamiast starej [recenzja pełna].
    let dir = dest
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let mut tmp = match dir {
        Some(dir) => tempfile::NamedTempFile::new_in(dir)?,
        None => tempfile::NamedTempFile::new()?,
    };
    {
        let mut zip = ZipWriter::new(tmp.as_file_mut());
        zip.start_file(DATABASE, options).map_err(zip_error)?;
        copy(&mut std::fs::File::open(snapshot.path())?, &mut zip)?;
        if config_path.exists() {
            zip.start_file(CONFIG, options).map_err(zip_error)?;
            copy(&mut std::fs::File::open(config_path)?, &mut zip)?;
        }
        zip.start_file(VERSION_FILE, options).map_err(zip_error)?;
        zip.write_all(VERSION.as_bytes())?;
        zip.finish().map_err(zip_error)?;
    }
    if let Err(error) = tmp.persist(dest) {
        // Windows: podmiana pliku, który ktoś trzyma otwarty, bywa odmówiona — wtedy kopiujemy
        // gotowy ZIP na cel (błąd w trakcie zapisu i tak nie zostawia uciętej kopii).
        std::fs::copy(error.file.path(), dest)?;
    }
    Ok(())
}

/// Błąd pliku ZIP jako błąd aplikacji.
fn zip_error(error: zip::result::ZipError) -> AppError {
    AppError::core_invalid_args("core.error.backupPrefix", &[&error.to_string()])
}

/// Wczytuje dane z pliku ZIP do katalogu danych: bazę i konfigurację (jeśli jest). Poprzednia
/// baza zostaje pod nazwą `backup-<data i czas>.sqlite` (z numerem, gdy ta sama sekunda ma już
/// swoją kopię); wynikiem jest ta nazwa, gdy było co zastępować. Baza z kopii jest sprawdzana,
/// zanim cokolwiek się zmieni — błędna kopia nie rusza bieżących danych. Tego, czego nie ma
/// w kopii, ta funkcja nie dotyka; wywołujący otwiera bazę ponownie.
pub fn import_zip(zip_path: &Path, data_dir: &Path) -> AppResult<Option<String>> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive =
        ZipArchive::new(file).map_err(|_| AppError::core_invalid("core.error.backupNotZip"))?;

    let version = read_entry(&mut archive, VERSION_FILE)?
        .ok_or_else(|| AppError::core_invalid("core.error.backupNoVersion"))?;
    let version = String::from_utf8_lossy(&version).trim().to_string();
    if version != VERSION {
        return Err(AppError::core_invalid_args(
            "core.error.backupVersion",
            &[&version, VERSION],
        ));
    }
    // Uszkodzona konfiguracja w kopii nie blokuje importu bazy: zostaje bieżąca. Pusty obiekt
    // albo plik z nowszej wersji też nie nadpisze bieżących ustawień domyślnymi.
    let config =
        read_entry(&mut archive, CONFIG)?.filter(|bytes| crate::config::valid_backup_config(bytes));

    // Baza trafia najpierw do pliku tymczasowego w katalogu danych i jest sprawdzana.
    let extracted = tempfile::Builder::new()
        .prefix("dejavu-queue-import-")
        .tempfile_in(data_dir)?;
    let copied = copy(
        &mut archive
            .by_name(DATABASE)
            .map_err(|_| AppError::core_invalid("core.error.backupNoDatabase"))?
            .take(MAX_DATABASE_BYTES + 1),
        &mut std::fs::File::create(extracted.path())?,
    )?;
    if copied > MAX_DATABASE_BYTES {
        return Err(AppError::core_invalid("core.error.backupDatabaseCorrupt"));
    }
    check_database(extracted.path())?;

    // Konfiguracja z kopii ląduje obok jako plik tymczasowy, zanim cokolwiek zmienimy w danych:
    // błąd zapisu nie rusza bieżącej bazy ani ustawień. Podmieniamy ją dopiero po bazie,
    // atomowo tym samym mechanizmem (plik tymczasowy + zmiana nazwy).
    let staged_config = match config {
        Some(bytes) => {
            let path = data_dir.join(format!("{CONFIG}.tmp"));
            std::fs::write(&path, bytes)?;
            Some(path)
        }
        None => None,
    };

    // Dopiero teraz podmieniamy pliki.
    let current = data_dir.join(DATABASE);
    let backup = if current.exists() {
        let name = backup_name(data_dir);
        if let Err(error) = std::fs::rename(&current, data_dir.join(&name)) {
            remove_staged(staged_config.as_deref());
            return Err(error.into());
        }
        // Dziennik poprzedniej bazy idzie razem z nią.
        for suffix in ["-wal", "-shm"] {
            let side = data_dir.join(format!("{DATABASE}{suffix}"));
            if side.exists() {
                let _ = std::fs::rename(&side, data_dir.join(format!("{name}{suffix}")));
            }
        }
        Some(name)
    } else {
        None
    };
    if let Err(error) = extracted.persist_noclobber(&current) {
        if let Some(name) = &backup {
            restore_previous(data_dir, name);
        }
        remove_staged(staged_config.as_deref());
        return Err(error.error.into());
    }
    if let Some(staged) = staged_config
        && let Err(error) = std::fs::rename(&staged, data_dir.join(CONFIG))
    {
        let _ = std::fs::remove_file(&staged);
        rollback_database(data_dir, backup.as_deref());
        return Err(error.into());
    }
    Ok(backup)
}

/// Usuwa przygotowany plik tymczasowy konfiguracji.
fn remove_staged(staged: Option<&Path>) {
    if let Some(path) = staged {
        let _ = std::fs::remove_file(path);
    }
}

/// Przywraca poprzednią bazę spod nazwy kopii — razem z jej `-wal` i `-shm`.
fn restore_previous(data_dir: &Path, backup: &str) {
    for suffix in SIDES {
        let source = data_dir.join(format!("{backup}{suffix}"));
        if source.exists() {
            let _ = std::fs::rename(source, data_dir.join(format!("{DATABASE}{suffix}")));
        }
    }
}

/// Cofa podmianę bazy po nieudanym dalszym kroku: usuwa bazę z kopii razem z plikami
/// pomocniczymi i przywraca poprzednią bazę spod nazwy kopii, jeśli była.
fn rollback_database(data_dir: &Path, backup: Option<&str>) {
    for suffix in SIDES {
        let _ = std::fs::remove_file(data_dir.join(format!("{DATABASE}{suffix}")));
    }
    if let Some(name) = backup {
        restore_previous(data_dir, name);
    }
}

/// Nazwa kopii poprzedniej bazy: `backup-<data i czas>.sqlite`, a gdy taka kopia już jest
/// (drugi import w tej samej sekundzie) — z kolejnym numerem `-1`, `-2`, ….
fn backup_name(data_dir: &Path) -> String {
    let stamp = timestamp();
    let mut name = format!("backup-{stamp}.sqlite");
    let mut number = 1;
    while SIDES
        .iter()
        .any(|suffix| data_dir.join(format!("{name}{suffix}")).exists())
    {
        name = format!("backup-{stamp}-{number}.sqlite");
        number += 1;
    }
    name
}

/// Czyta wpis archiwum; `None`, gdy go nie ma.
fn read_entry<R: std::io::Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
) -> AppResult<Option<Vec<u8>>> {
    match archive.by_name(name) {
        Ok(entry) => {
            let mut bytes = Vec::new();
            entry
                .take(MAX_ENTRY_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| {
                    AppError::core_invalid_args("core.error.backupEntryUnreadable", &[name])
                })?;
            if bytes.len() as u64 > MAX_ENTRY_BYTES {
                return Err(AppError::core_invalid_args(
                    "core.error.backupEntryUnreadable",
                    &[name],
                ));
            }
            Ok(Some(bytes))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(_) => Err(AppError::core_invalid_args(
            "core.error.backupEntryCorrupt",
            &[name],
        )),
    }
}

/// Baza z kopii ma się dać otworzyć, ma być cała i nie może pochodzić z nowszej wersji schematu.
fn check_database(path: &Path) -> AppResult<()> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| AppError::core_invalid("core.error.backupNotDatabase"))?;
    let check: String = conn
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|_| AppError::core_invalid("core.error.backupNotDatabase"))?;
    if check != "ok" {
        return Err(AppError::core_invalid("core.error.backupDatabaseCorrupt"));
    }
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > crate::db::schema_version() {
        return Err(AppError::core_invalid("core.error.backupFromNewer"));
    }
    // Pusty plik albo baza bez tabel aplikacji nie jest kopią tej aplikacji.
    if version < 1 {
        return Err(AppError::core_invalid("core.error.backupNotDatabase"));
    }
    let placeholders = TABLES.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let found: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ({placeholders})"
        ),
        rusqlite::params_from_iter(TABLES),
        |row| row.get(0),
    )?;
    if found != TABLES.len() as i64 {
        return Err(AppError::core_invalid("core.error.backupNotDatabase"));
    }
    Ok(())
}

/// Znacznik czasu `yyyyMMdd-HHmmss` (czas uniwersalny) do nazwy kopii poprzedniej bazy.
fn timestamp() -> String {
    let seconds = crate::journal::now_ms().div_euclid(1000);
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let clock = seconds.rem_euclid(86_400);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        clock / 3600,
        (clock % 3600) / 60,
        clock % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::db::matches::{get_match, has_match, upsert_full};
    use crate::db::testdata::{OWNER, five_vs_five, record};
    use crate::db::{db_path, open};
    use rusqlite::Connection;
    use std::fs;

    /// Katalog z danymi i konfiguracją, bez bazy.
    fn data_folder() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        Config {
            setup_done: true,
            ..Config::default()
        }
        .save(dir.path())
        .unwrap();
        dir
    }

    /// Kopia z danymi: mecz `game_id` i notatka.
    fn zip_with_match(game_id: i64) -> (tempfile::TempDir, tempfile::NamedTempFile) {
        let source = data_folder();
        let db = open(source.path()).unwrap();
        {
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(game_id, 1000, Some(true), &five_vs_five())).unwrap();
            conn.execute(
                "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
                 VALUES ('p1', ?1, 'gra agresywnie', 1, 1)",
                [game_id],
            )
            .unwrap();
        }
        let zip = tempfile::NamedTempFile::new().unwrap();
        export_zip(
            &db_path(source.path()),
            &source.path().join("config.json"),
            zip.path(),
        )
        .unwrap();
        (source, zip)
    }

    /// ZIP z bazą z meczem `1` i własną treścią `config.json`.
    fn zip_with_config(config: &str) -> tempfile::NamedTempFile {
        let (_source, zip) = zip_with_match(1);
        let mut archive = zip::ZipArchive::new(fs::File::open(zip.path()).unwrap()).unwrap();
        let extra = tempfile::NamedTempFile::new().unwrap();
        let mut merged = zip::ZipWriter::new(extra.reopen().unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let name = entry.name().unwrap().to_string();
            if name == "config.json" {
                continue;
            }
            let mut buffer = Vec::new();
            entry.read_to_end(&mut buffer).unwrap();
            merged.start_file(name, options).unwrap();
            merged.write_all(&buffer).unwrap();
        }
        merged.start_file("config.json", options).unwrap();
        merged.write_all(config.as_bytes()).unwrap();
        merged.finish().unwrap();
        extra
    }

    /// Plik ZIP o podanych wpisach — do prób odrzucenia.
    fn make_zip(entries: &[(&str, &str)]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        file
    }

    fn notes(dir: &Path) -> i64 {
        let conn = Connection::open(db_path(dir)).unwrap();
        conn.query_row("SELECT count(*) FROM note", [], |row| row.get(0))
            .unwrap()
    }

    fn backups(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("backup-"))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn export_then_import_into_empty_dir_restores_matches_and_notes() {
        let (_source, zip) = zip_with_match(1);
        let target = tempfile::TempDir::new().unwrap();

        import_zip(zip.path(), target.path()).unwrap();

        let restored = open(target.path()).unwrap();
        let conn = restored.lock().unwrap();
        let record = get_match(&conn, 1).unwrap().expect("mecz z kopii");
        assert_eq!(record.players.len(), 10);
        assert_eq!(notes(target.path()), 1);
        // Konfiguracja wraca razem z bazą, a plik wersji nie trafia do katalogu danych.
        assert!(Config::load(target.path()).unwrap().setup_done);
        assert!(!target.path().join("wersja.txt").exists());
        assert!(
            backups(target.path()).is_empty(),
            "pusty katalog — bez kopii poprzedniej bazy"
        );
    }

    #[test]
    fn export_takes_a_consistent_snapshot_of_an_open_database() {
        // Baza otwarta w trybie WAL z zapisami, które są jeszcze tylko w dzienniku.
        let source = data_folder();
        let db = open(source.path()).unwrap();
        {
            let conn = db.lock().unwrap();
            for id in 1..=3 {
                upsert_full(&conn, &record(id, 1000 * id, Some(true), &five_vs_five())).unwrap();
            }
        }
        let zip = tempfile::NamedTempFile::new().unwrap();

        export_zip(
            &db_path(source.path()),
            &source.path().join("config.json"),
            zip.path(),
        )
        .unwrap();

        let file = fs::File::open(zip.path()).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut names: Vec<String> = archive
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["config.json", "dejavu-queue.sqlite", "wersja.txt"]);
        let mut version = String::new();
        archive
            .by_name("wersja.txt")
            .unwrap()
            .read_to_string(&mut version)
            .unwrap();
        assert_eq!(version, "1");
        drop(archive);
        let target = tempfile::TempDir::new().unwrap();
        import_zip(zip.path(), target.path()).unwrap();
        let restored = open(target.path()).unwrap();
        let conn = restored.lock().unwrap();
        for id in 1..=3 {
            assert!(has_match(&conn, id).unwrap(), "mecz {id} w migawce");
        }
        // Połączenie aplikacji przeżyło eksport.
        assert!(
            db.lock()
                .unwrap()
                .query_row("SELECT 1", [], |_| Ok(()))
                .is_ok()
        );
    }

    #[test]
    fn import_of_zip_without_database_or_with_other_version_is_rejected() {
        let target = data_folder();
        let no_database = make_zip(&[("wersja.txt", "1"), ("config.json", "{}")]);
        let other_version = make_zip(&[("wersja.txt", "2"), ("dejavu-queue.sqlite", "x")]);
        let no_version = make_zip(&[("dejavu-queue.sqlite", "x")]);
        let not_a_zip = tempfile::NamedTempFile::new().unwrap();
        fs::write(not_a_zip.path(), b"PK").unwrap();

        for bad in [no_database.path(), other_version.path(), not_a_zip.path()] {
            assert!(import_zip(bad, target.path()).is_err(), "{bad:?}");
        }
        assert!(import_zip(no_version.path(), target.path()).is_err());
        // Nic się nie zmieniło: konfiguracja na miejscu, żadnej kopii poprzedniej bazy.
        assert!(Config::load(target.path()).unwrap().setup_done);
        assert!(backups(target.path()).is_empty());
    }

    #[test]
    fn import_keeps_backup_of_previous_database() {
        let (_source, zip) = zip_with_match(7);
        let target = data_folder();
        {
            let db = open(target.path()).unwrap();
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(9, 2000, Some(true), &five_vs_five())).unwrap();
        }

        let backup = import_zip(zip.path(), target.path()).unwrap();

        let names = backups(target.path());
        assert_eq!(names.len(), 1);
        assert_eq!(names[0], backup.expect("nazwa kopii poprzedniej bazy"));
        // `backup-YYYYMMDD-HHMMSS.sqlite`
        assert_eq!(names[0].len(), "backup-00000000-000000.sqlite".len());
        // Poprzednia baza jest w kopii pod tą nazwą, a bieżąca pochodzi z pliku ZIP.
        let old = Connection::open(target.path().join(&names[0])).unwrap();
        assert!(has_match(&old, 9).unwrap());
        assert!(!has_match(&old, 7).unwrap());
        let current = open(target.path()).unwrap();
        let conn = current.lock().unwrap();
        assert!(has_match(&conn, 7).unwrap());
        assert!(!has_match(&conn, 9).unwrap());
        assert_eq!(notes(target.path()), 1);
    }

    /// Katalog z bazą, w której jest mecz 5 — dane, które mają przetrwać odrzucony import.
    fn target_with_match() -> tempfile::TempDir {
        let target = data_folder();
        let db = open(target.path()).unwrap();
        upsert_full(
            &db.lock().unwrap(),
            &record(5, 1000, Some(true), &five_vs_five()),
        )
        .unwrap();
        target
    }

    fn current_database_untouched(target: &Path) {
        let current = open(target).unwrap();
        let conn = current.lock().unwrap();
        assert!(has_match(&conn, 5).unwrap(), "bieżąca baza nietknięta");
        assert!(backups(target).is_empty());
    }

    #[test]
    fn import_rejects_a_file_that_is_not_a_database_and_keeps_the_current_one() {
        let broken = make_zip(&[
            ("wersja.txt", "1"),
            ("dejavu-queue.sqlite", "to nie jest baza"),
        ]);
        let target = target_with_match();

        let outcome = import_zip(broken.path(), target.path());

        assert!(outcome.is_err(), "{outcome:?}");
        current_database_untouched(target.path());
    }

    #[test]
    fn import_rejects_a_database_from_a_newer_version_and_keeps_the_current_one() {
        let newer = zip_with_database_version(crate::db::schema_version() + 1);
        let target = target_with_match();

        let outcome = import_zip(newer.path(), target.path());

        assert!(outcome.is_err(), "{outcome:?}");
        current_database_untouched(target.path());
    }

    #[test]
    fn database_check_takes_a_whole_current_database_and_nothing_else() {
        // Pusty plik i baza bez tabel aplikacji nie są kopią tej aplikacji.
        let empty = tempfile::NamedTempFile::new().unwrap();
        assert!(check_database(empty.path()).is_err());
        let hollow = tempfile::NamedTempFile::new().unwrap();
        let conn = Connection::open(hollow.path()).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        drop(conn);
        assert!(check_database(hollow.path()).is_err());
        let current = data_folder();
        open(current.path()).unwrap();
        check_database(&db_path(current.path())).unwrap();

        let text = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(text.path(), "to nie jest baza").unwrap();
        assert!(check_database(text.path()).is_err());

        let newer = tempfile::TempDir::new().unwrap();
        let db = open(newer.path()).unwrap();
        db.lock()
            .unwrap()
            .pragma_update(None, "user_version", crate::db::schema_version() + 1)
            .unwrap();
        drop(db);
        assert!(check_database(&db_path(newer.path())).is_err());
    }

    /// Plik ZIP z bazą z przyszłej wersji schematu.
    fn zip_with_database_version(version: i64) -> tempfile::NamedTempFile {
        let dir = tempfile::TempDir::new().unwrap();
        let db = open(dir.path()).unwrap();
        db.lock()
            .unwrap()
            .pragma_update(None, "user_version", version)
            .unwrap();
        drop(db);
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("wersja.txt", options).unwrap();
        zip.write_all(b"1").unwrap();
        zip.start_file("dejavu-queue.sqlite", options).unwrap();
        std::io::copy(&mut fs::File::open(db_path(dir.path())).unwrap(), &mut zip).unwrap();
        zip.finish().unwrap();
        file
    }

    #[test]
    fn import_ignores_entries_it_does_not_know() {
        let (_source, zip) = zip_with_match(1);
        let extra = tempfile::NamedTempFile::new().unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(zip.path()).unwrap()).unwrap();
        let mut merged = zip::ZipWriter::new(extra.reopen().unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut buffer = Vec::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            buffer.clear();
            entry.read_to_end(&mut buffer).unwrap();
            let name = entry.name().unwrap().to_string();
            merged.start_file(name, options).unwrap();
            merged.write_all(&buffer).unwrap();
        }
        merged
            .start_file("../../gdzie-indzie/plik.txt", options)
            .unwrap();
        merged
            .write_all("nie powinno wyjść poza katalog danych".as_bytes())
            .unwrap();
        drop(merged);
        let target = tempfile::TempDir::new().unwrap();

        import_zip(extra.path(), target.path()).unwrap();

        let restored = open(target.path()).unwrap();
        assert!(has_match(&restored.lock().unwrap(), 1).unwrap());
        assert_eq!(notes(target.path()), 1);
        assert!(!target.path().join("plik.txt").exists());
    }

    #[test]
    fn account_and_players_survive_the_round_trip() {
        let (_source, zip) = zip_with_match(1);
        let target = tempfile::TempDir::new().unwrap();
        import_zip(zip.path(), target.path()).unwrap();

        let restored = open(target.path()).unwrap();
        let conn = restored.lock().unwrap();
        let account: String = conn
            .query_row("SELECT puuid FROM account", [], |row| row.get(0))
            .unwrap();
        assert_eq!(account, OWNER);
        let players: i64 = conn
            .query_row("SELECT count(*) FROM player", [], |row| row.get(0))
            .unwrap();
        assert_eq!(players, 10);
    }

    #[test]
    fn config_from_backup_must_be_recognizable_to_replace_current_settings() {
        // `{}`, nieznane pole z nowszej wersji, zły typ albo śmieci nie nadpisują bieżących
        // ustawień domyślnymi.
        for config in [
            "{}",
            r#"{"setupDone":false,"nowePole":1}"#,
            r#"{"setupDone":"nie"}"#,
            "to nie JSON",
        ] {
            let zip = zip_with_config(config);
            let target = data_folder();
            import_zip(zip.path(), target.path()).unwrap();
            assert!(
                Config::load(target.path()).unwrap().setup_done,
                "konfiguracja {config} nie powinna była nadpisać bieżącej"
            );
        }
        // Częściowa, ale znana konfiguracja z kopii jest przyjmowana.
        let zip = zip_with_config(r#"{"setupDone":false}"#);
        let target = data_folder();
        import_zip(zip.path(), target.path()).unwrap();
        assert!(!Config::load(target.path()).unwrap().setup_done);
    }

    #[test]
    fn config_write_failure_rolls_the_database_back() {
        let (_source, zip) = zip_with_match(7);
        let target = data_folder();
        {
            let db = open(target.path()).unwrap();
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(9, 2000, Some(true), &five_vs_five())).unwrap();
        }
        // W miejscu konfiguracji jest katalog: atomowa podmiana pliku się nie powiedzie.
        fs::remove_file(target.path().join("config.json")).unwrap();
        fs::create_dir(target.path().join("config.json")).unwrap();

        let outcome = import_zip(zip.path(), target.path());

        assert!(outcome.is_err(), "{outcome:?}");
        let current = open(target.path()).unwrap();
        assert!(
            has_match(&current.lock().unwrap(), 9).unwrap(),
            "po nieudanym zapisie konfiguracji wraca poprzednia baza"
        );
        assert!(backups(target.path()).is_empty(), "kopia cofnięta");
        assert!(!target.path().join("config.json.tmp").exists());
    }

    #[test]
    fn a_second_import_in_the_same_second_keeps_both_backups() {
        let (_source, zip) = zip_with_match(1);
        let target = target_with_match();
        // Kopia sprzed chwili z tym samym znacznikiem czasu nie może zostać nadpisana.
        let taken = format!("backup-{}.sqlite", timestamp());
        fs::write(target.path().join(&taken), b"wczesniejsza kopia").unwrap();

        let backup = import_zip(zip.path(), target.path())
            .unwrap()
            .expect("kopia poprzedniej bazy");

        assert_ne!(backup, taken);
        assert_eq!(
            fs::read(target.path().join(&taken)).unwrap(),
            b"wczesniejsza kopia"
        );
        let old = Connection::open(target.path().join(&backup)).unwrap();
        assert!(has_match(&old, 5).unwrap());
    }

    #[test]
    fn rollback_restores_the_previous_database_with_its_journal_files() {
        let dir = tempfile::TempDir::new().unwrap();
        fs::write(dir.path().join("dejavu-queue.sqlite"), b"nowa baza").unwrap();
        fs::write(dir.path().join("dejavu-queue.sqlite-wal"), b"nowy wal").unwrap();
        let backup = "backup-20260101-000000.sqlite";
        fs::write(dir.path().join(backup), b"stara baza").unwrap();
        fs::write(dir.path().join(format!("{backup}-wal")), b"stary wal").unwrap();
        fs::write(dir.path().join(format!("{backup}-shm")), b"stary shm").unwrap();

        rollback_database(dir.path(), Some(backup));

        assert_eq!(
            fs::read(dir.path().join("dejavu-queue.sqlite")).unwrap(),
            b"stara baza"
        );
        assert_eq!(
            fs::read(dir.path().join("dejavu-queue.sqlite-wal")).unwrap(),
            b"stary wal"
        );
        assert_eq!(
            fs::read(dir.path().join("dejavu-queue.sqlite-shm")).unwrap(),
            b"stary shm"
        );
        assert!(!dir.path().join(backup).exists());
        assert!(!dir.path().join(format!("{backup}-wal")).exists());
        assert!(!dir.path().join(format!("{backup}-shm")).exists());
    }

    #[test]
    fn timestamp_has_the_shape_of_a_file_name_stamp() {
        let stamp = timestamp();

        assert_eq!(stamp.len(), 15, "{stamp}");
        assert!(
            stamp[..8].bytes().all(|byte| byte.is_ascii_digit()),
            "{stamp}"
        );
        assert_eq!(&stamp[8..9], "-");
        assert!(
            stamp[9..].bytes().all(|byte| byte.is_ascii_digit()),
            "{stamp}"
        );
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_809), (2026, 12, 22));
    }
}
