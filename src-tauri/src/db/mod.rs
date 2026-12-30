//! Baza danych SQLite: otwarcie, migracje i dostęp za blokadą.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

pub const DB_FILE: &str = "dejavu-queue.sqlite";

/// Migracje od najstarszej; numer wersji w `PRAGMA user_version` to indeks + 1.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("game_data.sql"),
    include_str!("arena_teams.sql"),
];

/// Jedno połączenie współdzielone przez wątki; połączenie rusqlite nie jest `Sync`.
pub struct Db(pub Mutex<Connection>);

impl Db {
    pub fn lock(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.0
            .lock()
            .map_err(|_| AppError::core_invalid("core.error.dbLockPoisoned"))
    }
}

pub fn db_path(data_dir: &Path) -> PathBuf {
    data_dir.join(DB_FILE)
}

/// Numer wersji schematu, który ta wersja aplikacji tworzy (`PRAGMA user_version`).
pub fn schema_version() -> i64 {
    MIGRATIONS.len() as i64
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

/// Usuwa wszystkie dane: mecze, występy, graczy, konto, notatki i pamięć podręczną danych gry.
/// Schemat zostaje — baza nadal przyjmuje nowe mecze.
pub fn wipe(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        DELETE FROM note;
        DELETE FROM match_player;
        DELETE FROM "match";
        DELETE FROM player;
        DELETE FROM account;
        DELETE FROM game_data;
        "#,
    )?;
    Ok(())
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
    // Sprzątanie osieroconych graczy po migracjach (tabele już istnieją) — m.in. tych, które
    // zostały po dawnych usunięciach meczów.
    matches::cleanup_orphan_players(&conn)?;

    Ok(Db(Mutex::new(conn)))
}

/// Szczegóły gracza z jednego meczu.
pub mod detail;
/// Pamięć podręczna danych gry.
pub mod game_data;
/// Zapis i odczyt meczów.
pub mod matches;
/// Notatki do graczy.
pub mod notes;
/// Lista graczy i karta gracza.
pub mod players;
/// Podsumowania wspólnych meczów.
pub mod summary;

/// Dane do testów magazynu.
#[cfg(test)]
pub(crate) mod testdata {
    use crate::model::{MatchPlayerRecord, MatchRecord};

    pub const OWNER: &str = "ja";

