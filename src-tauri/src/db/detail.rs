//! Szczegóły jednego gracza z jednego meczu — do rozwiniętego meczu w „Historia”.

use rusqlite::Connection;
use serde_json::Value;

use crate::db::matches::get_match;
use crate::error::AppResult;
use crate::model::MatchPlayerDetail;
use crate::model::MatchPlayerRecord;

/// Wszystko, co zapisaliśmy o występie gracza w meczu: wyposażenie, zaklęcia, runy i statystyki.
/// `None` dla nieznanego meczu, meczu bez statystyk albo gracza, który w nim nie grał (np. bota).
pub fn match_player_detail(
    conn: &Connection,
    game_id: i64,
    puuid: &str,
) -> AppResult<Option<MatchPlayerDetail>> {
    let Some(record) = get_match(conn, game_id)? else {
        return Ok(None);
    };
    if !record.stats_fetched {
        return Ok(None);
    }
    let Some(player) = record.players.iter().find(|player| player.puuid == puuid) else {
        return Ok(None);
    };

    let stats = stats_of(player);
    let items = (0..7)
        .map(|slot| {
            stats
                .as_ref()
                .and_then(|stats| stats[format!("item{slot}")].as_i64())
                .filter(|item| *item != 0)
        })
        .collect();
    // Tryb bez run zapisuje same zera — wtedy run nie ma.
    let perks = player
        .perks
        .filter(|perks| perks.iter().any(|perk| *perk != 0));
    let team: Vec<&MatchPlayerRecord> = record
        .players
        .iter()
        .filter(|other| other.team == player.team)
        .collect();
    let team_kills = team.iter().filter_map(|player| player.kills).sum();
    let team_gold = team
        .iter()
        .filter_map(|player| stats_of(player).and_then(|stats| stats["goldEarned"].as_i64()))
        .sum();
    let parsed = stats
        .as_ref()
        .and_then(|stats| serde_json::from_value::<crate::model::PlayerStats>(stats.clone()).ok())
        .unwrap_or_default();
    let spell = |id: Option<i64>| id.filter(|id| *id != 0);

    Ok(Some(MatchPlayerDetail {
        items,
        spells: [spell(player.spell1_id), spell(player.spell2_id)],
        perk_primary_style: if perks.is_some() {
            player.perk_primary_style
        } else {
            None
        },
        perk_sub_style: if perks.is_some() {
            player.perk_sub_style
        } else {
            None
        },
        perks,
        stats: parsed,
        team_kills,
        team_gold,
        duration_s: record.duration_s,
    }))
}

/// Występy graczy zapisanego meczu (bez botów).
pub fn match_player_details(conn: &Connection, game_id: i64) -> AppResult<Vec<MatchPlayerRecord>> {
    Ok(get_match(conn, game_id)?
        .map(|record| record.players)
        .unwrap_or_default())
}

