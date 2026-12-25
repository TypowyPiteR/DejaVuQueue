//! Ekran lobby: osoby z lobby klienta i ich wspólna historia z użytkownikiem — bez bieżącego meczu.

use crate::db::Db;
use crate::db::players::shared_matches;
use crate::db::summary::{latest_note, summary_excluding};
use crate::error::AppResult;
use crate::model::{LobbyPlayer, LobbyView};

/// Ile ostatnich wspólnych meczów pokazuje dymek karty.
const RECENT_MATCHES: u32 = 8;

/// Fazy klienta, w których jest lobby i wolno je czytać: lobby, szukanie gry, sprawdzenie
/// gotowości, zgłoszenie do turnieju (w Clashu zespół czeka w nim z lobby kilkanaście minut).
pub fn is_lobby_phase(phase: &str) -> bool {
    matches!(
        phase,
        "Lobby" | "Matchmaking" | "ReadyCheck" | "CheckedIntoTournament"
    )
}

/// Fazy, w których dane lobby zostają na ekranie: dopóki nie przyjdą karty meczu (wybór postaci,
/// ekran ładowania), żeby między lobby a kartami nie mignęło „Czekam na rozpoczęcie gry”.
pub fn lobby_stays(phase: &str) -> bool {
    is_lobby_phase(phase) || matches!(phase, "ChampSelect" | "GameStart")
}

/// Osoba z lobby, której nazwa jest już znana.
pub struct LobbyPerson {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    /// Ikona przywoływacza z klienta (w lobby nie ma jeszcze postaci).
    pub icon_id: i64,
    pub is_me: bool,
}

