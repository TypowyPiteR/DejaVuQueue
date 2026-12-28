//! Kopia zapasowa danych w jednym pliku ZIP: migawka bazy, konfiguracja i numer wersji formatu.
//! Eksport i import odbywają się lokalnie — plik nie jest nigdzie wysyłany.

use std::io::{Read, Write, copy};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{AppError, AppResult};

/// Wpisy pliku ZIP; baza leży w katalogu danych pod tą samą nazwą.
const DATABASE: &str = crate::db::DB_FILE;
const CONFIG: &str = "config.json";
const VERSION_FILE: &str = "wersja.txt";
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
/// baza zostaje pod nazwą `backup-<data i czas>.sqlite`; wynikiem jest ta nazwa, gdy była co
/// zastępować. Baza z kopii jest sprawdzana, zanim cokolwiek się zmieni — błędna kopia nie rusza
/// bieżących danych. Tego, kogo nie ma w kopii, ta funkcja nie dotyka; wywołujący otwiera bazę
/// ponownie.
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
    // Uszkodzona konfiguracja w kopii nie blokuje importu bazy: zostaje bieżąca.
    let config = read_entry(&mut archive, CONFIG)?
        .filter(|bytes| serde_json::from_slice::<crate::config::Config>(bytes).is_ok());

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

    // Dopiero teraz podmieniamy pliki.
    let current = data_dir.join(DATABASE);
    let backup = if current.exists() {
        let name = format!("backup-{}.sqlite", timestamp());
        std::fs::rename(&current, data_dir.join(&name))?;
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
            let _ = std::fs::rename(data_dir.join(name), &current);
        }
        return Err(error.error.into());
    }
    if let Some(bytes) = config {
        std::fs::write(data_dir.join(CONFIG), bytes)?;
    }
    Ok(backup)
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
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let clock = seconds.rem_euclid(86_400);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        clock / 3600,
        (clock % 3600) / 60,
        clock % 60
    )
}

/// Data kalendarzowa z liczby dni od epoki (algorytm Howarda Hinnanta).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        month,
        day,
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
