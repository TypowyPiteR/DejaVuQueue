//! Lista graczy w „Historia” i karta gracza.

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::{AppError, AppResult};
use crate::model::{MatchLine, NoteRecord, Player, PlayerListRow, PlayerMatch, PlayerPage};

/// Polskie litery i ich odpowiedniki bez znaków diakrytycznych.
const DIACRITICS: [(char, char); 18] = [
    ('ą', 'a'),
    ('ć', 'c'),
    ('ę', 'e'),
    ('ł', 'l'),
    ('ń', 'n'),
    ('ó', 'o'),
    ('ś', 's'),
    ('ź', 'z'),
    ('ż', 'z'),
    ('Ą', 'a'),
    ('Ć', 'c'),
    ('Ę', 'e'),
    ('Ł', 'l'),
    ('Ń', 'n'),
    ('Ó', 'o'),
    ('Ś', 's'),
    ('Ź', 'z'),
    ('Ż', 'z'),
];

/// Wyrażenie SQL: nazwa z tagiem złożona do małych liter i bez diakrytyków
/// („Zębak#EUNE” → „zeba#eune”), żeby `LIKE` znalazło „zeba”.
fn folded_name_sql() -> String {
    DIACRITICS.iter().fold(
        String::from("lower(p.game_name || '#' || p.tag_line)"),
        |expression, (from, to)| format!("replace({expression}, '{from}', '{to}')"),
    )
}

