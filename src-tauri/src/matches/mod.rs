//! Mapowanie odpowiedzi klienta League na model aplikacji i reguła [D17]: które mecze zapisujemy.

use std::collections::HashMap;

use crate::db::Db;
use crate::db::matches::{delete_match, get_match, upsert_full};
use crate::db::players::count_known;
use crate::error::{AppError, AppResult};
use crate::journal::now_ms;
use crate::lcu::raw::{CurrentSummoner, FullMatch, GameflowSession, Summoner};
use crate::model::{MatchPlayerRecord, MatchRecord};
use serde::{Deserialize, Serialize};

/// Mapa Teamfight Tactics — tych gier nie zapisujemy [D17].
pub const TFT_MAP_ID: i64 = 22;

/// Sesja klienta zna dwie listy drużyn; tryby z większą liczbą drużyn (Arena) rozdziela je dopiero pełny mecz.
const TEAM_ONE: i64 = 100;
const TEAM_TWO: i64 = 200;

const PERK_SLOTS: [&str; 6] = ["perk0", "perk1", "perk2", "perk3", "perk4", "perk5"];

impl MatchRecord {
    /// [D18]: sojusznik to gracz z tej samej drużyny co użytkownik.
    pub fn is_ally(&self, player: &MatchPlayerRecord) -> bool {
        player.team == self.owner_team
    }
}

/// Mecz w fazie gry, którego program nie zapisuje [D17] — i dlaczego; do napisu na ekranie „Teraz”.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outside {
    /// Narzędzie treningowe: samotny trening.
    Training,
    /// Poza użytkownikiem nie gra w nim żaden człowiek (na przykład własna gra z samymi botami).
    Alone,
    /// Teamfight Tactics.
    Tft,
}

/// Narzędzie treningowe: tryb gry i kolejka u klienta.
const PRACTICE_MODE: &str = "PRACTICETOOL";
const PRACTICE_QUEUE: i64 = 4000;

/// [D17]: zapisywany jest mecz, w którym oprócz użytkownika gra choć jeden człowiek (boty nie mają
/// `puuid`), poza TFT i treningiem. Lista graczy bywa jeszcze pusta — wtedy mecz traktujemy jako
/// zapisywany, a decyzję potwierdza pełny mecz (`merge_full_match`). `Some` mówi, dlaczego mecz
/// zapisywany nie jest; sesja bez meczu (identyfikator 0, np. stare lobby) nie ma powodu.
pub fn outside_of(session: &GameflowSession) -> Option<Outside> {
    let game = &session.game_data;
    if game.game_id == 0 {
        return None;
    }
    if game.queue.map_id == TFT_MAP_ID {
        return Some(Outside::Tft);
    }
    if game.game_mode == PRACTICE_MODE || game.queue.id == PRACTICE_QUEUE {
        return Some(Outside::Training);
    }
    let humans = game
        .team_one
        .iter()
        .chain(&game.team_two)
        .filter(|player| !player.puuid.is_empty())
        .count();
    if (game.team_one.is_empty() && game.team_two.is_empty()) || humans >= 2 {
        None
    } else {
        Some(Outside::Alone)
    }
}

/// Czy mecz z sesji jest zapisywany — czyli ma identyfikator i nie jest poza zakresem
/// ([`outside_of`]).
pub fn is_recorded_game(session: &GameflowSession) -> bool {
    session.game_data.game_id != 0 && outside_of(session).is_none()
}

/// Kolejki Areny (1700, 1710) — jedno wspólne miejsce na te identyfikatory: dla zapisanego meczu
/// (bez sesji z trybem gry) Arena to właśnie jedna z tych kolejek [design D17].
pub fn is_arena_queue(queue_id: i64) -> bool {
    matches!(queue_id, 1700 | 1710)
}

/// Arena [D17], [D18]: klient wkłada wszystkich graczy do jednej listy (`teamOne`) i nie podaje
/// drużyn — prawdziwe są dopiero w pełnym meczu (`stats.playerSubteamId`). Rozpoznawana po trybie
/// gry `CHERRY`, zapasowo po kolejce 1700 albo 1710.
pub fn is_arena(session: &GameflowSession) -> bool {
    let game = &session.game_data;
    game.game_mode == "CHERRY" || is_arena_queue(game.queue.id)
}

