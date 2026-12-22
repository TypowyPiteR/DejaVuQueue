//! Baza danych SQLite: otwarcie, migracje i dostęp za blokadą.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

pub const DB_FILE: &str = "dejavu-queue.sqlite";

/// Migracje od najstarszej; numer wersji w `PRAGMA user_version` to indeks + 1.
const MIGRATIONS: &[&str] = &[include_str!("schema.sql")];

/// Jedno połączenie współdzielone przez wątki; połączenie rusqlite nie jest `Sync`.
pub struct Db(pub Mutex<Connection>);

impl Db {
    pub fn lock(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.0.lock().map_err(|_| {
            AppError::InvalidData(
                "blokada bazy danych została przejęta po błędzie w innym wątku".into(),
            )
        })
    }
}

pub fn db_path(data_dir: &Path) -> PathBuf {
    data_dir.join(DB_FILE)
}

/// Otwiera (tworzy, jeśli trzeba) bazę w katalogu z danymi.
pub fn open(data_dir: &Path) -> AppResult<Db> {
    std::fs::create_dir_all(data_dir)?;
    prepare(Connection::open(db_path(data_dir))?)
}

/// Baza tylko w pamięci — do testów.
pub fn open_in_memory() -> AppResult<Db> {
    prepare(Connection::open_in_memory()?)
}

fn prepare(mut conn: Connection) -> AppResult<Db> {
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;

    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let target = index as i64 + 1;
        if version < target {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", target)?;
            tx.commit()?;
        }
    }

    Ok(Db(Mutex::new(conn)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_count(conn: &rusqlite::Connection) -> i64 {
        conn.query_row(
            "SELECT count(*) FROM sqlite_master
             WHERE type = 'table' AND name IN ('account', 'player', 'match', 'match_player', 'note')",
            [],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn schema_has_five_tables() {
        let db = open_in_memory().unwrap();

        assert_eq!(table_count(&db.lock().unwrap()), 5);
    }

    #[test]
    fn migrations_are_idempotent() {
        let dir = tempfile::TempDir::new().unwrap();

        let first = open(dir.path()).unwrap();
        assert_eq!(table_count(&first.lock().unwrap()), 5);
        drop(first);

        let second = open(dir.path()).unwrap();
        let conn = second.lock().unwrap();
        assert_eq!(table_count(&conn), 5);
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);

        for sql in MIGRATIONS {
            conn.execute_batch(sql).unwrap();
        }
        assert_eq!(table_count(&conn), 5);
    }

    #[test]
    fn file_database_uses_wal_and_foreign_keys() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = open(dir.path()).unwrap();
        let conn = db.lock().unwrap();

        let mode: String = conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        let foreign_keys: i64 = conn
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);
    }
}