/// Buduje dane ekranu lobby: użytkownik pierwszy, potem pozostali w kolejności z klienta.
/// Historia każdego gracza liczy się ze wszystkich zapisanych meczów — meczu bieżącego nie ma.
pub fn build_lobby(
    db: &Db,
    owner_puuid: &str,
    queue_name: &str,
    capacity: i64,
    members: &[LobbyPerson],
) -> AppResult<LobbyView> {
    let conn = db.lock()?;
    let mut players = Vec::with_capacity(members.len());
    for person in members {
        // Historia użytkownika ze sobą samym nie ma sensu.
        let (summary, recent_matches, latest_note) = if person.is_me {
            (None, Vec::new(), None)
        } else {
            let summary = summary_excluding(&conn, owner_puuid, &person.puuid, None)?;
            (
                (summary.matches > 0).then_some(summary),
                // `0` nie jest identyfikatorem żadnego meczu, więc nic nie jest wykluczone.
                shared_matches(&conn, owner_puuid, &person.puuid, 0, RECENT_MATCHES)?,
                latest_note(&conn, &person.puuid)?,
            )
        };
        players.push(LobbyPlayer {
            puuid: person.puuid.clone(),
            game_name: person.game_name.clone(),
            tag_line: person.tag_line.clone(),
            icon_id: person.icon_id,
            is_me: person.is_me,
            summary,
            last_match: recent_matches.first().cloned(),
            latest_note,
            recent_matches,
        });
    }
    // Sortowanie jest stabilne: pozostali zachowują kolejność z klienta.
    players.sort_by_key(|player| !player.is_me);
    Ok(LobbyView {
        queue_name: queue_name.to_string(),
        capacity,
        members: players,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::upsert_full;
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, record};

    fn lineup() -> Vec<crate::db::testdata::PlayerSpec<'static>> {
        let stats = |champion: i64| Some((champion as i32, 1, 2));
        vec![
            (OWNER, 100, true, 1, stats(1)),
            ("p1", 100, false, 2, stats(2)),
            ("e1", 200, false, 6, stats(6)),
        ]
    }

    fn person(puuid: &str, is_me: bool) -> LobbyPerson {
        LobbyPerson {
            puuid: puuid.into(),
            game_name: format!("Gracz-{puuid}"),
            tag_line: "EUNE".into(),
            icon_id: 7,
            is_me,
        }
    }

    #[test]
    fn build_lobby_puts_the_owner_first_and_reads_the_history() {
        let db = open_in_memory().unwrap();
        {
            let conn = db.lock().unwrap();
            upsert_full(&conn, &record(1, 1000, Some(true), &lineup())).unwrap();
            upsert_full(&conn, &record(2, 2000, Some(false), &lineup())).unwrap();
            conn.execute(
                "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
                 VALUES ('p1', 2, 'gra agresywnie', 1, 1)",
                [],
            )
            .unwrap();
        }

        let view = build_lobby(
            &db,
            OWNER,
            "ARAM: Chaos",
            5,
            &[
                person("p2", false),
                person("p1", false),
                person(OWNER, true),
            ],
        )
        .unwrap();

        assert_eq!(
            (view.queue_name.as_str(), view.capacity),
            ("ARAM: Chaos", 5)
        );
        let order: Vec<&str> = view
            .members
            .iter()
            .map(|member| member.puuid.as_str())
            .collect();
        assert_eq!(order, [OWNER, "p2", "p1"]);
        let me = &view.members[0];
        assert!(me.is_me);
        assert!(me.summary.is_none() && me.recent_matches.is_empty());
        let first = &view.members[1];
        assert!(!first.is_me && first.summary.is_none() && first.last_match.is_none());
        let known = &view.members[2];
        assert_eq!(known.icon_id, 7);
        assert_eq!(
            known.summary.as_ref().map(|summary| summary.matches),
            Some(2)
        );
        assert_eq!(known.last_match.as_ref().map(|line| line.game_id), Some(2));
        assert_eq!(known.recent_matches.len(), 2);
        assert_eq!(known.latest_note.as_deref(), Some("gra agresywnie"));
    }

    #[test]
    fn the_lobby_response_is_parsed_narrowly_and_tolerates_missing_fields() {
        use crate::lcu::raw::Lobby;
        // Pełna odpowiedź z polami-poświadczeniami (jak u prawdziwego klienta): czytane są tylko
        // potrzebne pola, a poświadczenia nie trafiają do struktury.
        let full: Lobby = serde_json::from_str(
            r#"{"members":[{"summonerId":1006,"puuid":"p1","summonerIconId":29,"isBot":false,"isSpectator":false,"isLeader":true}],
                "localMember":{"puuid":"me"},"gameConfig":{"queueId":450,"maxLobbySize":5,"gameMode":"KIWI"},
                "multiUserChatPassword":"SECRET-chat","mucJwtDto":{"jwt":"SECRET.jwt"}}"#,
        )
        .unwrap();
        assert_eq!(full.members.len(), 1);
        assert_eq!(full.members[0].puuid, "p1");
        assert_eq!(full.local_member.puuid, "me");
        assert_eq!(
            (full.game_config.queue_id, full.game_config.max_lobby_size),
            (450, 5)
        );
        assert!(
            !format!("{full:?}").contains("SECRET"),
            "poświadczenia z odpowiedzi klienta zostały w strukturze"
        );
        // Niekompletna odpowiedź: brakujące pola dostają wartości domyślne, nic nie panikuje.
        let bare: Lobby = serde_json::from_str("{}").unwrap();
        assert!(bare.members.is_empty() && bare.game_config.queue_id == 0);
        let no_config: Lobby = serde_json::from_str(r#"{"members":[{}]}"#).unwrap();
        assert_eq!(no_config.members[0].puuid, "");
    }

    #[test]
    fn phase_rules() {
        for phase in [
            "Lobby",
            "Matchmaking",
            "ReadyCheck",
            "CheckedIntoTournament",
        ] {
            assert!(is_lobby_phase(phase) && lobby_stays(phase), "{phase}");
        }
        for phase in ["ChampSelect", "GameStart"] {
            assert!(!is_lobby_phase(phase) && lobby_stays(phase), "{phase}");
        }
        for phase in [
            "InProgress",
            "WaitingForStats",
            "EndOfGame",
            "None",
            "Reconnect",
        ] {
            assert!(!is_lobby_phase(phase) && !lobby_stays(phase), "{phase}");
        }
    }
}