/// Szkielet meczu zapisywany w chwili rozpoczęcia gry [D16]; `None`, gdy mecz nie podlega zapisowi.
/// `names` to poznane już nazwy graczy (klucz: `puuid`).
pub fn skeleton_from_session(
    session: &GameflowSession,
    account: &CurrentSummoner,
    names: &HashMap<String, Summoner>,
) -> Option<MatchRecord> {
    if !is_recorded_game(session) {
        return None;
    }
    let game = &session.game_data;
    // W Arenie lista klienta nie mówi, kto gra z użytkownikiem w parze: do pełnego meczu
    // sojusznikiem jest tylko użytkownik, a pozostali są przeciwnikami.
    let arena = is_arena(session);
    let mut players = Vec::new();
    let mut owner_team = TEAM_ONE;
    for (team, members) in [(TEAM_ONE, &game.team_one), (TEAM_TWO, &game.team_two)] {
        for member in members {
            if member.puuid.is_empty() {
                continue;
            }
            let is_owner = member.puuid == account.puuid;
            let side = if arena && !is_owner { TEAM_TWO } else { team };
            if is_owner {
                owner_team = side;
            }
            players.push(skeleton_player(
                &member.puuid,
                side,
                is_owner,
                member.champion_id,
                account,
                names,
            ));
        }
    }
    if !players.iter().any(|player| player.is_owner) {
        players.push(skeleton_player(
            &account.puuid,
            owner_team,
            true,
            0,
            account,
            names,
        ));
    }

    Some(MatchRecord {
        game_id: game.game_id,
        account_puuid: account.puuid.clone(),
        created_at_ms: now_ms(),
        duration_s: None,
        queue_id: game.queue.id,
        queue_name: game.queue.description.clone(),
        map_id: game.queue.map_id,
        owner_team,
        owner_win: None,
        game_version: None,
        stats_fetched: false,
        players,
    })
}

#[allow(clippy::too_many_arguments)]
fn skeleton_player(
    puuid: &str,
    team: i64,
    is_owner: bool,
    champion_id: i64,
    account: &CurrentSummoner,
    names: &HashMap<String, Summoner>,
) -> MatchPlayerRecord {
    let (game_name, tag_line) = if is_owner {
        (
            Some(account.game_name.clone()),
            Some(account.tag_line.clone()),
        )
    } else {
        let name = names.get(puuid);
        (
            name.map(|summoner| summoner.game_name.clone()),
            name.map(|summoner| summoner.tag_line.clone()),
        )
    };
    MatchPlayerRecord {
        puuid: puuid.to_string(),
        game_name,
        tag_line,
        team,
        is_owner,
        champion_id,
        kills: None,
        deaths: None,
        assists: None,
        win: None,
        spell1_id: None,
        spell2_id: None,
        perks: None,
        perk_primary_style: None,
        perk_sub_style: None,
        stats_json: None,
    }
}

