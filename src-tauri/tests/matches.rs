//! Mapowanie odpowiedzi klienta League na prawdziwych, anonimizowanych próbkach.

use std::collections::HashMap;
use std::path::Path;

use dejavu_queue_lib::lcu::raw::{CurrentSummoner, FullMatch, GameflowSession};
use dejavu_queue_lib::matches::{merge_full_match, skeleton_from_session};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name),
    )
    .expect(name)
}

#[test]
fn real_full_match_merges_into_the_skeleton() {
    let session: GameflowSession = serde_json::from_slice(&fixture("session.json")).unwrap();
    let me: CurrentSummoner = serde_json::from_slice(&fixture("current-summoner.json")).unwrap();
    let full: FullMatch = serde_json::from_slice(&fixture("full-match.json")).unwrap();
    let me_id = me.puuid.clone();

    let mut rec = skeleton_from_session(&session, &me, &HashMap::new()).expect("szkielet");
    assert_eq!(rec.players.len(), 10);
    assert_eq!(rec.owner_team, 100);
    assert_eq!(rec.queue_name, "ARAM: Chaos");

    merge_full_match(&mut rec, &full).expect("scalenie");

    let me_row = full
        .participants
        .iter()
        .find(|participant| {
            full.participant_identities.iter().any(|identity| {
                identity.participant_id == participant.participant_id
                    && identity.player.puuid == me_id
            })
        })
        .expect("właściciel w pełnym meczu");
    assert_eq!(rec.owner_team, me_row.team_id);
    assert_eq!(rec.owner_win, Some(false));
    assert_eq!(
        (rec.queue_id, rec.map_id, rec.duration_s),
        (2400, 12, Some(1188))
    );
    assert_eq!(rec.game_version.as_deref(), Some("16.24.846.9498"));
    assert_eq!(rec.created_at_ms, 1_797_885_469_907);

    assert_eq!(rec.players.len(), 10);
    assert!(rec.players.iter().all(|player| player.game_name.is_some()));
    let mine = rec
        .players
        .iter()
        .find(|player| player.is_owner)
        .expect("mój występ");
    assert_eq!(mine.champion_id, 120);
    assert_eq!(
        rec.players
            .iter()
            .filter(|player| rec.is_ally(player))
            .count(),
        5
    );

    let first = &rec.players[0];
    assert_eq!(
        (first.kills, first.deaths, first.assists),
        (Some(17), Some(9), Some(24))
    );
    assert_eq!(
        (first.champion_id, first.spell1_id, first.spell2_id),
        (555, Some(4), Some(32))
    );
    // ARAM: Chaos nie ma perków — zera, nie błąd.
    assert_eq!(first.perks, Some([0; 6]));
    let items: Vec<i64> = (0..7)
        .map(|slot| {
            serde_json::from_str::<serde_json::Value>(first.stats_json.as_deref().unwrap()).unwrap()
                [format!("item{slot}")]
            .as_i64()
            .unwrap()
        })
        .collect();
    assert_eq!(items, [6676, 6698, 3156, 3111, 6694, 126697, 220013]);
}
