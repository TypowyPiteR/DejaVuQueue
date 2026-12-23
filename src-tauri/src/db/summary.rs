//! Podsumowanie wspólnych meczów z graczem — liczone wyłącznie z meczów ze statystykami.

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::AppResult;
use crate::model::{ChampionCount, Summary};

/// Wspólne mecze konta z graczem — tylko mecze ze statystykami; brak takiego gracza daje puste podsumowanie.
pub fn summary(conn: &Connection, account_puuid: &str, puuid: &str) -> AppResult<Summary> {
    summary_excluding(conn, account_puuid, puuid, None)
}

/// Jak [`summary`], ale bez meczu `exclude_game_id` — dla ekranu „Teraz”, gdzie bieżący mecz
/// nie może liczyć się do wspólnej historii.
pub fn summary_excluding(
    conn: &Connection,
    account_puuid: &str,
    puuid: &str,
    exclude_game_id: Option<i64>,
) -> AppResult<Summary> {
    let scope = r#"
        FROM match_player mp
        JOIN "match" m ON m.game_id = mp.game_id
        WHERE m.account_puuid = ?1 AND mp.puuid = ?2 AND m.stats_fetched = 1
          AND (?3 IS NULL OR m.game_id != ?3)"#;

    let totals = conn.query_row(
        &format!(
            r#"
            SELECT count(*),
                   coalesce(sum(mp.team = m.owner_team), 0),
                   coalesce(sum(mp.team != m.owner_team), 0),
                   coalesce(sum(m.owner_win = 1), 0),
                   coalesce(sum(m.owner_win = 0), 0),
                   avg(mp.kills), avg(mp.deaths), avg(mp.assists),
                   min(m.created_at_ms), max(m.created_at_ms)
            {scope}
            "#
        ),
        params![account_puuid, puuid, exclude_game_id],
        |row| {
            let kda: [Option<f64>; 3] = [row.get(5)?, row.get(6)?, row.get(7)?];
            let avg_kda = kda[0].map(|kills| {
                [
                    kills as f32,
                    kda[1].unwrap_or(0.0) as f32,
                    kda[2].unwrap_or(0.0) as f32,
                ]
            });
            Ok((
                row.get::<_, u32>(0)?,
                row.get::<_, u32>(1)?,
                row.get::<_, u32>(2)?,
                row.get::<_, u32>(3)?,
                row.get::<_, u32>(4)?,
                avg_kda,
                row.get(8)?,
                row.get(9)?,
            ))
        },
    )?;

    let champions = conn
        .prepare(&format!(
            r#"
            SELECT mp.champion_id, count(*) AS played {scope}
            GROUP BY mp.champion_id
            ORDER BY played DESC, mp.champion_id
            "#
        ))?
        .query_map(params![account_puuid, puuid, exclude_game_id], |row| {
            Ok(ChampionCount {
                champion_id: row.get(0)?,
                count: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let notes_count: u32 = conn.query_row(
        "SELECT count(*) FROM note WHERE puuid = ?1",
        [puuid],
        |row| row.get(0),
    )?;

    let (matches, allies, enemies, wins, losses, avg_kda, first_at_ms, last_at_ms) = totals;
    let games_since_last = match last_at_ms {
        Some(at) => Some(games_after(conn, account_puuid, at, exclude_game_id)?),
        None => None,
    };
    Ok(Summary {
        matches,
        allies,
        enemies,
        wins,
        losses,
        avg_kda,
        first_at_ms,
        last_at_ms,
        games_since_last,
        champions,
        notes_count,
    })
}

/// Ile meczów konta zapisanych w bazie przyszło po chwili `at_ms` — do nazw „poprzedni mecz”,
/// „2 mecze temu”. Bez meczu `exclude_game_id`: mecz bieżący nie liczy się jako zagrana gra.
pub fn games_after(
    conn: &Connection,
    account_puuid: &str,
    at_ms: i64,
    exclude_game_id: Option<i64>,
) -> AppResult<u32> {
    Ok(conn.query_row(
        r#"
        SELECT count(*) FROM "match"
        WHERE account_puuid = ?1 AND created_at_ms > ?2
          AND (?3 IS NULL OR game_id != ?3)
        "#,
        params![account_puuid, at_ms, exclude_game_id],
        |row| row.get(0),
    )?)
}

/// Treść ostatniej notatki o graczu (z dowolnego meczu).
pub fn latest_note(conn: &Connection, puuid: &str) -> AppResult<Option<String>> {
    let note = conn
        .query_row(
            "SELECT text FROM note WHERE puuid = ?1 ORDER BY updated_at_ms DESC, id DESC LIMIT 1",
            [puuid],
            |row| row.get(0),
        )
        .optional()?;
    Ok(note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::upsert_full;
    use crate::db::matches::upsert_skeleton;
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, five_vs_five, five_vs_five_skeleton, record, spec};
    use crate::model::ChampionCount;

    #[test]
    fn summary_ignores_matches_without_stats() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_skeleton(&conn, &record(2, 2000, None, &five_vs_five_skeleton())).unwrap();

        let summary = summary(&conn, OWNER, "p1").unwrap();

        assert_eq!(summary.matches, 1);
        assert_eq!(
            (
                summary.wins,
                summary.losses,
                summary.allies,
                summary.enemies
            ),
            (1, 0, 1, 0)
        );
        assert_eq!(
            (summary.first_at_ms, summary.last_at_ms),
            (Some(1000), Some(1000))
        );
        assert_eq!(summary.avg_kda, Some([2.0, 1.0, 2.0]));
        assert_eq!(
            summary.champions,
            [ChampionCount {
                champion_id: 2,
                count: 1
            }]
        );
        assert_eq!(summary.notes_count, 0);
    }

    #[test]
    fn summary_counts_allies_and_enemies_by_team() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let duo = |enemy: bool, champion: i64| {
            let team = if enemy { 200 } else { 100 };
            vec![spec(OWNER, 100, true, 1), spec("p", team, false, champion)]
        };
        upsert_full(&conn, &record(1, 1000, Some(true), &duo(false, 7))).unwrap();
        upsert_full(&conn, &record(2, 2000, Some(false), &duo(false, 7))).unwrap();
        upsert_full(&conn, &record(3, 3000, Some(true), &duo(false, 7))).unwrap();
        upsert_full(&conn, &record(4, 4000, Some(false), &duo(true, 9))).unwrap();
        conn.execute(
            "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms) VALUES ('p', 1, 'gra agresywnie', 1, 1)",
            [],
        )
        .unwrap();

        let summary = summary(&conn, OWNER, "p").unwrap();

        assert_eq!(
            (summary.matches, summary.allies, summary.enemies),
            (4, 3, 1)
        );
        assert_eq!((summary.wins, summary.losses), (2, 2));
        assert_eq!(
            (summary.first_at_ms, summary.last_at_ms),
            (Some(1000), Some(4000))
        );
        assert_eq!(
            summary.champions,
            [
                ChampionCount {
                    champion_id: 7,
                    count: 3
                },
                ChampionCount {
                    champion_id: 9,
                    count: 1
                }
            ]
        );
        assert_eq!(summary.notes_count, 1);
    }

    #[test]
    fn summary_tells_how_many_of_the_accounts_games_came_after_the_last_shared_one() {
        // „Poprzedni mecz”, „2 mecze temu”: liczone z meczów konta zapisanych w bazie; na ekranie
        // „Teraz” mecz bieżący nie liczy się jako gra.
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let duo = vec![spec(OWNER, 100, true, 1), spec("p", 100, false, 7)];
        upsert_full(&conn, &record(1, 1000, Some(true), &duo)).unwrap();
        upsert_full(&conn, &record(2, 2000, Some(true), &five_vs_five())).unwrap();
        upsert_full(&conn, &record(3, 3000, Some(true), &five_vs_five())).unwrap();
        upsert_skeleton(&conn, &record(4, 4000, None, &five_vs_five_skeleton())).unwrap();

        // Ostatni wspólny mecz to mecz 1; po nim były mecze 2, 3 i 4 (ten ostatni to szkielet).
        assert_eq!(
            summary(&conn, OWNER, "p").unwrap().games_since_last,
            Some(3)
        );
        // Z meczem bieżącym (4) poza liczbą gier.
        assert_eq!(
            summary_excluding(&conn, OWNER, "p", Some(4))
                .unwrap()
                .games_since_last,
            Some(2)
        );
        // Nieznany gracz: brak wspólnego meczu.
        assert_eq!(
            summary(&conn, OWNER, "nikt").unwrap().games_since_last,
            None
        );
    }

    #[test]
    fn summary_of_unknown_player_is_empty() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();

        let summary = summary(&conn, OWNER, "nikt").unwrap();

        assert_eq!(summary, Summary::default());
    }

    #[test]
    fn summary_is_scoped_to_the_account() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut other = record(
            1,
            1000,
            Some(true),
            &[spec("ktos-inny", 100, true, 1), spec("p1", 200, false, 2)],
        );
        other.account_puuid = "ktos-inny".into();
        upsert_full(&conn, &record(2, 2000, Some(true), &five_vs_five())).unwrap();
        upsert_full(&conn, &other).unwrap();

        let summary = summary(&conn, OWNER, "p1").unwrap();

        assert_eq!(summary.matches, 1);
    }
}
