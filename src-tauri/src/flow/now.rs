//! Ekran „Teraz”: bieżący mecz i wspólna historia z każdym graczem — bez bieżącego meczu.

use crate::db::Db;
use crate::db::players::shared_matches;
use crate::db::summary::{latest_note, summary_excluding};
use crate::error::AppResult;
use crate::model::{MatchPlayerRecord, MatchRecord, NowPlayer, NowView};

/// Buduje dane ekranu „Teraz” z zapisanego szkieletu bieżącego meczu.
/// Ile ostatnich wspólnych meczów pokazuje dymek karty.
const RECENT_MATCHES: u32 = 8;

pub fn build_now(db: &Db, skeleton: &MatchRecord) -> AppResult<NowView> {
    let conn = db.lock()?;
    let player = |player: &MatchPlayerRecord| -> AppResult<NowPlayer> {
        // Historia użytkownika ze sobą samym nie ma sensu.
        let (summary, recent_matches, latest_note) = if player.is_owner {
            (None, Vec::new(), None)
        } else {
            let summary = summary_excluding(
                &conn,
                &skeleton.account_puuid,
                &player.puuid,
                Some(skeleton.game_id),
            )?;
            (
                (summary.matches > 0).then_some(summary),
                shared_matches(
                    &conn,
                    &skeleton.account_puuid,
                    &player.puuid,
                    skeleton.game_id,
                    RECENT_MATCHES,
                )?,
                latest_note(&conn, &player.puuid)?,
            )
        };
        Ok(NowPlayer {
            puuid: player.puuid.clone(),
            game_name: player.game_name.clone().unwrap_or_default(),
            tag_line: player.tag_line.clone().unwrap_or_default(),
            champion_id: player.champion_id,
            is_ally: skeleton.is_ally(player),
            summary,
            last_match: recent_matches.first().cloned(),
            latest_note,
            recent_matches,
        })
    };

    let others = skeleton
        .players
        .iter()
        .filter(|player| !player.is_owner)
        .map(player)
        .collect::<AppResult<Vec<_>>>()?;
    let me = match skeleton.players.iter().find(|player| player.is_owner) {
        Some(owner) => player(owner)?,
        None => NowPlayer {
            puuid: skeleton.account_puuid.clone(),
            game_name: String::new(),
            tag_line: String::new(),
            champion_id: 0,
            is_ally: true,
            summary: None,
            last_match: None,
            latest_note: None,
            recent_matches: Vec::new(),
        },
    };

    Ok(NowView {
        game_id: skeleton.game_id,
        queue_name: skeleton.queue_name.clone(),
        arena: matches!(skeleton.queue_id, 1700 | 1710),
        me,
        allies: others
            .iter()
            .filter(|player| player.is_ally)
            .cloned()
            .collect(),
        enemies: others
            .into_iter()
            .filter(|player| !player.is_ally)
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::{get_match, upsert_full, upsert_skeleton};
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, record};

    fn lineup(fetched: bool) -> Vec<crate::db::testdata::PlayerSpec<'static>> {
        let stats = |champion: i64| fetched.then_some((champion as i32, 1, 2));
        vec![
            (OWNER, 100, true, 1, stats(1)),
            ("p1", 100, false, 2, stats(2)),
            ("e1", 200, false, 6, stats(6)),
        ]
    }

    #[test]
    fn now_view_splits_allies_and_enemies_and_leaves_out_the_current_game() {
        let db = open_in_memory().unwrap();
        {
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(1, 1000, Some(true), &lineup(true))).unwrap();
            conn.execute(
                "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
                 VALUES ('e1', 1, 'unika walk', 1, 1)",
                [],
            )
            .unwrap();
            // Bieżący mecz jest już w bazie — nawet ze statystykami nie liczy się do historii.
            upsert_full(&conn, &record(2, 2000, Some(false), &lineup(true))).unwrap();
        }
        let current = get_match(&db.lock().unwrap(), 2).unwrap().unwrap();

        let view = build_now(&db, &current).unwrap();

        assert_eq!(view.queue_name, "ARAM");
        assert_eq!(view.me.puuid, OWNER);
        assert!(view.me.summary.is_none());
        assert!(view.me.latest_note.is_none());
        let ally = &view.allies[0];
        assert_eq!((view.allies.len(), view.enemies.len()), (1, 1));
        assert_eq!(ally.puuid, "p1");
        assert!(ally.is_ally);
        assert_eq!(
            ally.summary.as_ref().map(|summary| summary.matches),
            Some(1)
        );
        assert_eq!(
            ally.last_match
                .as_ref()
                .map(|line| (line.game_id, line.is_ally)),
            Some((1, true))
        );
        assert_eq!(ally.latest_note, None);
        let enemy = &view.enemies[0];
        assert_eq!(enemy.puuid, "e1");
        assert!(!enemy.is_ally);
        assert_eq!(
            enemy
                .summary
                .as_ref()
                .map(|summary| (summary.matches, summary.enemies)),
            Some((1, 1))
        );
        assert_eq!(
            enemy.last_match.as_ref().map(|line| line.owner_win),
            Some(true)
        );
        assert_eq!(enemy.latest_note.as_deref(), Some("unika walk"));
    }

    #[test]
    fn players_seen_for_the_first_time_have_no_history() {
        let db = open_in_memory().unwrap();
        upsert_skeleton(&db.lock().unwrap(), &record(2, 2000, None, &lineup(false))).unwrap();
        let current = get_match(&db.lock().unwrap(), 2).unwrap().unwrap();

        let view = build_now(&db, &current).unwrap();

        assert!(
            view.allies
                .iter()
                .chain(&view.enemies)
                .all(|player| player.summary.is_none() && player.last_match.is_none())
        );
        assert_eq!((view.allies.len(), view.enemies.len()), (1, 1));
    }

    #[test]
    fn an_arena_match_is_marked_in_the_view() {
        // [zgłoszenie 12, pkt 8]: interfejs układa Arenę w dwóch kolumnach po kolei, bo klient nie
        // dzieli jej graczy na drużyny w trakcie meczu — po tej fladze w widoku.
        use crate::db::testdata::record;

        let db = open_in_memory().unwrap();
        let mut arena = record(3, 3000, None, &lineup(false));
        arena.queue_id = 1700;
        {
            let conn = db.lock().unwrap();
            upsert_skeleton(&conn, &record(2, 2000, None, &lineup(false))).unwrap();
            upsert_skeleton(&conn, &arena).unwrap();
        }
        let normal = get_match(&db.lock().unwrap(), 2).unwrap().unwrap();
        let arena = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        assert!(!build_now(&db, &normal).unwrap().arena);
        assert!(build_now(&db, &arena).unwrap().arena);
    }
}