/// Uzupełnia szkielet danymi pełnego meczu: statystyki, wynik, drużyny i nazwy wszystkich ludzi.
/// Pola, których pełny mecz nie zawiera (np. opis kolejki), zostają z szkieletu.
pub fn merge_full_match(rec: &mut MatchRecord, full: &FullMatch) -> AppResult<()> {
    if full.game_id != 0 && full.game_id != rec.game_id {
        return Err(AppError::core_invalid_args(
            "core.error.mergeMismatch",
            &[&full.game_id.to_string(), &rec.game_id.to_string()],
        ));
    }
    let team_win = |team_id: i64| {
        full.teams
            .iter()
            .find(|team| team.team_id == team_id)
            .and_then(|team| win_from(&team.win))
    };
    // Arena i inne tryby z większą liczbą drużyn: klient zna tylko dwa identyfikatory drużyn
    // (po połowie graczy lobby), a prawdziwą drużynę gracza dają jego statystyki. Drużyną gracza
    // jest wtedy ta „mniejsza” — sojusznikiem zostaje partner z pary, nie cała połowa lobby.
    let subteam =
        |stats: &serde_json::Value| stats["playerSubteamId"].as_i64().filter(|id| *id > 0);

    let mut players = Vec::new();
    let mut owner_team = rec.owner_team;
    for participant in &full.participants {
        let Some(player) = full
            .participant_identities
            .iter()
            .find(|identity| identity.participant_id == participant.participant_id)
            .map(|identity| &identity.player)
        else {
            continue;
        };
        if player.puuid.is_empty() {
            continue;
        }
        let stats = &participant.stats;
        let team = subteam(stats).unwrap_or(participant.team_id);
        let is_owner = player.puuid == rec.account_puuid;
        if is_owner {
            owner_team = team;
        }

        let number = |key: &str| stats[key].as_i64();
        let perks = PERK_SLOTS.map(number);
        players.push(MatchPlayerRecord {
            puuid: player.puuid.clone(),
            game_name: non_empty(&player.game_name),
            tag_line: non_empty(&player.tag_line),
            team,
            is_owner,
            champion_id: participant.champion_id,
            kills: number("kills").map(|value| value as i32),
            deaths: number("deaths").map(|value| value as i32),
            assists: number("assists").map(|value| value as i32),
            win: team_win(team).or_else(|| stats["win"].as_bool()),
            spell1_id: Some(participant.spell1_id),
            spell2_id: Some(participant.spell2_id),
            perks: perks
                .iter()
                .all(Option::is_some)
                .then(|| perks.map(|value| value.unwrap_or(0))),
            perk_primary_style: number("perkPrimaryStyle"),
            perk_sub_style: number("perkSubStyle"),
            stats_json: stats.as_object().map(|_| stats.to_string()),
        });
    }

    if full.game_creation != 0 {
        rec.created_at_ms = full.game_creation;
    }
    if full.game_duration != 0 {
        rec.duration_s = Some(full.game_duration);
    }
    if full.queue_id != 0 {
        rec.queue_id = full.queue_id;
    }
    if full.map_id != 0 {
        rec.map_id = full.map_id;
    }
    if !full.game_version.is_empty() {
        rec.game_version = Some(full.game_version.clone());
    }
    rec.owner_team = owner_team;
    rec.owner_win = team_win(owner_team).or_else(|| {
        players
            .iter()
            .find(|player| player.is_owner)
            .and_then(|player| player.win)
    });
    rec.stats_fetched = true;
    rec.players = players;
    Ok(())
}

/// Wynik zapisu pełnego meczu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// Mecz zapisany; `new_players` to gracze, których wcześniej nie było w bazie.
    Match { new_players: u32 },
    /// Mecz poza zakresem [D17] — sam użytkownik (sami boty, samotny trening) albo TFT;
    /// nie zostaje w bazie.
    Filtered,
}

/// Zapisuje pełny mecz: scala go z istniejącym rekordem (szkieletem) albo tworzy nowy.
/// `queue_name` uzupełnia nazwę trybu, gdy mecz nie ma jej z sesji.
pub fn save_full_match(
    db: &Db,
    game_id: i64,
    full: &FullMatch,
    account_puuid: &str,
    queue_name: &str,
) -> AppResult<Saved> {
    // Odpowiedź bez listy uczestników (mecz jeszcze niedostępny albo uszkodzona) nie może
    // zastąpić szkieletu ani usunąć meczu z notatkami — wywołujący traktuje ją jako brak danych.
    if full.participants.is_empty() {
        return Err(AppError::core("core.error.matchEmpty"));
    }
    let conn = db.lock()?;
    let mut record = match get_match(&conn, game_id)? {
        Some(record) => record,
        None => MatchRecord {
            game_id,
            account_puuid: account_puuid.to_string(),
            created_at_ms: full.game_creation,
            duration_s: None,
            queue_id: full.queue_id,
            queue_name: queue_name.to_string(),
            map_id: full.map_id,
            owner_team: 0,
            owner_win: None,
            game_version: None,
            stats_fetched: false,
            players: Vec::new(),
        },
    };
    merge_full_match(&mut record, full)?;
    if record.queue_name.is_empty() {
        record.queue_name = queue_name.to_string();
    }
    if record.map_id == TFT_MAP_ID || !record.players.iter().any(|player| !player.is_owner) {
        delete_match(&conn, game_id)?;
        return Ok(Saved::Filtered);
    }
    let puuids: Vec<String> = record
        .players
        .iter()
        .map(|player| player.puuid.clone())
        .collect();
    let known = count_known(&conn, &puuids)?;
    upsert_full(&conn, &record)?;
    Ok(Saved::Match {
        new_players: (record.players.len() - known) as u32,
    })
}