    /// `(puuid, drużyna, is_owner, postać, kills/deaths/assists)`; `None` → mecz-szkielet.
    pub type PlayerSpec<'a> = (&'a str, i64, bool, i64, Option<(i32, i32, i32)>);

    /// Mecz konta `OWNER`; mecz ze statystykami ma `owner_win`, szkielet nie.
    pub fn record(
        game_id: i64,
        created_at_ms: i64,
        owner_win: Option<bool>,
        players: &[PlayerSpec<'_>],
    ) -> MatchRecord {
        let stats_fetched = owner_win.is_some();
        MatchRecord {
            game_id,
            account_puuid: OWNER.into(),
            created_at_ms,
            duration_s: stats_fetched.then_some(1500),
            queue_id: 450,
            queue_name: "ARAM".into(),
            map_id: 12,
            owner_team: 100,
            owner_win,
            game_version: stats_fetched.then(|| "16.24.1".into()),
            stats_fetched,
            players: players
                .iter()
                .map(
                    |&(puuid, team, is_owner, champion_id, kda)| MatchPlayerRecord {
                        puuid: puuid.into(),
                        game_name: Some(format!("Gracz-{puuid}")),
                        tag_line: Some("EUNE".into()),
                        team,
                        is_owner,
                        champion_id,
                        kills: kda.map(|kda| kda.0),
                        deaths: kda.map(|kda| kda.1),
                        assists: kda.map(|kda| kda.2),
                        win: kda.map(|_| {
                            if team == 100 {
                                owner_win.unwrap_or(false)
                            } else {
                                !owner_win.unwrap_or(false)
                            }
                        }),
                        spell1_id: kda.map(|_| 4),
                        spell2_id: kda.map(|_| 6),
                        perks: kda.map(|_| [0; 6]),
                        perk_primary_style: kda.map(|_| 0),
                        perk_sub_style: kda.map(|_| 0),
                        stats_json: kda.map(|_| "{}".into()),
                    },
                )
                .collect(),
        }
    }

    /// Gracz o postaci `champion_id`; liczba zabójstw równa się postaci.
    pub fn spec(
        puuid: &'static str,
        team: i64,
        is_owner: bool,
        champion_id: i64,
    ) -> PlayerSpec<'static> {
        (
            puuid,
            team,
            is_owner,
            champion_id,
            Some((champion_id as i32, 1, 2)),
        )
    }

    /// Skład 5 na 5 ze statystykami: właściciel i `p1`–`p4` przeciwko `e1`–`e5`.
    pub fn five_vs_five() -> Vec<PlayerSpec<'static>> {
        vec![
            spec(OWNER, 100, true, 1),
            spec("p1", 100, false, 2),
            spec("p2", 100, false, 3),
            spec("p3", 100, false, 4),
            spec("p4", 100, false, 5),
            spec("e1", 200, false, 6),
            spec("e2", 200, false, 7),
            spec("e3", 200, false, 8),
            spec("e4", 200, false, 9),
            spec("e5", 200, false, 10),
        ]
    }

    /// Skład 5 na 5 bez statystyk — mecz-szkielet.
    pub fn five_vs_five_skeleton() -> Vec<PlayerSpec<'static>> {
        five_vs_five()
            .into_iter()
            .map(|(puuid, team, is_owner, _, _)| (puuid, team, is_owner, 0, None))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::upsert_full;
    use testdata::{OWNER, five_vs_five, record, spec};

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
    fn migration_recounts_arena_teams_from_saved_stats() {
        // Mecz Areny zapisany przed poprawką: drużyny 100 i 200 (po połowie lobby), choć w
        // statystykach gracza jest jego prawdziwa drużyna (playerSubteamId). Migracja przelicza
        // drużyny z tych statystyk.
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let arena = vec![
            spec(OWNER, 100, true, 1),
            spec("p1", 100, false, 2),
            spec("p2", 100, false, 3),
            spec("e1", 200, false, 4),
        ];
        upsert_full(&conn, &record(7, 1000, Some(true), &arena)).unwrap();
        conn.execute_batch(
            r#"
            UPDATE match_player SET stats_json = CASE puuid
                WHEN 'ja' THEN '{"playerSubteamId": 2, "win": true}'
                WHEN 'p1' THEN '{"playerSubteamId": 2, "win": true}'
                WHEN 'p2' THEN '{"playerSubteamId": 1, "win": true}'
                ELSE '{"playerSubteamId": 5, "win": false}'
            END
            WHERE game_id = 7;
            "#,
        )
        .unwrap();

        conn.execute_batch(MIGRATIONS[2]).unwrap();

        let team = |puuid: &str| -> i64 {
            conn.query_row(
                "SELECT team FROM match_player WHERE game_id = 7 AND puuid = ?1",
                [puuid],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(team(OWNER), 2);
        assert_eq!(team("p1"), 2);
        assert_eq!(team("p2"), 1);
        assert_eq!(team("e1"), 5);
        let owner_team: i64 = conn
            .query_row(
                "SELECT owner_team FROM \"match\" WHERE game_id = 7",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(owner_team, 2);

        // Mecz bez Areny (bez playerSubteamId) zostaje bez zmian, także po powtórzeniu migracji.
        upsert_full(&conn, &record(8, 1000, Some(false), &five_vs_five())).unwrap();
        conn.execute_batch(MIGRATIONS[2]).unwrap();
        let normal: i64 = conn
            .query_row(
                "SELECT team FROM match_player WHERE game_id = 8 AND puuid = 'e1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(normal, 200);
        assert_eq!(team(OWNER), 2);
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

    #[test]
    fn open_cleans_existing_orphan_players_and_keeps_notes_and_match_players() {
        let dir = tempfile::TempDir::new().unwrap();
        {
            let db = open(dir.path()).unwrap();
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
            conn.execute(
                "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
                 VALUES ('p1', 1, 'notatka', 1, 1)",
                [],
            )
            .unwrap();
            // `p1` bez meczu, ale z notatką; `p2` bez meczu i notatki; `duch` w ogóle bez niczego.
            conn.execute(
                "DELETE FROM match_player WHERE game_id = 1 AND puuid IN ('p1', 'p2')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO player (puuid, game_name, tag_line, first_seen_ms, last_seen_ms)
                 VALUES ('duch', '', '', 1, 1)",
                [],
            )
            .unwrap();
        }

        let db = open(dir.path()).unwrap();
        let conn = db.lock().unwrap();
        let exists = |puuid: &str| -> bool {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM player WHERE puuid = ?1)",
                [puuid],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert!(exists(OWNER));
        assert!(exists("p1"), "gracz z notatką zostaje");
        assert!(!exists("p2"), "osierocony gracz znika przy otwarciu bazy");
        assert!(!exists("duch"));
        let notes: i64 = conn
            .query_row("SELECT count(*) FROM note WHERE puuid = 'p1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(notes, 1);
    }

    #[test]
    fn wipe_removes_every_match_player_note_and_cached_name() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 1, 'notatka', 1, 1)",
            [],
        )
        .unwrap();
        // Wpis pamięci podręcznej danych gry (tak samo, jak zapisuje go `game_data_async`).
        conn.execute(
            "INSERT INTO game_data (key, json, fetched_at_ms) VALUES ('queues', '[450]', 1)",
            [],
        )
        .unwrap();
        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
        };
        assert!(count("\"match\"") > 0 && count("player") > 0);

        wipe(&conn).unwrap();

        assert_eq!(
            (
                count("note"),
                count("match_player"),
                count("\"match\""),
                count("player"),
                count("account"),
                count("game_data")
            ),
            (0, 0, 0, 0, 0, 0)
        );
        // Schemat zostaje: baza nadal przyjmuje nowe mecze.
        upsert_full(&conn, &record(2, 2000, Some(true), &five_vs_five())).unwrap();
        assert_eq!(count("\"match\""), 1);
    }
}