fn stats_of(player: &MatchPlayerRecord) -> Option<Value> {
    player
        .stats_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Value>(json).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::upsert_full;
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, record, spec};

    /// Mecze z pełnymi statystykami: gracz ma przedmioty, zaklęcia, runy i liczby.
    fn full_match() -> crate::db::Db {
        let db = open_in_memory().unwrap();
        let mut rec = record(
            7,
            1000,
            Some(true),
            &[
                spec(OWNER, 100, true, 22),
                spec("p1", 100, false, 64),
                spec("p2", 100, false, 103),
                spec("e1", 200, false, 157),
                spec("e2", 200, false, 238),
            ],
        );
        for (index, player) in rec.players.iter_mut().enumerate() {
            let team = if player.team == 100 { 100 } else { 200 };
            player.kills = Some((14 + index) as i32);
            player.spell1_id = Some(4);
            player.spell2_id = Some(12);
            player.perks = Some(if team == 100 {
                [8112, 8126, 8139, 8105, 8299, 8304]
            } else {
                [0; 6]
            });
            player.perk_primary_style = Some(if team == 100 { 8100 } else { 0 });
            player.perk_sub_style = Some(if team == 100 { 8300 } else { 0 });
            player.stats_json = Some(
                serde_json::json!({
                    "kills": 14 + index, "deaths": 5, "assists": 9,
                    "item0": 3006, "item1": 3031, "item2": 3072, "item3": 3094,
                    "item4": 6676, "item5": 3046, "item6": 3363,
                    "goldEarned": 15333 + index * 1000,
                    "totalDamageDealtToChampions": 32366,
                    "magicDamageDealtToChampions": 2000,
                    "physicalDamageDealtToChampions": 26000,
                    "trueDamageDealtToChampions": 4366,
                    "totalDamageTaken": 20000,
                    "damageSelfMitigated": 17552,
                    "totalHeal": 4000,
                    "timeCCingOthers": 12,
                    "totalMinionsKilled": 12,
                    "visionScore": 17,
                    "wardsPlaced": 0,
                    "wardsKilled": 3,
                    "turretKills": 2,
                    "inhibitorKills": 1,
                    "doubleKills": 2,
                    "tripleKills": 1,
                    "quadraKills": 0,
                    "pentaKills": 0,
                    "largestKillingSpree": 5,
                    "longestTimeSpentLiving": 193,
                    "champLevel": 17,
                    "firstBloodKill": true,
                    "firstTowerKill": false
                })
                .to_string(),
            );
        }
        upsert_full(&db.lock().unwrap(), &rec).unwrap();
        db
    }

    #[test]
    fn detail_maps_items_spells_and_damage_fields_from_stats_json() {
        let db = full_match();
        let conn = db.lock().unwrap();

        let detail = match_player_detail(&conn, 7, "p1")
            .unwrap()
            .expect("szczegóły");

        assert_eq!(
            detail.items,
            vec![
                Some(3006),
                Some(3031),
                Some(3072),
                Some(3094),
                Some(6676),
                Some(3046),
                Some(3363)
            ]
        );
        assert_eq!(detail.spells, [Some(4), Some(12)]);
        assert_eq!(detail.perks, Some([8112, 8126, 8139, 8105, 8299, 8304]));
        assert_eq!(
            (detail.perk_primary_style, detail.perk_sub_style),
            (Some(8100), Some(8300))
        );
        let stats = &detail.stats;
        assert_eq!(
            (stats.kills, stats.deaths, stats.assists, stats.champ_level),
            (15, 5, 9, 17)
        );
        assert_eq!(stats.gold_earned, 16333);
        assert_eq!(stats.total_damage_dealt_to_champions, 32366);
        assert_eq!(stats.magic_damage_dealt_to_champions, 2000);
        assert_eq!(stats.physical_damage_dealt_to_champions, 26000);
        assert_eq!(stats.true_damage_dealt_to_champions, 4366);
        assert_eq!(stats.total_damage_taken, 20000);
        assert_eq!(stats.damage_self_mitigated, 17552);
        assert_eq!(stats.total_heal, 4000);
        assert_eq!(stats.time_ccing_others, 12);
        assert_eq!(stats.total_minions_killed, 12);
        assert_eq!(stats.vision_score, 17);
        assert_eq!((stats.wards_placed, stats.wards_killed), (0, 3));
        assert_eq!((stats.turret_kills, stats.inhibitor_kills), (2, 1));
        assert_eq!(
            (stats.double_kills, stats.triple_kills, stats.penta_kills),
            (2, 1, 0)
        );
        assert_eq!(stats.largest_killing_spree, 5);
        assert_eq!(stats.longest_time_spent_living, 193);
        assert_eq!(
            (stats.first_blood_kill, stats.first_tower_kill),
            (Some(true), Some(false))
        );
        assert_eq!(detail.duration_s, Some(1500));
    }

    #[test]
    fn detail_excludes_bots_and_computes_team_totals_for_players_team() {
        let db = full_match();
        let conn = db.lock().unwrap();

        // Drużyna właściciela: 14 + 15 + 16 zabójstw, suma złota trzech graczy.
        let mine = match_player_detail(&conn, 7, "p1").unwrap().unwrap();
        assert_eq!(mine.team_kills, 45);
        assert_eq!(mine.team_gold, 15333 + 16333 + 17333);
        // Przeciwnik: drużyna 200 ma dwóch graczy i runy zerowe (tryb bez run).
        let enemy = match_player_detail(&conn, 7, "e1").unwrap().unwrap();
        assert_eq!(enemy.team_kills, 17 + 18);
        assert_eq!(enemy.team_gold, 18333 + 19333);
        assert_eq!(enemy.perks, None);
        assert_eq!(
            (enemy.perk_primary_style, enemy.perk_sub_style),
            (None, None)
        );

        // Boty nie są w bazie, więc nie ma ich ani na liście, ani w sumach.
        let players = match_player_details(&conn, 7).unwrap();
        assert_eq!(players.len(), 5);
        assert!(players.iter().all(|player| !player.puuid.is_empty()));
        assert!(match_player_detail(&conn, 7, "bot").unwrap().is_none());
    }

    #[test]
    fn detail_of_skeleton_match_is_none() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(
            &conn,
            &record(1, 1000, Some(true), &[spec(OWNER, 100, true, 1)]),
        )
        .unwrap();
        let skeleton = record(
            2,
            2000,
            None,
            &[spec(OWNER, 100, true, 0), spec("p1", 100, false, 0)],
        );
        crate::db::matches::upsert_skeleton(&conn, &skeleton).unwrap();

        assert!(match_player_detail(&conn, 2, "p1").unwrap().is_none());
        assert!(match_player_detail(&conn, 999, "p1").unwrap().is_none());
        assert_eq!(match_player_details(&conn, 2).unwrap().len(), 2);
    }

    #[test]
    fn empty_item_slots_and_missing_flags_are_none() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut rec = record(
            3,
            1000,
            Some(false),
            &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)],
        );
        rec.players[1].stats_json = Some(
            serde_json::json!({ "item0": 0, "item1": 1001, "item3": 2055, "kills": 0 }).to_string(),
        );
        rec.players[1].spell1_id = Some(0);
        rec.players[1].spell2_id = Some(14);
        upsert_full(&conn, &rec).unwrap();

        let detail = match_player_detail(&conn, 3, "p1").unwrap().unwrap();

        assert_eq!(
            detail.items,
            vec![None, Some(1001), None, Some(2055), None, None, None]
        );
        assert_eq!(detail.spells, [None, Some(14)]);
        assert_eq!(
            (detail.stats.first_blood_kill, detail.stats.first_tower_kill),
            (None, None)
        );
        assert_eq!(detail.stats.gold_earned, 0);
        let _ = get_match(&conn, 3).unwrap();
        let _: Option<Value> = None;
    }
}
