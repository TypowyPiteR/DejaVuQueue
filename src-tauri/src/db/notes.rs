//! Notatki do gracza z konkretnego meczu [D3]: jedna na parę (`puuid`, `game_id`).

use rusqlite::{Connection, OptionalExtension, params};

use crate::db::matches::cleanup_orphan_players;
use crate::error::{AppError, AppResult};
use crate::journal::now_ms;
use crate::model::NoteRecord;

/// Zapisuje lub aktualizuje notatkę; tekst jest przycięty, sama biała spacja to błąd `EmptyNote`.
pub fn save_note(
    conn: &Connection,
    puuid: &str,
    game_id: i64,
    text: &str,
) -> AppResult<NoteRecord> {
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::EmptyNote);
    }
    conn.execute(
        "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?4)
         ON CONFLICT (puuid, game_id)
         DO UPDATE SET text = excluded.text, updated_at_ms = excluded.updated_at_ms",
        params![puuid, game_id, text, now_ms()],
    )?;
    note_for(conn, puuid, game_id)?.ok_or_else(|| {
        AppError::core_not_found_args("core.error.noteNotFound", &[puuid, &game_id.to_string()])
    })
}

/// Usuwa notatkę; `true`, gdy istniała. Po usunięciu sprząta gracza, który nie ma już
/// żadnego meczu ani notatki (wiersz `player` bez nich byłby sierotą).
pub fn delete_note(conn: &Connection, puuid: &str, game_id: i64) -> AppResult<bool> {
    let removed = conn.execute(
        "DELETE FROM note WHERE puuid = ?1 AND game_id = ?2",
        params![puuid, game_id],
    )?;
    if removed > 0 {
        cleanup_orphan_players(conn)?;
    }
    Ok(removed > 0)
}

pub fn note_for(conn: &Connection, puuid: &str, game_id: i64) -> AppResult<Option<NoteRecord>> {
    let note = conn
        .query_row(
            "SELECT id, puuid, game_id, text, created_at_ms, updated_at_ms
             FROM note WHERE puuid = ?1 AND game_id = ?2",
            params![puuid, game_id],
            |row| {
                Ok(NoteRecord {
                    id: row.get(0)?,
                    puuid: row.get(1)?,
                    game_id: row.get(2)?,
                    text: row.get(3)?,
                    created_at_ms: row.get(4)?,
                    updated_at_ms: row.get(5)?,
                })
            },
        )
        .optional()?;
    Ok(note)
}

