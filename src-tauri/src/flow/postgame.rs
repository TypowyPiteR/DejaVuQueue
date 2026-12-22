//! Widok „Koniec gry”: dane zakończonego meczu i notatki do graczy z tego meczu.

use crate::db::Db;
use crate::db::notes::{note_for, older_notes_count};
use crate::db::summary::summary_excluding;
use crate::error::AppResult;
use crate::model::{MatchPlayerRecord, MatchRecord, PostgamePlayer, PostgameView};

/// Buduje dane ekranu z zapisanego meczu (szkieletu albo pełnego meczu).
pub fn build_postgame(db: &Db, rec: &MatchRecord) -> AppResult<PostgameView> {
    let conn = db.lock()?;
    let player = |player: &MatchPlayerRecord| -> AppResult<PostgamePlayer> {
        // Wspólne mecze łącznie z tym; szkielet bez statystyk nie liczy się jeszcze do historii.
        let earlier = if rec.stats_fetched {
            summary_excluding(&conn, &rec.account_puuid, &player.puuid, Some(rec.game_id))?.matches
        } else {
            0
        };
        Ok(PostgamePlayer {
            puuid: player.puuid.clone(),
            game_name: player.game_name.clone().unwrap_or_default(),
            tag_line: player.tag_line.clone().unwrap_or_default(),
            champion_id: player.champion_id,
            is_ally: rec.is_ally(player),
            kills: player.kills,
            deaths: player.deaths,
            assists: player.assists,
            matches_after: earlier + u32::from(rec.stats_fetched),
            note: note_for(&conn, &player.puuid, rec.game_id)?,
            older_notes_count: older_notes_count(&conn, &player.puuid, rec.game_id)?,
        })
    };

    let others = rec
        .players
        .iter()
        .filter(|player| !player.is_owner)
        .map(player)
        .collect::<AppResult<Vec<_>>>()?;
    let owner = rec.players.iter().find(|player| player.is_owner);
    let me = match owner {
        Some(owner) => PostgamePlayer {
            puuid: owner.puuid.clone(),
            game_name: owner.game_name.clone().unwrap_or_default(),
            tag_line: owner.tag_line.clone().unwrap_or_default(),
            champion_id: owner.champion_id,
            is_ally: true,
            kills: owner.kills,
            deaths: owner.deaths,
            assists: owner.assists,
            matches_after: 0,
            note: None,
            older_notes_count: 0,
        },
        None => PostgamePlayer {
            puuid: rec.account_puuid.clone(),
            game_name: String::new(),
            tag_line: String::new(),
            champion_id: 0,
            is_ally: true,
            kills: None,
            deaths: None,
            assists: None,
            matches_after: 0,
            note: None,
            older_notes_count: 0,
        },
    };

    // Sojusznicy pierwsi, przeciwnicy po nich.
    let (allies, enemies): (Vec<_>, Vec<_>) = others.into_iter().partition(|player| player.is_ally);
    let mut players = allies;
    players.extend(enemies);

    Ok(PostgameView {
        game_id: rec.game_id,
        queue_name: rec.queue_name.clone(),
        owner_win: rec.owner_win,
        duration_s: rec.duration_s,
        me,
        players,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::{get_match, upsert_full, upsert_skeleton};
    use crate::db::notes::save_note;
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, five_vs_five, five_vs_five_skeleton, record, spec};

    /// Mecze 1 i 2 z historii (z `p1` i `e1`), potem bieżący mecz 3.
    fn with_history() -> Db {
        let db = open_in_memory().unwrap();
        {
            let conn = db.lock().unwrap();
            let duo = |enemy: bool| {
                let team = if enemy { 200 } else { 100 };
                vec![
                    spec(OWNER, 100, true, 1),
                    spec("p1", team, false, 2),
                    spec("e1", 200, false, 6),
                ]
            };
            upsert_full(&conn, &record(1, 1000, Some(true), &duo(false))).unwrap();
            upsert_full(&conn, &record(2, 2000, Some(false), &duo(true))).unwrap();
            save_note(&conn, "p1", 1, "stara notatka").unwrap();
        }
        db
    }

    #[test]
    fn postgame_lists_allies_then_enemies_and_excludes_owner_from_players() {
        let db = with_history();
        upsert_full(
            &db.lock().unwrap(),
            &record(3, 3000, Some(true), &five_vs_five()),
        )
        .unwrap();
        let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        let view = build_postgame(&db, &current).unwrap();

        assert_eq!(view.me.puuid, OWNER);
        assert!(view.me.is_ally);
        assert_eq!(view.owner_win, Some(true));
        assert_eq!(view.duration_s, Some(1500));
        assert_eq!(view.queue_name, "ARAM");
        assert_eq!(view.players.len(), 9);
        assert!(view.players.iter().all(|player| player.puuid != OWNER));
        let allies = view.players.iter().filter(|player| player.is_ally).count();
        let enemies = view.players.iter().filter(|player| !player.is_ally).count();
        assert_eq!((allies, enemies), (4, 5));
        // Sojusznicy są pierwsi, przeciwnicy po nich.
        let first_enemy = view
            .players
            .iter()
            .position(|player| !player.is_ally)
            .unwrap();
        assert!(
            view.players[..first_enemy]
                .iter()
                .all(|player| player.is_ally)
        );
        assert!(
            view.players[first_enemy..]
                .iter()
                .all(|player| !player.is_ally)
        );
    }

    #[test]
    fn postgame_shows_stats_shared_matches_and_notes() {
        let db = with_history();
        upsert_full(
            &db.lock().unwrap(),
            &record(3, 3000, Some(true), &five_vs_five()),
        )
        .unwrap();
        let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        let view = build_postgame(&db, &current).unwrap();

        let p1 = view
            .players
            .iter()
            .find(|player| player.puuid == "p1")
            .unwrap();
        assert_eq!(
            (p1.kills, p1.deaths, p1.assists),
            (Some(2), Some(1), Some(2))
        );
        // Dwa wcześniejsze wspólne mecze + ten.
        assert_eq!(p1.matches_after, 3);
        assert_eq!(p1.older_notes_count, 1);
        assert!(p1.note.is_none());
        let e1 = view
            .players
            .iter()
            .find(|player| player.puuid == "e1")
            .unwrap();
        assert_eq!(e1.matches_after, 3);
        assert_eq!(e1.older_notes_count, 0);
        let p2 = view
            .players
            .iter()
            .find(|player| player.puuid == "p2")
            .unwrap();
        assert_eq!(p2.matches_after, 1);
        assert_eq!(
            (p2.game_name.as_str(), p2.tag_line.as_str()),
            ("Gracz-p2", "EUNE")
        );
    }

    #[test]
    fn postgame_keeps_none_stats_for_skeleton_match() {
        let db = with_history();
        upsert_skeleton(
            &db.lock().unwrap(),
            &record(3, 3000, None, &five_vs_five_skeleton()),
        )
        .unwrap();
        let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        let view = build_postgame(&db, &current).unwrap();

        assert_eq!(view.owner_win, None);
        assert_eq!(view.duration_s, None);
        assert!(view.players.iter().all(|player| {
            player.kills.is_none() && player.deaths.is_none() && player.assists.is_none()
        }));
        // Bez statystyk nie ma wspólnej historii: ten mecz to pierwsze spotkanie.
        assert!(view.players.iter().all(|player| player.matches_after == 0));
        // Notatka z meczu 1 nadal jest starszą notatką.
        let p1 = view
            .players
            .iter()
            .find(|player| player.puuid == "p1")
            .unwrap();
        assert_eq!(p1.older_notes_count, 1);
    }

    #[test]
    fn postgame_shows_note_saved_for_this_match() {
        let db = with_history();
        {
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(3, 3000, Some(true), &five_vs_five())).unwrap();
            save_note(&conn, "p1", 3, "z tego meczu").unwrap();
        }
        let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        let view = build_postgame(&db, &current).unwrap();

        let p1 = view
            .players
            .iter()
            .find(|player| player.puuid == "p1")
            .unwrap();
        assert_eq!(
            p1.note.as_ref().map(|note| note.text.as_str()),
            Some("z tego meczu")
        );
        assert_eq!(p1.older_notes_count, 1);
    }
}
