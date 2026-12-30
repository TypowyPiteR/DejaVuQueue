//! Zapis i odczyt meczów: szkielet, pełny mecz, odczyt rekordu.

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::error::AppResult;
use crate::model::{MatchPlayerRecord, MatchRecord};

const MATCH_COLUMNS: &str = "game_id, account_puuid, created_at_ms, duration_s, queue_id, queue_name, \
     map_id, owner_team, owner_win, game_version, stats_fetched";

/// Wiersz meczu wstawiony przy konflikcie: szkielet uzupełnia tylko puste pola i nigdy nie
/// dotyka meczu, który ma już statystyki (`WHERE "match".stats_fetched = 0`).
const SKELETON_CONFLICT: &str = r#"
            duration_s   = coalesce("match".duration_s, excluded.duration_s),
            queue_id     = CASE WHEN excluded.queue_id = 0 THEN "match".queue_id ELSE excluded.queue_id END,
            queue_name   = CASE WHEN excluded.queue_name = '' THEN "match".queue_name ELSE excluded.queue_name END,
            map_id       = CASE WHEN excluded.map_id = 0 THEN "match".map_id ELSE excluded.map_id END,
            owner_win    = coalesce("match".owner_win, excluded.owner_win),
            game_version = coalesce("match".game_version, excluded.game_version),
            owner_team   = excluded.owner_team
        WHERE "match".stats_fetched = 0"#;

/// Wiersz meczu wstawiony przy konflikcie: pełny mecz ma ostateczne dane i ustawia
/// `stats_fetched = 1`.
const FULL_CONFLICT: &str = r#"
            created_at_ms = excluded.created_at_ms,
            duration_s    = excluded.duration_s,
            queue_id      = excluded.queue_id,
            queue_name    = CASE WHEN excluded.queue_name = '' THEN "match".queue_name ELSE excluded.queue_name END,
            map_id        = CASE WHEN excluded.map_id = 0 THEN "match".map_id ELSE excluded.map_id END,
            owner_team    = excluded.owner_team,
            owner_win     = excluded.owner_win,
            game_version  = excluded.game_version,
            stats_fetched = 1"#;

