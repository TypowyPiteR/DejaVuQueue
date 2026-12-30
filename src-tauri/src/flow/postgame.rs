//! Widok „Koniec gry”: dane zakończonego meczu i notatki do graczy z tego meczu.

use crate::db::Db;
use crate::db::notes::{note_for, older_notes_count};
use crate::db::summary::summary_excluding;
use crate::error::AppResult;
use crate::model::{MatchPlayerRecord, MatchRecord, PostgamePlayer, PostgameView};

/// Gracz „Koniec gry” bez statystyk i notatek (pola uzupełniane przez wywołującego).
fn blank_player(
    puuid: String,
    game_name: String,
    tag_line: String,
    champion_id: i64,
    is_ally: bool,
) -> PostgamePlayer {
    PostgamePlayer {
        puuid,
        game_name,
        tag_line,
        champion_id,
        is_ally,
        kills: None,
        deaths: None,
        assists: None,
        win: None,
        matches_after: 0,
        note: None,
        older_notes_count: 0,
    }
}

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
        let is_ally = rec.is_ally(player);
        let mut card = blank_player(
            player.puuid.clone(),
            player.game_name.clone().unwrap_or_default(),
            player.tag_line.clone().unwrap_or_default(),
            player.champion_id,
            is_ally,
        );
        card.kills = player.kills;
        card.deaths = player.deaths;
        card.assists = player.assists;
        card.win = result_of(rec, player, is_ally);
        card.matches_after = earlier + u32::from(rec.stats_fetched);
        card.note = note_for(&conn, &player.puuid, rec.game_id)?;
        card.older_notes_count = older_notes_count(&conn, &player.puuid, rec.game_id)?;
        Ok(card)
    };

    let others = rec
        .players
        .iter()
        .filter(|player| !player.is_owner)
        .map(player)
        .collect::<AppResult<Vec<_>>>()?;
    let owner = rec.players.iter().find(|player| player.is_owner);
    let me = match owner {
        Some(owner) => {
            let mut card = blank_player(
                owner.puuid.clone(),
                owner.game_name.clone().unwrap_or_default(),
                owner.tag_line.clone().unwrap_or_default(),
                owner.champion_id,
                true,
            );
            card.kills = owner.kills;
            card.deaths = owner.deaths;
            card.assists = owner.assists;
            card.win = result_of(rec, owner, true);
            card
        }
        None => blank_player(
            rec.account_puuid.clone(),
            String::new(),
            String::new(),
            0,
            true,
        ),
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

/// Wynik gracza w tym meczu [zgłoszenie 9, pkt 14]: zapisany dla niego — w trybach z więcej niż
/// dwiema drużynami (Arena) pary mogą mieć różne wyniki — a gdy go brak, wynik jego strony:
/// sojusznicy jak użytkownik, przeciwnicy odwrotnie. `None` w meczu-szkieletcie.
fn result_of(rec: &MatchRecord, player: &MatchPlayerRecord, is_ally: bool) -> Option<bool> {
    player
        .win
        .or_else(|| rec.owner_win.map(|owner_win| is_ally == owner_win))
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

    #[test]
    fn each_player_shows_the_result_of_their_own_team() {
        // Zgłoszenie 9, pkt 14: znacznik na karcie gracza to wynik jego drużyny w tym meczu,
        // nie wynik użytkownika powtórzony na wszystkich dziesięciu kartach.
        for (owner_win, allies, enemies) in [
            (true, Some(true), Some(false)),
            (false, Some(false), Some(true)),
        ] {
            let db = with_history();
            upsert_full(
                &db.lock().unwrap(),
                &record(3, 3000, Some(owner_win), &five_vs_five()),
            )
            .unwrap();
            let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

            let view = build_postgame(&db, &current).unwrap();

            assert_eq!(view.me.win, Some(owner_win));
            assert_eq!(view.players.len(), 9);
            for player in &view.players {
                assert_eq!(
                    player.win,
                    if player.is_ally { allies } else { enemies },
                    "{}",
                    player.puuid
                );
            }
        }
    }

    #[test]
    fn a_player_keeps_their_own_result_when_it_differs_from_the_owners_side() {
        // Arena: wynik zapisany dla gracza decyduje — para przeciwnika może wygrać, choć
        // użytkownik i jego przegrana połowa lobby nie.
        let db = with_history();
        let mut arena = record(
            3,
            3000,
            Some(false),
            &[
                spec(OWNER, 2, true, 1),
                spec("partner", 2, false, 2),
                spec("rival", 7, false, 3),
            ],
        );
        // Jak w zapisanym meczu Areny: drużyna użytkownika to identyfikator jego pary, a wynik
        // każdego gracza pochodzi z jego własnych statystyk.
        arena.owner_team = 2;
        arena.players[0].win = Some(false);
        arena.players[1].win = Some(false);
        arena.players[2].win = Some(true);
        upsert_full(&db.lock().unwrap(), &arena).unwrap();
        let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        let view = build_postgame(&db, &current).unwrap();

        assert_eq!(view.me.win, Some(false));
        let of = |puuid: &str| {
            let player = view
                .players
                .iter()
                .find(|player| player.puuid == puuid)
                .unwrap();
            (player.is_ally, player.win)
        };
        assert_eq!(of("partner"), (true, Some(false)));
        assert_eq!(of("rival"), (false, Some(true)));
    }

    #[test]
    fn a_player_without_a_stored_result_gets_the_result_of_their_side() {
        let db = with_history();
        let mut saved = record(3, 3000, Some(true), &five_vs_five());
        for player in &mut saved.players {
            if !player.is_owner {
                player.win = None;
            }
        }
        upsert_full(&db.lock().unwrap(), &saved).unwrap();
        let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        let view = build_postgame(&db, &current).unwrap();

        for player in &view.players {
            assert_eq!(player.win, Some(player.is_ally), "{}", player.puuid);
        }
    }

    #[test]
    fn a_skeleton_match_has_no_result_for_any_player() {
        let db = with_history();
        upsert_skeleton(
            &db.lock().unwrap(),
            &record(3, 3000, None, &five_vs_five_skeleton()),
        )
        .unwrap();
        let current = get_match(&db.lock().unwrap(), 3).unwrap().unwrap();

        let view = build_postgame(&db, &current).unwrap();

        assert_eq!(view.me.win, None);
        assert!(view.players.iter().all(|player| player.win.is_none()));
    }
}