fn win_from(text: &str) -> Option<bool> {
    match text {
        "Win" => Some(true),
        "Fail" => Some(false),
        _ => None,
    }
}

fn non_empty(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcu::raw::{
        GameflowGameData, Identity, IdentityPlayer, Participant, QueueInfo, Team, TeamPlayer,
    };
    use crate::model::MatchPlayerRecord;
    use serde_json::json;

    const ME: &str = "ja";

    fn member(puuid: &str, champion_id: i64) -> TeamPlayer {
        TeamPlayer {
            puuid: puuid.into(),
            summoner_id: 1,
            champion_id,
        }
    }

    fn session(
        map_id: i64,
        team_one: Vec<TeamPlayer>,
        team_two: Vec<TeamPlayer>,
    ) -> GameflowSession {
        GameflowSession {
            phase: "ChampSelect".into(),
            game_data: GameflowGameData {
                game_id: 500,
                game_mode: String::new(),
                queue: QueueInfo {
                    id: 450,
                    description: "ARAM".into(),
                    map_id,
                },
                team_one,
                team_two,
            },
        }
    }

    fn account(puuid: &str) -> CurrentSummoner {
        CurrentSummoner {
            puuid: puuid.into(),
            game_name: "Ja".into(),
            tag_line: "TAG".into(),
            summoner_id: 1,
        }
    }

    fn named(puuid: &str, name: &str) -> (String, Summoner) {
        (
            puuid.to_string(),
            Summoner {
                puuid: puuid.into(),
                game_name: name.into(),
                tag_line: "T".into(),
            },
        )
    }

    fn team(team_id: i64, win: &str) -> Team {
        Team {
            team_id,
            win: win.into(),
        }
    }

    fn player(
        participant_id: i64,
        puuid: &str,
        team_id: i64,
        stats: serde_json::Value,
    ) -> (Identity, Participant) {
        (
            Identity {
                participant_id,
                player: IdentityPlayer {
                    puuid: puuid.into(),
                    game_name: format!("Gracz{participant_id}"),
                    tag_line: "T".into(),
                },
            },
            Participant {
                participant_id,
                champion_id: 10 * participant_id,
                spell1_id: 4,
                spell2_id: 6,
                team_id,
                stats,
            },
        )
    }

    fn full_match(teams: Vec<Team>, players: &[(Identity, Participant)]) -> FullMatch {
        FullMatch {
            game_id: 500,
            participant_identities: players
                .iter()
                .map(|(identity, _)| identity.clone())
                .collect(),
            participants: players.iter().map(|(_, player)| player.clone()).collect(),
            teams,
            queue_id: 450,
            map_id: 11,
            game_duration: 1200,
            game_creation: 1_700_000_000_000,
            game_version: "16.24.1".into(),
        }
    }

    fn skeleton() -> MatchRecord {
        skeleton_from_session(
            &session(11, vec![member(ME, 1)], vec![member("a", 2)]),
            &account(ME),
            &HashMap::new(),
        )
        .expect("szkielet")
    }

    #[test]
    fn a_full_match_without_participants_changes_nothing() {
        let db = crate::db::open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let record = skeleton();
        crate::db::matches::upsert_skeleton(&conn, &record).unwrap();
        let players_before = get_match(&conn, record.game_id)
            .unwrap()
            .unwrap()
            .players
            .len();

        // Odpowiedź klienta bez listy uczestników: ani zapis, ani usunięcie szkieletu.
        let empty = full_match(vec![], &[]);

        assert!(save_full_match(&db, record.game_id, &empty, ME, "").is_err());
        let after = get_match(&conn, record.game_id)
            .unwrap()
            .expect("szkielet zostaje");
        assert_eq!(after.players.len(), players_before);
        assert!(!after.stats_fetched);
    }

    #[test]
    fn bots_without_puuid_are_excluded_and_do_not_collide() {
        let session = session(
            11,
            vec![member("", 0), member(ME, 1), member("", 0), member("a", 2)],
            vec![member("b", 3)],
        );
        let names = HashMap::from([named("a", "Ala"), named("b", "Bolek")]);

        let rec = skeleton_from_session(&session, &account(ME), &names).expect("szkielet");

        assert_eq!(rec.players.len(), 3);
        assert_eq!(
            rec.players
                .iter()
                .map(|p| p.puuid.as_str())
                .collect::<Vec<_>>(),
            [ME, "a", "b"]
        );
        assert_eq!(rec.players[1].game_name.as_deref(), Some("Ala"));
        // Własna nazwa pochodzi z konta, nie z mapy nazw.
        assert_eq!(rec.players[0].game_name.as_deref(), Some("Ja"));
        assert_eq!(
            (rec.owner_team, rec.game_id, rec.queue_name.as_str()),
            (100, 500, "ARAM")
        );
        assert!(rec.players.iter().all(|p| p.kills.is_none()));
        assert!(!rec.stats_fetched);
    }

    #[test]
    fn game_with_owner_and_only_bots_is_not_recorded() {
        let session = session(
            11,
            vec![member(ME, 1), member("", 0)],
            vec![member("", 0), member("", 0)],
        );

        assert!(!is_recorded_game(&session));
        assert!(skeleton_from_session(&session, &account(ME), &HashMap::new()).is_none());
    }

    #[test]
    fn tft_session_is_not_recorded() {
        let session = session(
            TFT_MAP_ID,
            vec![member(ME, 1), member("a", 2)],
            vec![member("b", 3)],
        );

        assert!(!is_recorded_game(&session));
        assert!(skeleton_from_session(&session, &account(ME), &HashMap::new()).is_none());
    }

    #[test]
    fn session_without_player_list_waits_for_the_full_match() {
        let session = session(11, vec![], vec![]);

        assert!(is_recorded_game(&session));
        let rec = skeleton_from_session(&session, &account(ME), &HashMap::new()).expect("szkielet");
        assert_eq!(rec.players.len(), 1);
        assert!(rec.players[0].is_owner);
    }

    /// Puuidy sojuszników użytkownika w zapisanym meczu (włącznie z użytkownikiem).
    fn allies_of(rec: &MatchRecord) -> Vec<&str> {
        rec.players
            .iter()
            .filter(|player| rec.is_ally(player))
            .map(|player| player.puuid.as_str())
            .collect()
    }

    #[test]
    fn arena_session_keeps_the_owner_alone_among_allies() {
        // Arena (tryb gry „CHERRY”, kolejka 1700): klient wkłada wszystkich graczy do jednej listy
        // i nie podaje drużyn. Dopóki partner z pary nie jest znany, sojusznikiem jest tylko
        // użytkownik — nikt nie trafia do „Sojusznicy” przez sam fakt tej samej listy.
        let mut arena = session(
            11,
            vec![
                member(ME, 1),
                member("a", 2),
                member("b", 3),
                member("c", 4),
            ],
            Vec::new(),
        );
        arena.game_data.game_mode = "CHERRY".into();
        arena.game_data.queue.id = 1700;
        arena.game_data.queue.description = "Arena".into();

        let rec = skeleton_from_session(&arena, &account(ME), &HashMap::new()).expect("szkielet");

        assert_eq!(rec.players.len(), 4);
        assert_eq!(allies_of(&rec), [ME]);

        // Ten sam skład poza Areną: listy klienta rozstrzygają jak dotąd.
        let normal = session(
            11,
            vec![
                member(ME, 1),
                member("a", 2),
                member("b", 3),
                member("c", 4),
            ],
            Vec::new(),
        );
        let rec = skeleton_from_session(&normal, &account(ME), &HashMap::new()).expect("szkielet");
        assert_eq!(allies_of(&rec), [ME, "a", "b", "c"]);
    }

    #[test]
    fn arena_queues_are_recognised_by_queue_id_alone() {
        // Zapisany mecz nie ma już sesji z trybem gry — Arena to wtedy kolejka 1700 albo 1710
        // (wspólny helper także dla widoku „Teraz”, bez powtarzania numerów kolejek).
        assert!(is_arena_queue(1700) && is_arena_queue(1710));
        assert!(!is_arena_queue(450) && !is_arena_queue(0));
        let mut arena = session(11, vec![member(ME, 1)], vec![]);
        arena.game_data.queue.id = 1710;
        arena.game_data.game_mode.clear();
        assert!(is_arena(&arena));
    }

    #[test]
    fn arena_allies_come_from_the_subteam_of_the_full_match() {
        // Jak klient naprawdę opisuje Arenę (próbka z 2026-05, 16 graczy): `teamId` to tylko 100
        // albo 200 — po połowie graczy lobby — a drużynę gracza daje `stats.playerSubteamId`;
        // `teams` ma drużynę 100 jako wygraną i drużynę 0 jako przegraną.
        let roster = [
            (ME, 100, 2),
            ("partner", 100, 2),
            ("w1", 100, 1),
            ("w2", 100, 1),
            ("w3", 100, 3),
            ("w4", 100, 3),
            ("w5", 100, 4),
            ("w6", 100, 4),
            ("l1", 200, 5),
            ("l2", 200, 5),
            ("l3", 200, 6),
            ("l4", 200, 6),
            ("l5", 200, 7),
            ("l6", 200, 7),
            ("l7", 200, 8),
            ("l8", 200, 8),
        ];
        let players: Vec<(Identity, Participant)> = roster
            .iter()
            .enumerate()
            .map(|(index, (puuid, team_id, subteam))| {
                let stats = json!({"playerSubteamId": subteam, "win": *team_id == 100});
                player(index as i64 + 1, puuid, *team_id, stats)
            })
            .collect();
        let full = full_match(vec![team(100, "Win"), team(0, "Fail")], &players);
        let mut rec = skeleton();
        rec.owner_team = 100;

        merge_full_match(&mut rec, &full).expect("scalenie");

        assert_eq!(rec.players.len(), 16);
        // Sojusznikiem jest tylko partner z pary, nie siedmiu graczy z tej samej połowy lobby.
        assert_eq!(
            rec.players
                .iter()
                .filter(|player| rec.is_ally(player))
                .map(|player| player.puuid.as_str())
                .collect::<Vec<_>>(),
            [ME, "partner"]
        );
        assert_eq!(rec.owner_team, 2);
        // Wynik użytkownika: z jego własnych statystyk, bo drużyny „2” nie ma na liście drużyn.
        assert_eq!(rec.owner_win, Some(true));
    }

    #[test]
    fn owner_team_comes_from_owner_participant_and_relation_from_team_equality() {
        // Arena: cztery drużyny po dwóch graczy; właściciel gra w drużynie 300.
        let players = [
            player(1, "a", 100, json!({})),
            player(2, "b", 100, json!({})),
            player(3, ME, 300, json!({})),
            player(4, "c", 300, json!({})),
            player(5, "d", 400, json!({})),
            player(6, "", 400, json!({})),
        ];
        let full = full_match(
            vec![
                team(100, "Fail"),
                team(200, "Win"),
                team(300, "Fail"),
                team(400, "Fail"),
            ],
            &players,
        );
        let mut rec = skeleton();
        rec.owner_team = 100;

        merge_full_match(&mut rec, &full).expect("scalenie");

        assert_eq!(rec.owner_team, 300);
        assert_eq!(rec.players.len(), 5);
        assert_eq!(
            rec.players
                .iter()
                .filter(|player| rec.is_ally(player))
                .map(|player| player.puuid.as_str())
                .collect::<Vec<_>>(),
            [ME, "c"]
        );
        assert!(
            rec.players
                .iter()
                .all(|player| player.is_owner == (player.puuid == ME))
        );
    }

    #[test]
    fn win_comes_from_teams_entry_for_owner_team() {
        let players = [
            player(1, ME, 200, json!({ "win": true })),
            player(2, "a", 100, json!({ "win": false })),
        ];
        let full = full_match(vec![team(100, "Win"), team(200, "Fail")], &players);
        let mut rec = skeleton();

        merge_full_match(&mut rec, &full).expect("scalenie");

        assert_eq!(rec.owner_win, Some(false));
        assert_eq!(rec.owner_team, 200);
        assert_eq!(
            rec.players
                .iter()
                .map(|player| player.win)
                .collect::<Vec<_>>(),
            [Some(false), Some(true)]
        );
    }

    #[test]
    fn merge_fills_stats_and_keeps_skeleton_fields() {
        let stats = json!({
            "kills": 7, "deaths": 2, "assists": 9, "win": true, "item0": 3158, "item6": 3363,
            "perk0": 8112, "perk1": 8126, "perk2": 8139, "perk3": 8105, "perk4": 8299, "perk5": 8304,
            "perkPrimaryStyle": 8100, "perkSubStyle": 8300, "champLevel": 14
        });
        let players = [
            player(1, ME, 100, stats),
            player(2, "a", 200, json!({ "kills": 0 })),
        ];
        let mut full = full_match(vec![team(100, "Win"), team(200, "Fail")], &players);
        full.queue_id = 0;
        full.game_version = String::new();
        let mut rec = MatchRecord {
            queue_name: "ARAM: Chaos".into(),
            created_at_ms: 42,
            ..skeleton()
        };

        merge_full_match(&mut rec, &full).expect("scalenie");

        let me = &rec.players[0];
        assert_eq!(
            (me.kills, me.deaths, me.assists),
            (Some(7), Some(2), Some(9))
        );
        assert_eq!(me.perks, Some([8112, 8126, 8139, 8105, 8299, 8304]));
        assert_eq!(
            (me.perk_primary_style, me.perk_sub_style),
            (Some(8100), Some(8300))
        );
        assert_eq!(
            (me.spell1_id, me.spell2_id, me.champion_id),
            (Some(4), Some(6), 10)
        );
        assert!(
            me.stats_json
                .as_deref()
                .unwrap()
                .contains("\"champLevel\":14")
        );
        assert_eq!(me.game_name.as_deref(), Some("Gracz1"));
        assert_eq!(
            (rec.stats_fetched, rec.duration_s, rec.created_at_ms),
            (true, Some(1200), 1_700_000_000_000)
        );
        assert_eq!(
            (
                rec.queue_name.as_str(),
                rec.queue_id,
                rec.game_version.as_deref()
            ),
            ("ARAM: Chaos", 450, None)
        );
        assert_eq!(rec.account_puuid, ME);
    }

    #[test]
    fn saving_a_full_match_counts_new_players_and_rejects_a_match_without_people() {
        let db = crate::db::open_in_memory().unwrap();
        let players = [
            player(1, ME, 100, json!({})),
            player(2, "a", 200, json!({})),
        ];
        let full = full_match(vec![team(100, "Win"), team(200, "Fail")], &players);

        assert_eq!(
            save_full_match(&db, 500, &full, ME, "").unwrap(),
            Saved::Match { new_players: 2 }
        );
        // Drugi zapis tego meczu: obaj gracze już są w bazie.
        assert_eq!(
            save_full_match(&db, 500, &full, ME, "").unwrap(),
            Saved::Match { new_players: 0 }
        );

        // Samotny mecz z botami nie ma innego człowieka — nie zostaje w bazie.
        let mut alone = full_match(vec![team(100, "Win")], &[player(1, ME, 100, json!({}))]);
        alone.game_id = 501;
        assert_eq!(
            save_full_match(&db, 501, &alone, ME, "").unwrap(),
            Saved::Filtered
        );
        assert!(!crate::db::matches::has_match(&db.lock().unwrap(), 501).unwrap());
    }

    #[test]
    fn full_match_without_stats_fields_maps_to_none_not_error() {
        let players = [
            player(1, ME, 100, json!({})),
            player(2, "a", 200, serde_json::Value::Null),
        ];
        let full = full_match(vec![team(100, "Win"), team(200, "Fail")], &players);
        let mut rec = skeleton();

        merge_full_match(&mut rec, &full).expect("scalenie");

        let other = &rec.players[1];
        assert_eq!(
            (
                other.kills,
                other.deaths,
                other.assists,
                other.perks,
                other.perk_primary_style
            ),
            (None, None, None, None, None)
        );
        assert_eq!(other.win, Some(false));
        assert_eq!(rec.owner_win, Some(true));
    }

    #[test]
    fn merge_rejects_match_of_another_game() {
        let mut full = full_match(vec![], &[]);
        full.game_id = 999;
        let mut rec = skeleton();

        assert!(merge_full_match(&mut rec, &full).is_err());
    }

    #[test]
    fn skeleton_players_carry_no_stats() {
        let rec = skeleton();

        assert!(
            rec.players
                .iter()
                .all(|player: &MatchPlayerRecord| player.kills.is_none() && player.win.is_none())
        );
    }
}