/// Konto, na którym ostatnio grano — jego mecze pokazuje „Historia”.
pub fn owner_puuid(conn: &Connection) -> AppResult<Option<String>> {
    let puuid: Option<String> = conn
        .query_row(
            "SELECT puuid FROM account ORDER BY last_seen_ms DESC, puuid LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(puuid)
}

/// Gracze z meczów konta — od ostatniego wspólnego meczu (najnowsze na początku), przy tej samej
/// dacie od największej liczby meczów, bez samego właściciela; co najwyżej `limit`.
/// Lista „Historia” przy pustym polu wyszukiwania.
pub fn player_list(
    conn: &Connection,
    account_puuid: &str,
    limit: u32,
) -> AppResult<Vec<PlayerListRow>> {
    list(conn, account_puuid, None, limit)
}

/// Gracze z meczów konta, których nazwa lub tag zawiera fragment `query`
/// (co najmniej 2 znaki; bez rozróżniania wielkości liter i polskich znaków diakrytycznych),
/// bez samego właściciela.
pub fn search_players(
    conn: &Connection,
    account_puuid: &str,
    query: &str,
    limit: u32,
) -> AppResult<Vec<PlayerListRow>> {
    let fragment = query.trim();
    if fragment.chars().count() < 2 {
        return Ok(Vec::new());
    }
    list(
        conn,
        account_puuid,
        Some(format!("%{}%", escape_like(&fold(fragment)))),
        limit,
    )
}

/// Wspólne zapytanie obu list; `pattern` (wyrażenie `LIKE`) ogranicza nazwę z tagiem.
/// Gracze bez nazwy nie trafiają na listę „Historia” (liczą się w meczach i notatce)
/// [backlog zgł. 6 pkt 17; baza-spec-6].
fn list(
    conn: &Connection,
    account_puuid: &str,
    pattern: Option<String>,
    limit: u32,
) -> AppResult<Vec<PlayerListRow>> {
    let rows = conn
        .prepare(&format!(
            r#"
            SELECT p.puuid, p.game_name, p.tag_line, count(*) AS matches,
                   max(m.created_at_ms) AS last_at_ms,
                   (SELECT recent.champion_id
                      FROM match_player recent
                      JOIN "match" recent_match ON recent_match.game_id = recent.game_id
                     WHERE recent_match.account_puuid = ?1 AND recent.puuid = p.puuid
                     ORDER BY recent_match.created_at_ms DESC
                     LIMIT 1) AS last_champion_id
            FROM player p
            JOIN match_player mp ON mp.puuid = p.puuid
            JOIN "match" m ON m.game_id = mp.game_id
            WHERE m.account_puuid = ?1
              AND p.puuid != ?1
              AND p.game_name != ''
              AND (?2 IS NULL OR {} LIKE ?2 ESCAPE '\')
            GROUP BY p.puuid
            ORDER BY last_at_ms DESC, matches DESC, p.game_name
            LIMIT ?3
            "#,
            folded_name_sql()
        ))?
        .query_map(params![account_puuid, pattern, limit], |row| {
            Ok(PlayerListRow {
                puuid: row.get(0)?,
                game_name: row.get(1)?,
                tag_line: row.get(2)?,
                matches: row.get(3)?,
                last_at_ms: row.get(4)?,
                last_champion_id: row.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Kolumny `MatchLine` w kolejności czytanej przez [`match_line`]. Oba zapytania listy meczów
/// (`player_page` i `shared_matches`) mają te same numery parametrów: `?1` konto, `?2` gracz,
/// `?3` mecz bieżący (`NULL` albo `0`, gdy nic nie wykluczamy)
/// [baza-standards-0, baza-standards-1].
fn match_line_columns() -> String {
    format!(
        r#"m.game_id, m.created_at_ms, m.queue_name, mp.team = m.owner_team,
           coalesce(m.owner_win, 0), mp.champion_id,
           coalesce(mp.kills, 0), coalesce(mp.deaths, 0), coalesce(mp.assists, 0),
           m.stats_fetched, m.duration_s, m.queue_id,
           (SELECT count(*) FROM "match" later WHERE {})"#,
        super::summary::after_match_condition("later", "m.account_puuid", "m.created_at_ms")
    )
}

/// Wiersz `MatchLine` z kolumn [`match_line_columns`].
fn match_line(row: &rusqlite::Row<'_>) -> rusqlite::Result<MatchLine> {
    Ok(MatchLine {
        game_id: row.get(0)?,
        created_at_ms: row.get(1)?,
        queue_name: crate::queues::display_name(row.get(11)?, &row.get::<_, String>(2)?),
        is_ally: row.get(3)?,
        owner_win: row.get(4)?,
        champion_id: row.get(5)?,
        kills: row.get(6)?,
        deaths: row.get(7)?,
        assists: row.get(8)?,
        stats_fetched: row.get::<_, i64>(9)? == 1,
        duration_s: row.get(10)?,
        games_since: row.get(12)?,
    })
}

/// Ilu z podanych graczy jest już w bazie.
pub fn count_known(conn: &Connection, puuids: &[String]) -> AppResult<usize> {
    if puuids.is_empty() {
        return Ok(0);
    }
    let placeholders = vec!["?"; puuids.len()].join(", ");
    let known: i64 = conn.query_row(
        &format!("SELECT count(*) FROM player WHERE puuid IN ({placeholders})"),
        rusqlite::params_from_iter(puuids),
        |row| row.get(0),
    )?;
    Ok(known as usize)
}

/// Karta gracza: dane, podsumowanie i wspólne mecze od najnowszego. `exclude_game_id` — mecz
/// trwający (wybór, start, gra), którego nie liczy się do „ile gier temu”: to jeszcze nie
/// rozegrana gra [zgłoszenie 21, recenzja].
pub fn player_page(
    conn: &Connection,
    account_puuid: &str,
    puuid: &str,
    exclude_game_id: Option<i64>,
) -> AppResult<PlayerPage> {
    let player = conn
        .query_row(
            r#"
            SELECT p.puuid, p.game_name, p.tag_line,
                   coalesce((SELECT min(m.created_at_ms)
                               FROM match_player mp JOIN "match" m ON m.game_id = mp.game_id
                              WHERE m.account_puuid = ?1 AND mp.puuid = p.puuid), p.first_seen_ms),
                   coalesce((SELECT max(m.created_at_ms)
                               FROM match_player mp JOIN "match" m ON m.game_id = mp.game_id
                              WHERE m.account_puuid = ?1 AND mp.puuid = p.puuid), p.last_seen_ms)
            FROM player p
            WHERE p.puuid = ?2
            "#,
            params![account_puuid, puuid],
            |row| {
                Ok(Player {
                    puuid: row.get(0)?,
                    game_name: row.get(1)?,
                    tag_line: row.get(2)?,
                    first_seen_ms: row.get(3)?,
                    last_seen_ms: row.get(4)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| AppError::core_not_found_args("core.error.playerNotFound", &[puuid]))?;

    let summary = super::summary::summary(conn, account_puuid, puuid)?;

    let matches = conn
        .prepare(&format!(
            r#"
            SELECT {},
                   (SELECT me.champion_id FROM match_player me
                     WHERE me.game_id = m.game_id AND me.is_owner = 1),
                   n.id, n.puuid, n.game_id, n.text, n.created_at_ms, n.updated_at_ms
            FROM match_player mp
            JOIN "match" m ON m.game_id = mp.game_id
            LEFT JOIN note n ON n.game_id = m.game_id AND n.puuid = mp.puuid
            WHERE m.account_puuid = ?1 AND mp.puuid = ?2
            ORDER BY m.created_at_ms DESC
            "#,
            match_line_columns()
        ))?
        .query_map(params![account_puuid, puuid, exclude_game_id], |row| {
            let note = match row.get::<_, Option<i64>>(14)? {
                Some(id) => Some(NoteRecord {
                    id,
                    puuid: row.get(15)?,
                    game_id: row.get(16)?,
                    text: row.get(17)?,
                    created_at_ms: row.get(18)?,
                    updated_at_ms: row.get(19)?,
                }),
                None => None,
            };
            Ok(PlayerMatch {
                line: match_line(row)?,
                note,
                my_champion_id: row.get::<_, Option<i64>>(13)?.unwrap_or(0),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(PlayerPage {
        player,
        summary,
        matches,
    })
}

/// Mecze ze statystykami, w których konto grało z graczem — inne niż `exclude_game_id`,
/// od najnowszego; co najwyżej `limit`.
pub fn shared_matches(
    conn: &Connection,
    account_puuid: &str,
    puuid: &str,
    exclude_game_id: i64,
    limit: u32,
) -> AppResult<Vec<MatchLine>> {
    let lines = conn
        .prepare(&format!(
            r#"
            SELECT {}
            FROM match_player mp
            JOIN "match" m ON m.game_id = mp.game_id
            WHERE m.account_puuid = ?1 AND mp.puuid = ?2
              AND m.game_id != ?3 AND m.stats_fetched = 1
            ORDER BY m.created_at_ms DESC
            LIMIT ?4
            "#,
            match_line_columns()
        ))?
        .query_map(
            params![account_puuid, puuid, exclude_game_id, limit],
            match_line,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(lines)
}

/// Małe litery i bez polskich znaków diakrytycznych — tak samo jak po stronie SQL.
fn fold(text: &str) -> String {
    text.chars()
        .map(|character| {
            DIACRITICS
                .iter()
                .find(|(from, _)| *from == character)
                .map_or_else(|| character.to_ascii_lowercase(), |(_, to)| *to)
        })
        .collect()
}

/// Fragment szukany dosłownie: znaki specjalne `LIKE` dostają ukośnik.
fn escape_like(fragment: &str) -> String {
    let mut escaped = String::with_capacity(fragment.len());
    for character in fragment.chars() {
        if matches!(character, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::{upsert_full, upsert_skeleton};
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, five_vs_five, five_vs_five_skeleton, record, spec};
    use crate::error::AppError;
    use crate::model::Player;

    #[test]
    fn search_finds_fragment_case_insensitively() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut rec = record(
            1,
            1000,
            Some(true),
            &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
        );
        rec.players[1].game_name = Some("Zębak".into());
        rec.players[1].tag_line = Some("EUNE".into());
        upsert_full(&conn, &rec).unwrap();

        let rows = search_players(&conn, OWNER, "zeba", 20).unwrap();

        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].game_name.as_str(), rows[0].tag_line.as_str()),
            ("Zębak", "EUNE")
        );
        assert_eq!(
            (
                rows[0].matches,
                rows[0].last_at_ms,
                rows[0].last_champion_id
            ),
            (1, 1000, 2)
        );
        // Fragment w tagu, wielkie litery i diakrytyki w zapytaniu też działają.
        assert_eq!(search_players(&conn, OWNER, "eune", 20).unwrap().len(), 1);
        assert_eq!(search_players(&conn, OWNER, "ZEBA", 20).unwrap().len(), 1);
        assert_eq!(search_players(&conn, OWNER, "Zębak", 20).unwrap().len(), 1);
        assert!(search_players(&conn, OWNER, "zzz", 20).unwrap().is_empty());
    }

    #[test]
    fn search_returns_empty_for_short_query() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();

        assert!(search_players(&conn, OWNER, "", 20).unwrap().is_empty());
        assert!(search_players(&conn, OWNER, "p", 20).unwrap().is_empty());
        assert!(search_players(&conn, OWNER, "   ", 20).unwrap().is_empty());
    }

    #[test]
    fn search_excludes_the_owner_orders_by_last_seen_then_matches_and_respects_limit() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_full(
            &conn,
            &record(
                2,
                2000,
                Some(true),
                &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
            ),
        )
        .unwrap();

        let rows = search_players(&conn, OWNER, "gracz", 20).unwrap();

        assert_eq!(rows.len(), 9);
        assert_eq!(
            (rows[0].puuid.as_str(), rows[0].matches, rows[0].last_at_ms),
            ("p1", 2, 2000)
        );
        assert!(rows.iter().all(|row| row.puuid != OWNER));
        assert_eq!(search_players(&conn, OWNER, "gracz", 3).unwrap().len(), 3);
    }

    #[test]
    fn player_list_returns_everyone_by_last_seen_then_matches() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_full(
            &conn,
            &record(
                2,
                2000,
                Some(true),
                &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
            ),
        )
        .unwrap();

        let rows = player_list(&conn, OWNER, 20).unwrap();

        assert_eq!(rows.len(), 9);
        assert_eq!(
            (rows[0].puuid.as_str(), rows[0].matches, rows[0].last_at_ms),
            ("p1", 2, 2000)
        );
        assert!(rows.iter().all(|row| row.puuid != OWNER));
        assert_eq!(player_list(&conn, OWNER, 3).unwrap().len(), 3);
    }

    #[test]
    fn player_list_puts_the_most_recent_player_first() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_full(
            &conn,
            &record(
                2,
                2000,
                Some(true),
                &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
            ),
        )
        .unwrap();
        upsert_full(
            &conn,
            &record(
                3,
                3000,
                Some(true),
                &[spec(OWNER, 100, true, 1), spec("p10", 100, false, 2)],
            ),
        )
        .unwrap();

        let rows = player_list(&conn, OWNER, 20).unwrap();

        // Mniej meczów, ale ostatni mecz później — na górze listy.
        assert_eq!((rows[0].puuid.as_str(), rows[0].matches), ("p10", 1));
        assert_eq!(rows[1].puuid, "p1");
        let searched = search_players(&conn, OWNER, "gracz", 20).unwrap();
        assert_eq!(searched[0].puuid, "p10");
    }

    #[test]
    fn match_lines_show_the_short_queue_name() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut rec = record(
            1,
            1000,
            Some(true),
            &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
        );
        rec.queue_id = 420;
        rec.queue_name = "Rankingowa solo/duet".into();
        upsert_full(&conn, &rec).unwrap();

        // Baza trzyma nazwę z klienta; do pokazania jest krótka nazwa trybu 420.
        let page = player_page(&conn, OWNER, "p1", None).unwrap();
        assert_eq!(page.matches[0].line.queue_name, "Solo/Duo");
        let lines = shared_matches(&conn, OWNER, "p1", 0, 5).unwrap();
        assert_eq!(lines[0].queue_name, "Solo/Duo");
        let stored: String = conn
            .query_row(r#"SELECT queue_name FROM "match""#, [], |row| row.get(0))
            .unwrap();
        assert_eq!(stored, "Rankingowa solo/duet");
    }

    #[test]
    fn match_lines_carry_the_match_duration() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(
            &conn,
            &record(
                1,
                1000,
                Some(true),
                &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
            ),
        )
        .unwrap();

        // Oba zapytania budują `MatchLine`: strona gracza w „Historia” i karty „Teraz”.
        let page = player_page(&conn, OWNER, "p1", None).unwrap();
        assert_eq!(page.matches[0].line.duration_s, Some(1500));
        let lines = shared_matches(&conn, OWNER, "p1", 0, 5).unwrap();
        assert_eq!(lines[0].duration_s, Some(1500));
    }

    #[test]
    fn match_lines_tell_how_many_of_the_accounts_games_came_later() {
        // „Poprzedni mecz”, „2 mecze temu”: liczba zapisanych meczów konta po tym meczu.
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let with_p1 = [spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)];
        let without_p1 = [spec(OWNER, 100, true, 1), spec("q", 200, false, 3)];
        upsert_full(&conn, &record(1, 1000, Some(true), &with_p1)).unwrap();
        upsert_full(&conn, &record(2, 2000, Some(true), &with_p1)).unwrap();
        upsert_full(&conn, &record(3, 3000, Some(true), &without_p1)).unwrap();
        upsert_skeleton(&conn, &record(4, 4000, None, &without_p1)).unwrap();

        // „Historia”: po meczu 2 były mecze 3 i 4, po meczu 1 — jeszcze mecz 2.
        let page = player_page(&conn, OWNER, "p1", None).unwrap();
        let later: Vec<(i64, u32)> = page
            .matches
            .iter()
            .map(|played| (played.line.game_id, played.line.games_since))
            .collect();
        assert_eq!(later, [(2, 2), (1, 3)]);

        // „Historia” w trakcie gry (4): trwająca gra nie liczy się do liczby gier — poprzedni
        // mecz (2) jest „poprzednim meczem”, nie „3 mecze temu” [zgłoszenie 21, recenzja].
        let page = player_page(&conn, OWNER, "p1", Some(4)).unwrap();
        let later: Vec<(i64, u32)> = page
            .matches
            .iter()
            .map(|played| (played.line.game_id, played.line.games_since))
            .collect();
        assert_eq!(later, [(2, 1), (1, 2)]);

        // Karty „Teraz”: mecz bieżący (4) nie liczy się do liczby gier.
        let lines = shared_matches(&conn, OWNER, "p1", 4, 5).unwrap();
        let later: Vec<(i64, u32)> = lines
            .iter()
            .map(|line| (line.game_id, line.games_since))
            .collect();
        assert_eq!(later, [(2, 1), (1, 2)]);
    }

    #[test]
    fn count_known_counts_only_players_in_the_database() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(
            &conn,
            &record(
                1,
                1000,
                Some(true),
                &[spec(OWNER, 100, true, 1), spec("p1", 200, false, 2)],
            ),
        )
        .unwrap();

        assert_eq!(
            count_known(&conn, &[OWNER.into(), "p1".into(), "nikt".into()]).unwrap(),
            2
        );
        assert_eq!(count_known(&conn, &[]).unwrap(), 0);
    }

    #[test]
    fn players_without_a_name_are_hidden_from_the_list_but_keep_matches_and_notes() {
        // Backlog zgł. 6 pkt 17: graczy bez nazwy nie pokazujemy na liście „Historia”
        // (liczą się w meczach, notatka działa) [baza-spec-6].
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut rec = record(
            1,
            1000,
            Some(true),
            &[
                spec(OWNER, 100, true, 1),
                spec("p1", 100, false, 2),
                spec("anon", 100, false, 3),
            ],
        );
        rec.players[2].game_name = None;
        rec.players[2].tag_line = None;
        upsert_full(&conn, &rec).unwrap();
        crate::db::notes::save_note(&conn, "anon", 1, "gra cicho").unwrap();

        let rows = player_list(&conn, OWNER, 20).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].puuid, "p1");
        let searched = search_players(&conn, OWNER, "gracz", 20).unwrap();
        assert!(searched.iter().all(|row| row.puuid != "anon"));
        assert_eq!(searched.len(), 1);

        let page = player_page(&conn, OWNER, "anon", None).unwrap();
        assert_eq!(
            (
                page.player.game_name.as_str(),
                page.player.tag_line.as_str()
            ),
            ("", "")
        );
        assert_eq!(page.summary.matches, 1);
        assert_eq!(page.summary.notes_count, 1);
        assert_eq!(
            page.matches[0].note.as_ref().map(|note| note.text.as_str()),
            Some("gra cicho")
        );
    }

    #[test]
    fn player_page_lists_matches_newest_first_with_notes() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_full(
            &conn,
            &record(
                2,
                2000,
                Some(false),
                &[spec(OWNER, 100, true, 20), spec("p1", 200, false, 21)],
            ),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
             VALUES ('p1', 1, 'gra agresywnie', 5, 6)",
            [],
        )
        .unwrap();

        let page = player_page(&conn, OWNER, "p1", None).unwrap();

        assert_eq!(
            page.player,
            Player {
                puuid: "p1".into(),
                game_name: "Gracz-p1".into(),
                tag_line: "EUNE".into(),
                first_seen_ms: 1000,
                last_seen_ms: 2000,
            }
        );
        assert_eq!(page.summary.matches, 2);
        assert_eq!(page.matches.len(), 2);
        let newest = &page.matches[0];
        assert_eq!(newest.line.game_id, 2);
        assert_eq!((newest.line.is_ally, newest.line.owner_win), (false, false));
        assert_eq!(
            (newest.line.kills, newest.line.deaths, newest.line.assists),
            (21, 1, 2)
        );
        assert_eq!(newest.my_champion_id, 20);
        assert!(newest.note.is_none());
        let older = &page.matches[1];
        assert_eq!(
            (
                older.line.is_ally,
                older.line.owner_win,
                older.my_champion_id
            ),
            (true, true, 1)
        );
        assert_eq!(
            older.note.as_ref().map(|note| note.text.as_str()),
            Some("gra agresywnie")
        );
    }

    #[test]
    fn player_page_of_unknown_player_is_not_found() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();

        assert!(matches!(
            player_page(&conn, OWNER, "nikt", None),
            Err(AppError::NotFound(_))
        ));
    }

    #[test]
    fn page_line_of_skeleton_reports_missing_stats() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_skeleton(&conn, &record(2, 2000, None, &five_vs_five_skeleton())).unwrap();

        let page = player_page(&conn, OWNER, "p1", None).unwrap();

        assert_eq!(page.matches.len(), 2);
        assert!(!page.matches[0].line.stats_fetched);
        assert_eq!(
            (page.matches[0].line.kills, page.matches[0].line.owner_win),
            (0, false)
        );
        assert_eq!(page.summary.matches, 1);
    }
}