/// Zapisuje szkielet meczu (i konto oraz graczy, których jeszcze nie ma); idempotentny
/// i nie nadpisuje pól, które już są wypełnione. Drużyny i postacie bierze z nowszej sesji.
/// Meczu ze statystykami nie dotyka wcale [design §18].
pub fn upsert_skeleton(conn: &Connection, rec: &MatchRecord) -> AppResult<()> {
    // Szkielet nigdy nie dotyka meczu, który ma już statystyki: nie nadpisuje pól, nie
    // przestawia drużyn i nie dopisuje graczy [design §18; baza-spec-4].
    if has_stats(conn, rec.game_id)? {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    upsert_match(&tx, rec, false, SKELETON_CONFLICT)?;
    // Skład z tego odczytu jest bieżący: gracze, których już w nim nie ma, nie zostają
    // w szkieletcie (inaczej ponowny odczyt z innym składem sumuje stare i nowe karty).
    // Odczyt z samym właścicielem to fallback niepełnej sesji (puste drużyny), a odczyt z jedną
    // drużyną bywa sesją, w której klient jeszcze nie ujawnił przeciwników — nic nie kasuje
    // [recenzja pełna, przedwydaniowa].
    let complete = rec.players.len() > 1
        && rec
            .players
            .iter()
            .any(|player| player.team != rec.players[0].team);
    if complete {
        let marks = vec!["?"; rec.players.len()].join(", ");
        let sql = format!(
            r#"DELETE FROM match_player
               WHERE game_id = ?1
                 AND puuid NOT IN ({marks})
                 AND EXISTS (SELECT 1 FROM "match" WHERE game_id = ?1 AND stats_fetched = 0)"#
        );
        let mut args = vec![rusqlite::types::Value::Integer(rec.game_id)];
        args.extend(
            rec.players
                .iter()
                .map(|player| rusqlite::types::Value::Text(player.puuid.clone())),
        );
        tx.execute(&sql, rusqlite::params_from_iter(args))?;
    }
    for player in &rec.players {
        write_match_player(&tx, rec.game_id, player)?;
    }
    // Gracze wypadnięci z przyciętego składu mogli stracić ostatni występ — sprzątamy
    // po wstawieniu bieżącego składu, żeby nie usunąć graczy właśnie zapisanych.
    cleanup_orphan_players(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Zapisuje pełny mecz ze statystykami; ustawia `stats_fetched = 1`
/// i usuwa występy graczy, którzy ostatecznie nie zagrali w tym meczu.
pub fn upsert_full(conn: &Connection, rec: &MatchRecord) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    upsert_match(&tx, rec, true, FULL_CONFLICT)?;
    tx.execute("DELETE FROM match_player WHERE game_id = ?1", [rec.game_id])?;
    for player in &rec.players {
        write_match_player(&tx, rec.game_id, player)?;
    }
    cleanup_orphan_players(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Wspólny zapis meczu: konto, gracze i wiersz `"match"` z podanym zachowaniem przy konflikcie.
fn upsert_match(
    tx: &Transaction,
    rec: &MatchRecord,
    stats_fetched: bool,
    conflict: &str,
) -> AppResult<()> {
    upsert_account(tx, rec)?;
    for player in &rec.players {
        upsert_player(tx, player, rec.created_at_ms)?;
    }
    let sql = format!(
        r#"
        INSERT INTO "match" ({MATCH_COLUMNS})
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT (game_id) DO UPDATE SET {conflict}
        "#
    );
    tx.execute(
        &sql,
        params![
            rec.game_id,
            rec.account_puuid,
            rec.created_at_ms,
            rec.duration_s,
            rec.queue_id,
            rec.queue_name,
            rec.map_id,
            rec.owner_team,
            rec.owner_win,
            rec.game_version,
            if stats_fetched { 1 } else { 0 },
        ],
    )?;
    Ok(())
}

/// Czy zapisany mecz ma już statystyki.
fn has_stats(conn: &Connection, game_id: i64) -> AppResult<bool> {
    let stats: Option<i64> = conn
        .query_row(
            r#"SELECT stats_fetched FROM "match" WHERE game_id = ?1"#,
            [game_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(stats == Some(1))
}

pub fn has_match(conn: &Connection, game_id: i64) -> AppResult<bool> {
    let exists: bool = conn.query_row(
        r#"SELECT EXISTS(SELECT 1 FROM "match" WHERE game_id = ?1)"#,
        [game_id],
        |row| row.get(0),
    )?;
    Ok(exists)
}

/// Liczba zapisanych meczów (także szkielet bez statystyk).
pub fn count_matches(conn: &Connection) -> AppResult<u32> {
    Ok(conn.query_row(r#"SELECT count(*) FROM "match""#, [], |row| row.get(0))?)
}

/// Usuwa graczy-sieroty: wiersze `player` bez żadnego występu w `match_player` i bez notatki
/// w `note`. Gracz z meczem albo z notatką zostaje, a notatki nie są kasowane.
pub fn cleanup_orphan_players(conn: &Connection) -> AppResult<usize> {
    let deleted = conn.execute(
        r#"DELETE FROM player
           WHERE NOT EXISTS (SELECT 1 FROM match_player mp WHERE mp.puuid = player.puuid)
             AND NOT EXISTS (SELECT 1 FROM note n WHERE n.puuid = player.puuid)"#,
        [],
    )?;
    Ok(deleted)
}

/// Usuwa mecz bez statystyk (unik w wyborze postaci). Mecz ze statystykami zostaje;
/// podaje, czy coś usunięto.
pub fn delete_unfinished(conn: &Connection, game_id: i64) -> AppResult<bool> {
    let deleted = conn.execute(
        r#"DELETE FROM "match" WHERE game_id = ?1 AND stats_fetched = 0"#,
        [game_id],
    )?;
    if deleted > 0 {
        cleanup_orphan_players(conn)?;
    }
    Ok(deleted > 0)
}

/// Usuwa porzucone szkielety bez statystyk — sprzątane na starcie programu [zgłoszenie 19]:
/// syntetyczne mecze ARAM (ujemne identyfikatory) oraz szkielet z prawdziwym identyfikatorem,
/// którego gra nie doszła do skutku (unik w wyborze postaci, zamknięcie programu w trakcie
/// wyboru), a którego uzupełnianie braków nigdy nie dokończy ani nie usunie [baza-spec-5].
///
/// Szkielet z notatką zostaje: mecz się odbył, a notatka z niego musi doczekać uzupełnienia
/// statystyk („notatka z tego meczu jest widoczna od początku”).
pub fn delete_synthetic_skeletons(conn: &Connection) -> AppResult<usize> {
    let deleted = conn.execute(
        r#"DELETE FROM "match"
           WHERE stats_fetched = 0
             AND NOT EXISTS (SELECT 1 FROM note WHERE note.game_id = "match".game_id)"#,
        [],
    )?;
    if deleted > 0 {
        cleanup_orphan_players(conn)?;
    }
    Ok(deleted)
}

/// Usuwa mecz; jego występy i notatki znikają razem z nim (klucze obce).
pub fn delete_match(conn: &Connection, game_id: i64) -> AppResult<()> {
    conn.execute(r#"DELETE FROM "match" WHERE game_id = ?1"#, [game_id])?;
    cleanup_orphan_players(conn)?;
    Ok(())
}

/// Mecz ze statystykami graczy; `game_name` i `tag_line` graczy pochodzą z tabeli `player`.
pub fn get_match(conn: &Connection, game_id: i64) -> AppResult<Option<MatchRecord>> {
    let record = conn
        .query_row(
            &format!(r#"SELECT {MATCH_COLUMNS} FROM "match" WHERE game_id = ?1"#),
            [game_id],
            |row| {
                Ok(MatchRecord {
                    game_id: row.get(0)?,
                    account_puuid: row.get(1)?,
                    created_at_ms: row.get(2)?,
                    duration_s: row.get(3)?,
                    queue_id: row.get(4)?,
                    queue_name: row.get(5)?,
                    map_id: row.get(6)?,
                    owner_team: row.get(7)?,
                    owner_win: row.get(8)?,
                    game_version: row.get(9)?,
                    stats_fetched: row.get::<_, i64>(10)? == 1,
                    players: Vec::new(),
                })
            },
        )
        .optional()?;
    let Some(mut record) = record else {
        return Ok(None);
    };

    let mut stmt = conn.prepare(
        r#"
        SELECT mp.puuid, p.game_name, p.tag_line, mp.team, mp.is_owner, mp.champion_id,
               mp.kills, mp.deaths, mp.assists, mp.win, mp.spell1_id, mp.spell2_id,
               mp.perk0, mp.perk1, mp.perk2, mp.perk3, mp.perk4, mp.perk5,
               mp.perk_primary_style, mp.perk_sub_style, mp.stats_json
        FROM match_player mp
        LEFT JOIN player p ON p.puuid = mp.puuid
        WHERE mp.game_id = ?1
        ORDER BY mp.is_owner DESC, mp.team, mp.puuid
        "#,
    )?;
    record.players = stmt
        .query_map([game_id], |row| {
            // Tryb bez run zapisuje NULL-e — wtedy run po prostu nie ma (żadna kolumna nie jest
            // wypełniona) [baza-standards-4].
            let slots: [Option<i64>; 6] = [
                row.get(12)?,
                row.get(13)?,
                row.get(14)?,
                row.get(15)?,
                row.get(16)?,
                row.get(17)?,
            ];
            let perks = slots
                .iter()
                .any(Option::is_some)
                .then(|| slots.map(|slot| slot.unwrap_or(0)));
            Ok(MatchPlayerRecord {
                puuid: row.get(0)?,
                game_name: row.get(1)?,
                tag_line: row.get(2)?,
                team: row.get(3)?,
                is_owner: row.get(4)?,
                champion_id: row.get(5)?,
                kills: row.get(6)?,
                deaths: row.get(7)?,
                assists: row.get(8)?,
                win: row.get(9)?,
                spell1_id: row.get(10)?,
                spell2_id: row.get(11)?,
                perks,
                perk_primary_style: row.get(18)?,
                perk_sub_style: row.get(19)?,
                stats_json: row.get(20)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(record))
}

fn upsert_account(tx: &Transaction, rec: &MatchRecord) -> AppResult<()> {
    let owner = rec.players.iter().find(|player| player.is_owner);
    let name = owner
        .and_then(|player| player.game_name.as_deref())
        .unwrap_or("");
    let tag = owner
        .and_then(|player| player.tag_line.as_deref())
        .unwrap_or("");
    tx.execute(
        r#"
        INSERT INTO account (puuid, game_name, tag_line, last_seen_ms) VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT (puuid) DO UPDATE SET
            game_name    = CASE WHEN ?2 != '' THEN ?2 ELSE account.game_name END,
            tag_line     = CASE WHEN ?3 != '' THEN ?3 ELSE account.tag_line END,
            last_seen_ms = max(account.last_seen_ms, ?4)
        "#,
        params![rec.account_puuid, name, tag, rec.created_at_ms],
    )?;
    Ok(())
}

fn upsert_player(tx: &Transaction, player: &MatchPlayerRecord, at_ms: i64) -> AppResult<()> {
    tx.execute(
        r#"
        INSERT INTO player (puuid, game_name, tag_line, first_seen_ms, last_seen_ms)
        VALUES (?1, ?2, ?3, ?4, ?4)
        ON CONFLICT (puuid) DO UPDATE SET
            game_name     = CASE WHEN ?2 != '' THEN ?2 ELSE player.game_name END,
            tag_line      = CASE WHEN ?3 != '' THEN ?3 ELSE player.tag_line END,
            first_seen_ms = min(player.first_seen_ms, ?4),
            last_seen_ms  = max(player.last_seen_ms, ?4)
        "#,
        params![
            player.puuid,
            player.game_name.as_deref().unwrap_or(""),
            player.tag_line.as_deref().unwrap_or(""),
            at_ms,
        ],
    )?;
    Ok(())
}

/// Występ gracza; statystyki już zapisane nie są nadpisywane (szkielet po pełnym meczu).
/// Drużyny i właściciela nie cofa szkielet zapisany po pełnym meczu Areny (drużyny 1..8).
fn write_match_player(tx: &Transaction, game_id: i64, player: &MatchPlayerRecord) -> AppResult<()> {
    // Brak run (albo same zera — tryb bez run) to NULL w kolumnach run, nie sześć zer
    // [baza-standards-4].
    let perks = player
        .perks
        .filter(|perks| perks.iter().any(|perk| *perk != 0));
    let slot = |index: usize| perks.map(|perks| perks[index]);
    tx.execute(
        r#"
        INSERT INTO match_player (game_id, puuid, team, is_owner, champion_id, kills, deaths, assists,
                                  win, spell1_id, spell2_id, perk0, perk1, perk2, perk3, perk4, perk5,
                                  perk_primary_style, perk_sub_style, stats_json)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
        ON CONFLICT (game_id, puuid) DO UPDATE SET
            team      = CASE WHEN EXISTS (SELECT 1 FROM "match" WHERE game_id = ?1 AND stats_fetched = 1)
                             THEN match_player.team ELSE excluded.team END,
            is_owner  = CASE WHEN EXISTS (SELECT 1 FROM "match" WHERE game_id = ?1 AND stats_fetched = 1)
                             THEN match_player.is_owner ELSE excluded.is_owner END,
            champion_id = CASE
                WHEN match_player.kills IS NOT NULL THEN match_player.champion_id
                WHEN excluded.champion_id = 0 THEN match_player.champion_id
                ELSE excluded.champion_id
            END,
            kills     = coalesce(match_player.kills, excluded.kills),
            deaths    = coalesce(match_player.deaths, excluded.deaths),
            assists   = coalesce(match_player.assists, excluded.assists),
            win       = coalesce(match_player.win, excluded.win),
            spell1_id = coalesce(match_player.spell1_id, excluded.spell1_id),
            spell2_id = coalesce(match_player.spell2_id, excluded.spell2_id),
            perk0     = coalesce(match_player.perk0, excluded.perk0),
            perk1     = coalesce(match_player.perk1, excluded.perk1),
            perk2     = coalesce(match_player.perk2, excluded.perk2),
            perk3     = coalesce(match_player.perk3, excluded.perk3),
            perk4     = coalesce(match_player.perk4, excluded.perk4),
            perk5     = coalesce(match_player.perk5, excluded.perk5),
            perk_primary_style = coalesce(match_player.perk_primary_style, excluded.perk_primary_style),
            perk_sub_style     = coalesce(match_player.perk_sub_style, excluded.perk_sub_style),
            stats_json = coalesce(match_player.stats_json, excluded.stats_json)
        "#,
        params![
            game_id,
            player.puuid,
            player.team,
            player.is_owner,
            player.champion_id,
            player.kills,
            player.deaths,
            player.assists,
            player.win,
            player.spell1_id,
            player.spell2_id,
            slot(0),
            slot(1),
            slot(2),
            slot(3),
            slot(4),
            slot(5),
            player.perk_primary_style,
            player.perk_sub_style,
            player.stats_json,
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, five_vs_five, five_vs_five_skeleton, record, spec};

    #[test]
    fn delete_unfinished_removes_only_a_match_without_statistics() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();

        upsert_skeleton(&conn, &record(1, 1000, None, &five_vs_five_skeleton())).unwrap();
        upsert_full(&conn, &record(2, 1000, Some(true), &five_vs_five())).unwrap();

        assert!(!delete_unfinished(&conn, 2).unwrap());
        assert!(has_match(&conn, 2).unwrap());
        assert!(delete_unfinished(&conn, 1).unwrap());
        assert!(!has_match(&conn, 1).unwrap());
        assert!(!delete_unfinished(&conn, 1).unwrap());
    }

    #[test]
    fn delete_synthetic_skeletons_removes_only_unfinished_matches_without_notes() {
        // Sprzątane są syntetyczne szkielety ARAM (ujemne identyfikatory) i szkielety meczu
        // z prawdziwym identyfikatorem, którego gra nie doszła do skutku — także bez notatki.
        // Szkielet z notatką i mecz ze statystykami zostają [baza-spec-5].
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();

        upsert_skeleton(&conn, &record(-42, 1000, None, &five_vs_five_skeleton())).unwrap();
        let mut roster = five_vs_five_skeleton().to_vec();
        roster.push(spec("obcy", 100, false, 7));
        upsert_skeleton(&conn, &record(1, 1000, None, &roster)).unwrap();
        upsert_skeleton(&conn, &record(3, 1000, None, &five_vs_five_skeleton())).unwrap();
        upsert_full(&conn, &record(2, 1000, Some(true), &five_vs_five())).unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 3, 'gra agresywnie', 1, 1)",
            [],
        )
        .unwrap();

        assert_eq!(delete_synthetic_skeletons(&conn).unwrap(), 2);
        assert!(!has_match(&conn, -42).unwrap());
        assert!(!has_match(&conn, 1).unwrap());
        assert!(has_match(&conn, 2).unwrap());
        assert!(has_match(&conn, 3).unwrap());
        // Gracz tylko z usuniętego szkieletu nie zostaje w `player`; gracz z notatką zostaje.
        let orphan: i64 = conn
            .query_row(
                "SELECT count(*) FROM player WHERE puuid = 'obcy'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(orphan, 0);
        let noted: i64 = conn
            .query_row(
                "SELECT count(*) FROM player WHERE puuid = 'p1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(noted, 1);
        assert_eq!(delete_synthetic_skeletons(&conn).unwrap(), 0);
    }

    #[test]
    fn skeleton_then_full_yields_one_row_with_stats() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();

        upsert_skeleton(&conn, &record(1, 1000, None, &five_vs_five_skeleton())).unwrap();
        let skeleton = get_match(&conn, 1).unwrap().expect("szkielet");
        assert!(!skeleton.stats_fetched);
        assert_eq!(skeleton.players.len(), 10);
        assert!(skeleton.players.iter().all(|player| player.kills.is_none()));
        assert_eq!(skeleton.players[1].game_name.as_deref(), Some("Gracz-p1"));
        assert!(has_match(&conn, 1).unwrap());

        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        let saved = get_match(&conn, 1).unwrap().expect("pełny mecz");
        assert!(saved.stats_fetched);
        assert_eq!(
            (saved.owner_win, saved.duration_s),
            (Some(true), Some(1500))
        );
        assert_eq!(
            saved
                .players
                .iter()
                .map(|player| player.kills)
                .collect::<Vec<_>>(),
            (1..=10).map(Some).collect::<Vec<_>>()
        );
        // Testowe mecze mają same zera w runach — brak run czytany jako `None`, nie `Some([0; 6])`.
        assert_eq!(saved.players[0].perks, None);

        let rows: i64 = conn
            .query_row(r#"SELECT count(*) FROM "match""#, [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);
        assert!(!has_match(&conn, 2).unwrap());
        assert!(get_match(&conn, 2).unwrap().is_none());
    }

    #[test]
    fn zero_perks_are_stored_as_absent_and_real_perks_survive() {
        // Tryb bez run (same zera) nie udaje run: kolumny perk0..perk5 są NULL, a odczyt daje
        // `None`. Prawdziwe runy zapisują się i czytają bez zmian [baza-standards-4].
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut rec = record(1, 1000, Some(true), &five_vs_five());
        rec.players[0].perks = Some([8112, 8126, 8139, 8105, 8299, 8304]);
        rec.players[1].perks = Some([0; 6]);
        rec.players[2].perks = None;
        upsert_full(&conn, &rec).unwrap();

        let saved = get_match(&conn, 1).unwrap().expect("pełny mecz");
        let perks = |puuid: &str| -> Option<[i64; 6]> {
            saved
                .players
                .iter()
                .find(|player| player.puuid == puuid)
                .expect(puuid)
                .perks
        };
        assert_eq!(perks(OWNER), Some([8112, 8126, 8139, 8105, 8299, 8304]));
        assert_eq!(perks("p1"), None);
        assert_eq!(perks("p2"), None);
        let stored: [Option<i64>; 6] = conn
            .query_row(
                "SELECT perk0, perk1, perk2, perk3, perk4, perk5 FROM match_player
                 WHERE game_id = 1 AND puuid = 'p1'",
                [],
                |row| {
                    Ok([
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ])
                },
            )
            .unwrap();
        assert_eq!(stored, [None; 6]);
    }

    #[test]
    fn count_matches_counts_skeletons_and_full_matches() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        assert_eq!(count_matches(&conn).unwrap(), 0);

        upsert_full(&conn, &record(1, 1000, Some(false), &five_vs_five())).unwrap();
        upsert_skeleton(&conn, &record(2, 2000, None, &five_vs_five())).unwrap();
        assert_eq!(count_matches(&conn).unwrap(), 2);

        delete_match(&conn, 1).unwrap();
        assert_eq!(count_matches(&conn).unwrap(), 1);
    }

    #[test]
    fn upserting_the_same_match_twice_changes_nothing() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let full = record(1, 1000, Some(false), &five_vs_five());

        upsert_full(&conn, &full).unwrap();
        let first = get_match(&conn, 1).unwrap();
        upsert_full(&conn, &full).unwrap();

        assert_eq!(get_match(&conn, 1).unwrap(), first);
        let players: i64 = conn
            .query_row("SELECT count(*) FROM player", [], |row| row.get(0))
            .unwrap();
        assert_eq!(players, 10);
        let accounts: i64 = conn
            .query_row("SELECT count(*) FROM account", [], |row| row.get(0))
            .unwrap();
        assert_eq!(accounts, 1);
    }

    #[test]
    fn skeleton_upsert_does_not_overwrite_filled_fields() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        let full = get_match(&conn, 1).unwrap();

        upsert_skeleton(&conn, &record(1, 1000, None, &five_vs_five_skeleton())).unwrap();

        assert_eq!(get_match(&conn, 1).unwrap(), full);
    }

    #[test]
    fn skeleton_upsert_never_touches_a_full_arena_match() {
        // Pełny mecz Areny ma drużyny 1..8, a szkielet z sesji — tylko 100/200 i połowę lobby;
        // szkielet z innymi polami i dodatkowym graczem nie może niczego w nim zmienić
        // [design §18; baza-spec-4; baza-standards-3].
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let arena = [
            spec(OWNER, 2, true, 1),
            spec("partner", 2, false, 2),
            spec("w1", 1, false, 3),
            spec("e1", 5, false, 6),
        ];
        let mut arena_rec = record(1, 1000, Some(true), &arena);
        arena_rec.owner_team = 2;
        upsert_full(&conn, &arena_rec).unwrap();
        let full = get_match(&conn, 1).unwrap();

        let mut skeleton = record(
            1,
            1000,
            None,
            &[
                spec(OWNER, 100, true, 0),
                spec("partner", 200, false, 0),
                spec("dodany", 200, false, 0),
            ],
        );
        skeleton.queue_id = 1700;
        skeleton.queue_name = "Arena".into();
        skeleton.map_id = 30;
        upsert_skeleton(&conn, &skeleton).unwrap();

        assert_eq!(get_match(&conn, 1).unwrap(), full);
        let players: i64 = conn
            .query_row(
                "SELECT count(*) FROM match_player WHERE game_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(players, 4, "szkielet nie dopisuje graczy do pełnego meczu");
    }

    #[test]
    fn skeleton_refresh_updates_champions_and_keeps_player_count() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_skeleton(&conn, &record(1, 1000, None, &five_vs_five_skeleton())).unwrap();

        let picked = five_vs_five_skeleton()
            .into_iter()
            .map(|(puuid, team, is_owner, _, stats)| (puuid, team, is_owner, 99, stats))
            .collect::<Vec<_>>();
        upsert_skeleton(&conn, &record(1, 1000, None, &picked)).unwrap();

        let saved = get_match(&conn, 1).unwrap().expect("szkielet");
        assert_eq!(saved.players.len(), 10);
        assert!(saved.players.iter().all(|player| player.champion_id == 99));
    }

    #[test]
    fn skeleton_refresh_trims_players_missing_from_the_new_roster() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_skeleton(&conn, &record(1, 1000, None, &five_vs_five_skeleton())).unwrap();

        let trimmed: Vec<_> = five_vs_five_skeleton()
            .into_iter()
            .filter(|(puuid, ..)| *puuid != "p1")
            .collect();
        upsert_skeleton(&conn, &record(1, 1000, None, &trimmed)).unwrap();

        let saved = get_match(&conn, 1).unwrap().expect("szkielet");
        assert_eq!(saved.players.len(), 9);
        assert!(saved.players.iter().all(|player| player.puuid != "p1"));
        // Gracz wypadnięty z jedynego meczu i bez notatki znika też z `player`.
        let p1: i64 = conn
            .query_row(
                "SELECT count(*) FROM player WHERE puuid = 'p1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(p1, 0);
    }

    #[test]
    fn skeleton_with_only_the_owner_keeps_the_roster_and_champions() {
        // Odczyt z samym właścicielem to fallback niepełnej sesji (puste drużyny): nie kasuje
        // graczy ani nie zeruje znanych postaci [recenzja pełna].
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let with_champions: Vec<_> = five_vs_five()
            .into_iter()
            .map(|(puuid, team, is_owner, champion, _)| (puuid, team, is_owner, champion, None))
            .collect();
        upsert_skeleton(&conn, &record(1, 1000, None, &with_champions)).unwrap();

        let owner_only = [(OWNER, 100, true, 0, None)];
        upsert_skeleton(&conn, &record(1, 1000, None, &owner_only)).unwrap();

        let saved = get_match(&conn, 1).unwrap().expect("szkielet");
        assert_eq!(saved.players.len(), 10);
        let owner = saved.players.iter().find(|player| player.is_owner).unwrap();
        assert_eq!(owner.champion_id, 1);
    }

    #[test]
    fn skeleton_with_one_team_does_not_trim_the_hidden_enemies() {
        // Sesja w fazie ładowania bywa bez listy przeciwników: nie może wyczyścić ich z szkieletu.
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_skeleton(&conn, &record(1, 1000, None, &five_vs_five_skeleton())).unwrap();

        let allies: Vec<_> = five_vs_five_skeleton()
            .into_iter()
            .filter(|(_, team, ..)| *team == 100)
            .collect();
        upsert_skeleton(&conn, &record(1, 1000, None, &allies)).unwrap();

        let saved = get_match(&conn, 1).unwrap().expect("szkielet");
        assert_eq!(saved.players.len(), 10);
        assert_eq!(
            saved
                .players
                .iter()
                .filter(|player| player.team == 200)
                .count(),
            5
        );
    }

    #[test]
    fn skeleton_upsert_fills_queue_fields_from_a_later_read() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut first = record(1, 1000, None, &five_vs_five_skeleton());
        first.queue_id = 0;
        first.queue_name = String::new();
        first.map_id = 0;
        upsert_skeleton(&conn, &first).unwrap();
        let mut later = record(1, 1000, None, &five_vs_five_skeleton());
        later.queue_id = 2400;
        later.queue_name = "Chaos".into();
        later.map_id = 12;
        upsert_skeleton(&conn, &later).unwrap();

        let saved = get_match(&conn, 1).unwrap().expect("szkielet");
        assert_eq!(
            (saved.queue_id, saved.queue_name.as_str(), saved.map_id),
            (2400, "Chaos", 12)
        );
    }

    #[test]
    fn full_match_drops_players_who_did_not_play() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let with_extra = [
            spec(OWNER, 100, true, 1),
            spec("p1", 100, false, 2),
            spec("gone", 100, false, 3),
            spec("e1", 200, false, 6),
        ];
        upsert_skeleton(&conn, &record(1, 1000, None, &with_extra)).unwrap();

        let final_roster = [
            spec(OWNER, 100, true, 1),
            spec("p1", 100, false, 2),
            spec("e1", 200, false, 6),
        ];
        upsert_full(&conn, &record(1, 1000, Some(false), &final_roster)).unwrap();

        let saved = get_match(&conn, 1).unwrap().expect("pełny mecz");
        assert_eq!(saved.players.len(), 3);
        assert!(saved.players.iter().all(|player| player.puuid != "gone"));
    }

    #[test]
    fn delete_removes_the_match_with_its_players_and_notes() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 1, 'nota', 1, 1)",
            [],
        )
        .unwrap();

        delete_match(&conn, 1).unwrap();

        assert!(!has_match(&conn, 1).unwrap());
        let left: i64 = conn
            .query_row(
                "SELECT count(*) FROM match_player WHERE game_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
        let notes: i64 = conn
            .query_row("SELECT count(*) FROM note", [], |row| row.get(0))
            .unwrap();
        assert_eq!(notes, 0);
        // Wszyscy gracze byli tylko w tym meczu i bez notatek — sprzątanie usuwa sieroty.
        let players: i64 = conn
            .query_row("SELECT count(*) FROM player", [], |row| row.get(0))
            .unwrap();
        assert_eq!(players, 0);
    }

    fn player_exists(conn: &Connection, puuid: &str) -> bool {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM player WHERE puuid = ?1)",
            [puuid],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn cleanup_orphan_players_keeps_players_with_matches_or_notes() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        // `p1`: bez meczu, ale z notatką — zostaje. `p2`: bez meczu i bez notatki — sierota.
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 1, 'notatka', 1, 1)",
            [],
        )
        .unwrap();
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

        assert_eq!(cleanup_orphan_players(&conn).unwrap(), 2);

        assert!(player_exists(&conn, "p1"), "gracz z notatką zostaje");
        assert!(
            !player_exists(&conn, "p2"),
            "gracz bez meczu i notatki znika"
        );
        assert!(!player_exists(&conn, "duch"));
        assert!(player_exists(&conn, OWNER));
        assert!(player_exists(&conn, "e1"));
        let notes: i64 = conn
            .query_row("SELECT count(*) FROM note WHERE puuid = 'p1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(notes, 1, "notatka nie jest kasowana");
        assert_eq!(cleanup_orphan_players(&conn).unwrap(), 0);
    }

    #[test]
    fn deleting_an_unfinished_match_cleans_only_its_orphaned_players() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(2, 2000, Some(true), &five_vs_five())).unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 2, 'notatka', 1, 1)",
            [],
        )
        .unwrap();
        let skeleton = [
            spec(OWNER, 100, true, 0),
            spec("p1", 100, false, 0),
            spec("obcy", 100, false, 0),
            spec("e1", 200, false, 0),
        ];
        upsert_skeleton(&conn, &record(1, 1000, None, &skeleton)).unwrap();

        assert!(delete_unfinished(&conn, 1).unwrap());

        assert!(!player_exists(&conn, "obcy"), "sierota z usuniętego meczu");
        assert!(player_exists(&conn, OWNER), "gra też w meczu 2");
        assert!(player_exists(&conn, "e1"), "gra też w meczu 2");
        assert!(player_exists(&conn, "p1"), "ma notatkę");
    }

    #[test]
    fn deleting_a_match_keeps_a_player_with_a_note_in_another_match() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_full(&conn, &record(2, 2000, Some(true), &five_vs_five())).unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 2, 'notatka', 1, 1)",
            [],
        )
        .unwrap();
        // Drugi mecz traci wystąpienie `p1` — zostaje tylko notatka.
        conn.execute(
            "DELETE FROM match_player WHERE game_id = 2 AND puuid = 'p1'",
            [],
        )
        .unwrap();

        delete_match(&conn, 1).unwrap();

        assert!(
            player_exists(&conn, "p1"),
            "notatka w meczu 2 trzyma gracza"
        );
        assert!(player_exists(&conn, "e1"), "występuje w meczu 2");
        let notes: i64 = conn
            .query_row("SELECT count(*) FROM note WHERE puuid = 'p1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(notes, 1);
    }
}