/// Ile notatek o graczu pochodzi z meczów starszych niż `before_game_id` — liczonych tylko
/// w obrębie konta, do którego należy mecz `before_game_id` [baza-spec-1].
pub fn older_notes_count(conn: &Connection, puuid: &str, before_game_id: i64) -> AppResult<u32> {
    let count = conn.query_row(
        r#"
        SELECT count(*)
        FROM note n
        JOIN "match" m ON m.game_id = n.game_id
        WHERE n.puuid = ?1
          AND m.account_puuid = (SELECT account_puuid FROM "match" WHERE game_id = ?2)
          AND m.created_at_ms < (SELECT created_at_ms FROM "match" WHERE game_id = ?2)
        "#,
        params![puuid, before_game_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::upsert_full;
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, five_vs_five, record, spec};
    use crate::error::AppError;

    /// Baza z dwoma meczami: 1 (starszy) i 2 (nowszy).
    fn two_matches() -> crate::db::Db {
        let db = open_in_memory().unwrap();
        {
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
            upsert_full(
                &conn,
                &record(
                    2,
                    2000,
                    Some(false),
                    &[spec(OWNER, 100, true, 1), spec("p1", 200, false, 2)],
                ),
            )
            .unwrap();
        }
        db
    }

    #[test]
    fn empty_or_whitespace_note_is_rejected() {
        let db = two_matches();
        let conn = db.lock().unwrap();

        assert!(matches!(
            save_note(&conn, "p1", 1, "  \n\t"),
            Err(AppError::EmptyNote)
        ));
        assert!(note_for(&conn, "p1", 1).unwrap().is_none());
    }

    #[test]
    fn note_with_newlines_and_quotes_is_stored_verbatim() {
        let db = two_matches();
        let conn = db.lock().unwrap();

        let saved = save_note(&conn, "p1", 1, "  linia 1\n„cytat” <b>&</b>  ").unwrap();

        assert_eq!(saved.text, "linia 1\n„cytat” <b>&</b>");
        assert_eq!(note_for(&conn, "p1", 1).unwrap(), Some(saved.clone()));
        assert_eq!((saved.puuid.as_str(), saved.game_id), ("p1", 1));
        assert!(saved.created_at_ms > 0);
    }

    #[test]
    fn saving_twice_for_same_player_and_match_updates_instead_of_duplicating() {
        let db = two_matches();
        let conn = db.lock().unwrap();

        let first = save_note(&conn, "p1", 1, "pierwsza").unwrap();
        let second = save_note(&conn, "p1", 1, "druga").unwrap();

        assert_eq!(second.id, first.id);
        assert_eq!(second.text, "druga");
        assert!(second.updated_at_ms >= first.updated_at_ms);
        let count: u32 = conn
            .query_row("SELECT count(*) FROM note", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn delete_removes_only_that_note() {
        let db = two_matches();
        let conn = db.lock().unwrap();
        save_note(&conn, "p1", 1, "a").unwrap();
        save_note(&conn, "p1", 2, "b").unwrap();
        save_note(&conn, "p2", 1, "c").unwrap();

        assert!(delete_note(&conn, "p1", 1).unwrap());

        assert!(note_for(&conn, "p1", 1).unwrap().is_none());
        assert_eq!(
            note_for(&conn, "p1", 2).unwrap().map(|n| n.text),
            Some("b".into())
        );
        assert_eq!(
            note_for(&conn, "p2", 1).unwrap().map(|n| n.text),
            Some("c".into())
        );
        assert!(!delete_note(&conn, "p1", 1).unwrap());
    }

    #[test]
    fn deleting_the_last_note_cleans_an_orphaned_player_but_keeps_others() {
        let db = two_matches();
        let conn = db.lock().unwrap();
        // `p2` i `p3` są tylko w meczu 1; odbieramy im wystąpienie, zostaje sam wiersz `player`.
        conn.execute(
            "DELETE FROM match_player WHERE game_id = 1 AND puuid IN ('p2', 'p3')",
            [],
        )
        .unwrap();
        save_note(&conn, "p2", 1, "ostatnia notatka p2").unwrap();
        save_note(&conn, "p3", 1, "notatka p3").unwrap();

        assert!(delete_note(&conn, "p2", 1).unwrap());

        let exists = |puuid: &str| -> bool {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM player WHERE puuid = ?1)",
                [puuid],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert!(!exists("p2"), "gracz bez meczu i bez notatki znika");
        assert!(exists("p3"), "gracz z inną notatką zostaje");
        assert!(exists(OWNER), "gra w meczach");
        assert!(exists("p1"), "gra w meczu 2");
        assert_eq!(
            note_for(&conn, "p3", 1).unwrap().map(|n| n.text),
            Some("notatka p3".into())
        );
    }

    #[test]
    fn note_for_missing_returns_none() {
        let db = two_matches();
        let conn = db.lock().unwrap();

        assert!(note_for(&conn, "p1", 1).unwrap().is_none());
        assert!(note_for(&conn, "nikt", 1).unwrap().is_none());
    }

    #[test]
    fn older_notes_count_counts_notes_from_earlier_matches_only() {
        let db = two_matches();
        let conn = db.lock().unwrap();
        save_note(&conn, "p1", 1, "stara").unwrap();
        save_note(&conn, "p1", 2, "nowa").unwrap();

        // Notatki starsze niż mecz 2: tylko ta z meczu 1; notatka z samego meczu 2 się nie liczy.
        assert_eq!(older_notes_count(&conn, "p1", 2).unwrap(), 1);
        assert_eq!(older_notes_count(&conn, "p1", 1).unwrap(), 0);
        assert_eq!(older_notes_count(&conn, "p2", 2).unwrap(), 0);
        // Mecz bez notatek i nieznany mecz dają zero.
        assert_eq!(older_notes_count(&conn, "p1", 999).unwrap(), 0);
    }

    #[test]
    fn older_notes_count_stays_on_the_account_of_the_match() {
        // Notatki z meczów innego konta nie liczą się do „starszych notatek” meczu tego konta
        // [baza-spec-1].
        let db = two_matches();
        let conn = db.lock().unwrap();
        save_note(&conn, "p1", 1, "starsza").unwrap();
        let mut other = record(
            10,
            500,
            Some(true),
            &[spec("ktos-inny", 100, true, 1), spec("p1", 200, false, 2)],
        );
        other.account_puuid = "ktos-inny".into();
        upsert_full(&conn, &other).unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 10, 'obce konto', 1, 1)",
            [],
        )
        .unwrap();

        // Mecz 2 konta OWNER: starsza notatka tylko z meczu 1 tego konta.
        assert_eq!(older_notes_count(&conn, "p1", 2).unwrap(), 1);
        // Mecz 10 innego konta: notatka z meczu 1 konta OWNER się nie liczy.
        assert_eq!(older_notes_count(&conn, "p1", 10).unwrap(), 0);
    }
}
