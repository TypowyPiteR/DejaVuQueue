//! Dźwięk „pikacz” o znanym graczu: reguły (fazy, strony, lobby, raz na gracza, jeden zbiorczy
//! sygnał) i odtwarzanie osadzonego pliku WAV przez `PlaySoundW`.

use std::collections::HashSet;

use rusqlite::Connection;

use crate::error::AppResult;
use crate::flow::state::{
    PHASE_CHAMP_SELECT, PHASE_GAME_START, PHASE_IN_PROGRESS, PHASE_RECONNECT,
};
use crate::model::{LobbyView, MatchPlayerRecord, MatchRecord};

const PIKACZ_WAV: &[u8] = include_bytes!("../../assets/pikacz.wav");

/// Odtwarzacz pikacza; produkcja podaje [`WindowsSound`], testy domyślnie [`SilentSound`].
pub trait SoundPlayer: Send + Sync {
    fn play(&self);
}

/// Cisza — domyślny odtwarzacz supervisora w testach.
pub struct SilentSound;

impl SoundPlayer for SilentSound {
    fn play(&self) {}
}

/// Odtwarza osadzony pikacz przez `PlaySoundW` (asynchronicznie, z pamięci).
pub struct WindowsSound;

impl SoundPlayer for WindowsSound {
    fn play(&self) {
        // SAFETY: PIKACZ_WAV ma czas życia 'static, a PlaySoundW z SND_MEMORY czyta WAV z pamięci.
        unsafe {
            let _ = windows::Win32::Media::Audio::PlaySoundW(
                windows::core::PCWSTR::from_raw(PIKACZ_WAV.as_ptr().cast::<u16>()),
                None,
                windows::Win32::Media::Audio::SND_FLAGS(
                    windows::Win32::Media::Audio::SND_ASYNC.0
                        | windows::Win32::Media::Audio::SND_MEMORY.0
                        | windows::Win32::Media::Audio::SND_NODEFAULT.0,
                ),
            );
        }
    }
}

/// Osoba z bieżącego lobby — nigdy nie wywołuje pikacza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartyMember {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
}

impl PartyMember {
    /// Skład lobby bez użytkownika (`is_me`).
    pub fn from_lobby(view: &LobbyView) -> Vec<PartyMember> {
        view.members
            .iter()
            .filter(|member| !member.is_me)
            .map(|member| PartyMember {
                puuid: member.history.puuid.clone(),
                game_name: member.history.game_name.clone(),
                tag_line: member.history.tag_line.clone(),
            })
            .collect()
    }
}

/// Pamięć ogłoszonych i sprawdzonych graczy na bieżący mecz oraz reguły pikania.
#[derive(Default)]
pub struct SoundTracker {
    game: Option<i64>,
    party: Vec<PartyMember>,
    announced: HashSet<String>,
    /// Gracze z pełną nazwą uznani za nieznanych w tym meczu — bez powtarzania zapytań do bazy
    /// przy każdym odświeżeniu wyboru; czyszczone, gdy baza zyska mecze (uzupełnianie braków).
    unknown: HashSet<String>,
}

impl SoundTracker {
    /// Zaczyna pamięć dla meczu; ten sam `game_id` zachowuje ogłoszonych, nowy czyści.
    /// W tym samym meczu nowszy niepusty skład lobby zastępuje poprzedni (nazwy osób z lobby
    /// mogą dojść już w wyborze bohaterów — pytania w tle [W-5]); pusty skład nie kasuje
    /// zapamiętanej partii (np. po zniknięciu klienta).
    pub fn begin_game(&mut self, game_id: i64, party: &[PartyMember]) {
        if self.game == Some(game_id) {
            if !party.is_empty() {
                self.party = party.to_vec();
            }
            return;
        }
        self.game = Some(game_id);
        self.party = party.to_vec();
        self.announced.clear();
        self.unknown.clear();
    }

    /// Czyści pamięć bieżącego meczu i skład lobby.
    pub fn reset(&mut self) {
        self.game = None;
        self.party.clear();
        self.announced.clear();
        self.unknown.clear();
    }

    /// Baza zyskała mecze (uzupełnianie braków, pełny zapis) — gracze wcześniej uznani za
    /// nieznanych mogą być teraz znani, więc następne sprawdzenie pyta o nich ponownie.
    pub fn invalidate_unknown(&mut self) {
        self.unknown.clear();
    }

    /// Jeden zbiorczy `true`, gdy w bieżącej fazie pojawił się nowy znany gracz spoza lobby.
    pub fn observe(
        &mut self,
        conn: &Connection,
        record: &MatchRecord,
        phase: &str,
    ) -> AppResult<bool> {
        if self.game != Some(record.game_id) {
            return Ok(false);
        }
        let want_allies = match phase {
            PHASE_CHAMP_SELECT => true,
            PHASE_GAME_START | PHASE_IN_PROGRESS | PHASE_RECONNECT => false,
            _ => return Ok(false),
        };
        // Syntetyczny (ujemny) identyfikator należy tylko do wyboru ARAM; w fazach gry wrogów
        // sprawdza prawdziwa sesja meczu. Bez tego spóźnione NamesLoaded/BackfillDone w oknie
        // między fazą gry a sesją mogłyby zapikać z syntetycznego rekordu, a po zmianie na
        // dodatni identyfikator ten sam wróg zapikałby drugi raz.
        if record.game_id < 0 && phase != PHASE_CHAMP_SELECT {
            return Ok(false);
        }
        let mut found = false;
        for player in &record.players {
            if player.is_owner || record.is_ally(player) != want_allies {
                continue;
            }
            if self.is_party(player) {
                continue;
            }
            let keys = player_keys(player);
            if keys
                .iter()
                .any(|key| self.announced.contains(key) || self.unknown.contains(key))
            {
                continue;
            }
            if is_known(conn, record, player)? {
                self.announced.extend(keys);
                found = true;
            } else if normalized_riot_id(player.game_name.as_deref(), player.tag_line.as_deref())
                .is_some()
            {
                // Brak nazwy nie jest trwałym „nieznany” — nazwa może jeszcze dojść w tle [W-5].
                self.unknown.extend(keys);
            }
        }
        Ok(found)
    }

    /// Czy gracz jest w składzie bieżącego lobby — po `puuid` albo znormalizowanym Riot ID.
    fn is_party(&self, player: &MatchPlayerRecord) -> bool {
        let player_riot_id =
            normalized_riot_id(player.game_name.as_deref(), player.tag_line.as_deref());
        self.party.iter().any(|member| {
            (!player.puuid.is_empty() && member.puuid == player.puuid)
                || match (
                    &player_riot_id,
                    normalized_riot_id(Some(&member.game_name), Some(&member.tag_line)),
                ) {
                    (Some(player_id), Some(member_id)) => *player_id == member_id,
                    _ => false,
                }
        })
    }
}

/// Klucze tożsamości gracza w pamięci ogłoszonych: `p:<puuid>` i `n:<znormalizowany Riot ID>`.
fn player_keys(player: &MatchPlayerRecord) -> Vec<String> {
    let mut keys = Vec::new();
    if !player.puuid.is_empty() {
        keys.push(format!("p:{}", player.puuid));
    }
    if let Some((game_name, tag_line)) =
        normalized_riot_id(player.game_name.as_deref(), player.tag_line.as_deref())
    {
        keys.push(format!("n:{game_name}#{tag_line}"));
    }
    keys
}

/// Riot ID po przycięciu białej spacji; puste = brak nazwy.
fn trimmed_riot_id<'a>(
    game_name: Option<&'a str>,
    tag_line: Option<&'a str>,
) -> Option<(&'a str, &'a str)> {
    let game_name = game_name?.trim();
    let tag_line = tag_line?.trim();
    (!game_name.is_empty() && !tag_line.is_empty()).then_some((game_name, tag_line))
}

/// Riot ID do porównań w Rust: `trim().to_lowercase()` (Unicode) dla nazwy i tagu.
fn normalized_riot_id(game_name: Option<&str>, tag_line: Option<&str>) -> Option<(String, String)> {
    trimmed_riot_id(game_name, tag_line)
        .map(|(game_name, tag_line)| (game_name.to_lowercase(), tag_line.to_lowercase()))
}

/// Czy bieżące konto ma z graczem wspólny zapisany mecz poza bieżącym (także szkielet) —
/// najpierw po `puuid`, potem po Riot ID (ARAM z zaciemnionymi `puuid`).
fn is_known(
    conn: &Connection,
    record: &MatchRecord,
    player: &MatchPlayerRecord,
) -> AppResult<bool> {
    if !player.puuid.is_empty()
        && known_by_puuid(conn, &record.account_puuid, &player.puuid, record.game_id)?
    {
        return Ok(true);
    }
    // SQL `COLLATE NOCASE` składa tylko ASCII, więc do bazy idą oryginalne (trimowane) nazwy —
    // łapie ASCII i identyczne znaki Unicode; inny przypadek Unicode rozstrzyga fallback w Rust.
    if let Some((game_name, tag_line)) =
        trimmed_riot_id(player.game_name.as_deref(), player.tag_line.as_deref())
        && known_by_name(
            conn,
            game_name,
            tag_line,
            &record.account_puuid,
            record.game_id,
        )?
    {
        return Ok(true);
    }
    Ok(false)
}

fn known_by_puuid(
    conn: &Connection,
    account_puuid: &str,
    puuid: &str,
    current_game_id: i64,
) -> AppResult<bool> {
    let exists: bool = conn.query_row(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM match_player mp
            JOIN "match" m ON m.game_id = mp.game_id
            WHERE m.account_puuid = ?1
              AND mp.puuid = ?2
              AND m.game_id != ?3
        )
        "#,
        rusqlite::params![account_puuid, puuid, current_game_id],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn known_by_name(
    conn: &Connection,
    game_name: &str,
    tag_line: &str,
    account_puuid: &str,
    current_game_id: i64,
) -> AppResult<bool> {
    let exists: bool = conn.query_row(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM player p
            JOIN match_player mp ON mp.puuid = p.puuid
            JOIN "match" m ON m.game_id = mp.game_id
            WHERE p.game_name = ?1 COLLATE NOCASE
              AND p.tag_line = ?2 COLLATE NOCASE
              AND m.account_puuid = ?3
              AND m.game_id != ?4
              AND p.puuid != ?3
        )
        "#,
        rusqlite::params![game_name, tag_line, account_puuid, current_game_id],
        |row| row.get(0),
    )?;
    if exists {
        return Ok(true);
    }
    if !game_name.is_ascii() || !tag_line.is_ascii() {
        return known_by_name_unicode(conn, game_name, tag_line, account_puuid, current_game_id);
    }
    Ok(false)
}

/// Fallback dla nazw spoza ASCII: `trim().to_lowercase()` po obu stronach (Unicode).
fn known_by_name_unicode(
    conn: &Connection,
    game_name: &str,
    tag_line: &str,
    account_puuid: &str,
    current_game_id: i64,
) -> AppResult<bool> {
    let wanted_name = game_name.trim().to_lowercase();
    let wanted_tag = tag_line.trim().to_lowercase();
    let mut stmt = conn.prepare(
        r#"
        SELECT DISTINCT p.game_name, p.tag_line
        FROM player p
        JOIN match_player mp ON mp.puuid = p.puuid
        JOIN "match" m ON m.game_id = mp.game_id
        WHERE m.account_puuid = ?1
          AND m.game_id != ?2
          AND p.puuid != ?1
        "#,
    )?;
    let rows = stmt.query_map(rusqlite::params![account_puuid, current_game_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (stored_name, stored_tag) = row?;
        if stored_name.trim().to_lowercase() == wanted_name
            && stored_tag.trim().to_lowercase() == wanted_tag
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::matches::{upsert_full, upsert_skeleton};
    use crate::db::open_in_memory;
    use crate::db::testdata::{OWNER, record, spec};
    use crate::model::{LobbyPlayer, LobbyView, MatchPlayerRecord, MatchRecord, PlayerHistory};

    fn player(puuid: &str, team: i64, is_owner: bool) -> MatchPlayerRecord {
        named(puuid, team, is_owner, None, None)
    }

    fn named(
        puuid: &str,
        team: i64,
        is_owner: bool,
        game_name: Option<&str>,
        tag_line: Option<&str>,
    ) -> MatchPlayerRecord {
        MatchPlayerRecord {
            puuid: puuid.into(),
            game_name: game_name.map(str::to_string),
            tag_line: tag_line.map(str::to_string),
            team,
            is_owner,
            champion_id: 0,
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

    fn game(game_id: i64, players: Vec<MatchPlayerRecord>) -> MatchRecord {
        MatchRecord {
            game_id,
            account_puuid: OWNER.into(),
            created_at_ms: 1000,
            duration_s: Some(1500),
            queue_id: 450,
            queue_name: "ARAM".into(),
            map_id: 12,
            owner_team: 100,
            owner_win: Some(true),
            game_version: Some("16.24.1".into()),
            stats_fetched: true,
            players,
        }
    }

    fn party_member(puuid: &str, game_name: &str, tag_line: &str) -> PartyMember {
        PartyMember {
            puuid: puuid.into(),
            game_name: game_name.into(),
            tag_line: tag_line.into(),
        }
    }

    fn history(puuid: &str, game_name: &str, tag_line: &str) -> PlayerHistory {
        PlayerHistory {
            puuid: puuid.into(),
            game_name: game_name.into(),
            tag_line: tag_line.into(),
            summary: None,
            last_match: None,
            latest_note: None,
            recent_matches: Vec::new(),
        }
    }

    #[test]
    fn champ_select_beeps_once_for_a_known_ally_outside_the_lobby() {
        // DB: upsert_full(record(1, 1000, Some(true), &[spec(OWNER,100,true,1), spec("p1",100,false,2), spec("e1",200,false,3)]))
        // bieżący mecz: OWNER, p1 (znany sojusznik), nowy, e1 (znany wróg)
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(
            &conn,
            &record(
                1,
                1000,
                Some(true),
                &[
                    spec(OWNER, 100, true, 1),
                    spec("p1", 100, false, 2),
                    spec("e1", 200, false, 3),
                ],
            ),
        )
        .unwrap();

        let current = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("p1", 100, false, Some("Gracz-p1"), Some("EUNE")),
                named("nowy", 100, false, None, None),
                named("e1", 200, false, Some("Gracz-e1"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        assert!(t.observe(&conn, &current, "ChampSelect").unwrap());
        assert!(
            !t.observe(&conn, &current, "ChampSelect").unwrap(),
            "ten sam gracz nie pika drugi raz"
        );
        // sam znany wróg w wyborze: cisza
        let enemy_only = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("e1", 200, false, Some("Gracz-e1"), Some("EUNE")),
            ],
        );
        let mut pick = SoundTracker::default();
        pick.begin_game(100, &[]);
        assert!(!pick.observe(&conn, &enemy_only, "ChampSelect").unwrap());
    }

    #[test]
    fn game_beeps_only_for_known_enemies_and_one_beep_covers_a_group() {
        // DB znani: ally (sojusznik), e1, e2, e3 (wrogowie); bieżący mecz: OWNER, ally, e1, e2, obcy
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(
            &conn,
            &record(
                1,
                1000,
                Some(true),
                &[
                    spec(OWNER, 100, true, 1),
                    spec("ally", 100, false, 2),
                    spec("e1", 200, false, 3),
                    spec("e2", 200, false, 4),
                    spec("e3", 200, false, 5),
                ],
            ),
        )
        .unwrap();

        let current = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("ally", 100, false, Some("Gracz-ally"), Some("EUNE")),
                named("e1", 200, false, Some("Gracz-e1"), Some("EUNE")),
                named("e2", 200, false, Some("Gracz-e2"), Some("EUNE")),
                named("obcy", 200, false, None, None),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        assert!(
            t.observe(&conn, &current, "GameStart").unwrap(),
            "e1+e2 razem = jeden beep"
        );
        assert!(!t.observe(&conn, &current, "InProgress").unwrap());
        assert!(!t.observe(&conn, &current, "Reconnect").unwrap());
        let with_e3 = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("ally", 100, false, Some("Gracz-ally"), Some("EUNE")),
                named("e1", 200, false, Some("Gracz-e1"), Some("EUNE")),
                named("e2", 200, false, Some("Gracz-e2"), Some("EUNE")),
                named("e3", 200, false, Some("Gracz-e3"), Some("EUNE")),
            ],
        );
        assert!(
            t.observe(&conn, &with_e3, "InProgress").unwrap(),
            "nowy znany wróg — kolejny beep"
        );
        // sam znany sojusznik w grze: cisza
        let ally_record = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("ally", 100, false, Some("Gracz-ally"), Some("EUNE")),
            ],
        );
        let mut ally_only = SoundTracker::default();
        ally_only.begin_game(100, &[]);
        assert!(
            !ally_only
                .observe(&conn, &ally_record, "InProgress")
                .unwrap()
        );
    }

    #[test]
    fn party_members_never_trigger_the_beep() {
        // DB znani: p1, p2; lobby: p1; bieżący mecz (ChampSelect): p1, p2
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(
            &conn,
            &record(
                1,
                1000,
                Some(true),
                &[
                    spec(OWNER, 100, true, 1),
                    spec("p1", 100, false, 2),
                    spec("p2", 100, false, 3),
                ],
            ),
        )
        .unwrap();

        let current = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("p1", 100, false, Some("Gracz-p1"), Some("EUNE")),
                named("p2", 100, false, Some("Gracz-p2"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[party_member("p1", "Gracz-p1", "EUNE")]);
        assert!(
            t.observe(&conn, &current, "ChampSelect").unwrap(),
            "p2 spoza lobby pika"
        );
        let p1_only = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("p1", 100, false, Some("Gracz-p1"), Some("EUNE")),
            ],
        );
        let mut only_p1 = SoundTracker::default();
        only_p1.begin_game(100, &[party_member("p1", "Gracz-p1", "EUNE")]);
        assert!(!only_p1.observe(&conn, &p1_only, "ChampSelect").unwrap());
    }

    #[test]
    fn aram_pick_matches_a_known_ally_by_riot_id_and_waits_for_the_name() {
        // DB: stary mecz z graczem "real-p1" o nazwie "Gracz0"/"EUNE"
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut past = game(
            1,
            vec![
                player(OWNER, 100, true),
                named("real-p1", 100, false, Some("Gracz0"), Some("EUNE")),
            ],
        );
        past.created_at_ms = 1000;
        upsert_full(&conn, &past).unwrap();

        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        let obf_no_name = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("secret-puuid", 100, false, None, None),
            ],
        );
        assert!(
            !t.observe(&conn, &obf_no_name, "ChampSelect").unwrap(),
            "brak nazwy = cisza"
        );
        let obf_with_name_case = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("secret-puuid", 100, false, Some("  gRaCz0 "), Some("eune")),
            ],
        );
        assert!(
            t.observe(&conn, &obf_with_name_case, "ChampSelect")
                .unwrap(),
            "Riot ID bez wielkości liter"
        );
        assert!(
            !t.observe(&conn, &obf_with_name_case, "ChampSelect")
                .unwrap()
        );
        // lobby po nazwie: ta sama osoba z lobby przy zaciemnionym puuid → cisza
        let obf_named_101 = game(
            101,
            vec![
                player(OWNER, 100, true),
                named("secret-puuid", 100, false, Some("Gracz0"), Some("EUNE")),
            ],
        );
        let mut party = SoundTracker::default();
        party.begin_game(101, &[party_member("real-p1", "Gracz0", "EUNE")]);
        assert!(!party.observe(&conn, &obf_named_101, "ChampSelect").unwrap());
    }

    #[test]
    fn riot_id_matching_is_case_insensitive_for_unicode_names() {
        // DB: stary mecz z realnym puuid i nazwą z polskim znakiem "Łukasz"/"EUNE"
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut past = game(
            1,
            vec![
                player(OWNER, 100, true),
                named("real-lukasz", 100, false, Some("Łukasz"), Some("EUNE")),
            ],
        );
        past.created_at_ms = 1000;
        upsert_full(&conn, &past).unwrap();

        // identyczna wielkość liter — dzisiejszy błąd (zlowercase'owane "łukasz" vs "Łukasz")
        let identical = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("secret-lukasz", 100, false, Some("Łukasz"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        assert!(
            t.observe(&conn, &identical, "ChampSelect").unwrap(),
            "identyczna wielkość liter z polskimi znakami"
        );
        assert!(!t.observe(&conn, &identical, "ChampSelect").unwrap());

        // małe litery po trim — bez wielkości liter w Unicode
        let lowercase = game(
            101,
            vec![
                player(OWNER, 100, true),
                named(
                    "secret-lukasz-2",
                    100,
                    false,
                    Some("  łukasz "),
                    Some("eune"),
                ),
            ],
        );
        let mut lower = SoundTracker::default();
        lower.begin_game(101, &[]);
        assert!(
            lower.observe(&conn, &lowercase, "ChampSelect").unwrap(),
            "Riot ID bez wielkości liter (Unicode)"
        );
    }

    fn known_ally_sk_in_game(current_game: i64) -> bool {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_skeleton(
            &conn,
            &record(
                50,
                5000,
                None,
                &[spec(OWNER, 100, true, 0), spec("sk", 100, false, 0)],
            ),
        )
        .unwrap();
        let current = game(
            current_game,
            vec![
                player(OWNER, 100, true),
                named("sk", 100, false, Some("Gracz-sk"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(current_game, &[]);
        t.observe(&conn, &current, "ChampSelect").unwrap()
    }

    #[test]
    fn skeleton_matches_count_but_the_current_game_and_other_accounts_do_not() {
        // upsert_skeleton(record(50, 5000, None, &[spec(OWNER,100,true,0), spec("sk",100,false,0)]))
        assert!(known_ally_sk_in_game(100), "szkielet to wspólny mecz");
        assert!(!known_ally_sk_in_game(50), "bieżący mecz się nie liczy");
        // mecz zapisany kontem "ktoś-inny" z graczem "obcy" w zespole 100 → current 100 z "obcy" = false
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut other = record(
            60,
            6000,
            Some(true),
            &[spec("ktoś-inny", 100, true, 1), spec("obcy", 100, false, 2)],
        );
        other.account_puuid = "ktoś-inny".into();
        upsert_full(&conn, &other).unwrap();
        let current = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("obcy", 100, false, Some("Gracz-obcy"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        assert!(!t.observe(&conn, &current, "ChampSelect").unwrap());
    }

    #[test]
    fn a_new_game_resets_the_announced_players_and_phases_outside_the_game_are_ignored() {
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
        let current = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("p1", 100, false, Some("Gracz-p1"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        // dla faz ["Lobby","EndOfGame","WaitingForStats","PreEndOfGame","Replay","Watching","None"] observe == false
        for phase in [
            "Lobby",
            "EndOfGame",
            "WaitingForStats",
            "PreEndOfGame",
            "Replay",
            "Watching",
            "None",
        ] {
            assert!(!t.observe(&conn, &current, phase).unwrap(), "{phase}");
        }
        // ChampSelect z p1 → true; powtórka → false; begin_game(100) zachowuje pamięć → false;
        // begin_game(101) z tym samym p1 w nowym meczu → true
        assert!(t.observe(&conn, &current, "ChampSelect").unwrap());
        assert!(!t.observe(&conn, &current, "ChampSelect").unwrap());
        t.begin_game(100, &[]);
        assert!(!t.observe(&conn, &current, "ChampSelect").unwrap());
        let next = game(
            101,
            vec![
                player(OWNER, 100, true),
                named("p1", 100, false, Some("Gracz-p1"), Some("EUNE")),
            ],
        );
        t.begin_game(101, &[]);
        assert!(t.observe(&conn, &next, "ChampSelect").unwrap());
    }

    #[test]
    fn a_broken_database_is_an_error_not_a_panic() {
        let conn = rusqlite::Connection::open_in_memory().unwrap(); // brak schematu
        let roster_with_p1 = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("p1", 100, false, Some("Gracz-p1"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        assert!(t.observe(&conn, &roster_with_p1, "ChampSelect").is_err());
    }

    #[test]
    fn the_sound_asset_is_a_wave_file() {
        assert!(PIKACZ_WAV.len() > 1000);
        assert_eq!(&PIKACZ_WAV[0..4], b"RIFF");
        assert_eq!(&PIKACZ_WAV[8..12], b"WAVE");
    }

    #[test]
    fn late_lobby_names_update_the_party_of_the_current_game() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut past = game(
            1,
            vec![
                player(OWNER, 100, true),
                named("real-p1", 100, false, Some("Gracz0"), Some("EUNE")),
            ],
        );
        past.created_at_ms = 1000;
        upsert_full(&conn, &past).unwrap();
        let obf = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("secret-puuid", 100, false, Some("Gracz0"), Some("EUNE")),
            ],
        );

        let mut t = SoundTracker::default();
        // Na starcie wyboru nazwa osoby z lobby jeszcze nie doszła (członek z samym puuid).
        t.begin_game(100, &[party_member("real-p1", "", "")]);
        // Po dojściu nazw lobby (on_lobby_names_loaded aktualizuje lobby.party) ta sama partia
        // jest wykluczana po nazwie, choć puuid w wyborze ARAM jest zaciemniony.
        t.begin_game(100, &[party_member("real-p1", "Gracz0", "EUNE")]);
        assert!(
            !t.observe(&conn, &obf, "ChampSelect").unwrap(),
            "osoba z lobby wykluczona po później poznanej nazwie"
        );
        // Pusty skład lobby (np. po zniknięciu klienta) nie kasuje pamięci partii.
        t.begin_game(100, &[]);
        assert!(!t.observe(&conn, &obf, "ChampSelect").unwrap());
    }

    #[test]
    fn the_synthetic_aram_pick_is_not_checked_in_game_phases() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let mut past = game(
            1,
            vec![
                player(OWNER, 100, true),
                named("real-e", 200, false, Some("Gracz0"), Some("EUNE")),
            ],
        );
        past.created_at_ms = 1000;
        upsert_full(&conn, &past).unwrap();
        // Syntetyczny wybór ARAM (ujemny identyfikator): znany wróg z zaciemnionym puuid i nazwą.
        let synthetic = game(
            -42,
            vec![
                player(OWNER, 100, true),
                named("obf-e", 200, false, Some("Gracz0"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(-42, &[]);
        assert!(!t.observe(&conn, &synthetic, "ChampSelect").unwrap());
        for phase in ["GameStart", "InProgress", "Reconnect"] {
            assert!(
                !t.observe(&conn, &synthetic, phase).unwrap(),
                "syntetyczny wybór nie piknie w fazie {phase}"
            );
        }
        // Prawdziwy mecz (dodatni identyfikator) sprawdza wrogów normalnie.
        let real = game(
            43,
            vec![
                player(OWNER, 100, true),
                named("real-e", 200, false, Some("Gracz0"), Some("EUNE")),
            ],
        );
        t.begin_game(43, &[]);
        assert!(t.observe(&conn, &real, "InProgress").unwrap());
    }

    #[test]
    fn unknown_players_are_remembered_until_the_database_changes() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let current = game(
            100,
            vec![
                player(OWNER, 100, true),
                named("p1", 100, false, Some("Gracz-p1"), Some("EUNE")),
            ],
        );
        let mut t = SoundTracker::default();
        t.begin_game(100, &[]);
        assert!(
            !t.observe(&conn, &current, "ChampSelect").unwrap(),
            "puste konto"
        );
        // Backfill dopisał wspólny mecz; bez sygnału o zmianie bazy wynik zostaje z pamięci.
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
        assert!(!t.observe(&conn, &current, "ChampSelect").unwrap());
        // Po unieważnieniu (BackfillDone/FullMatchSaved) sprawdzenie wraca i pika.
        t.invalidate_unknown();
        assert!(t.observe(&conn, &current, "ChampSelect").unwrap());
    }

    #[test]
    fn party_members_come_from_the_lobby_view_without_me() {
        // LobbyView: me (is_me=true) + p1 ("Gracz0","EUNE", is_me=false)
        let view = LobbyView {
            queue_name: "ARAM".into(),
            capacity: 5,
            members: vec![
                LobbyPlayer {
                    history: history("me", "Ja", "EUNE"),
                    icon_id: 0,
                    is_me: true,
                },
                LobbyPlayer {
                    history: history("p1", "Gracz0", "EUNE"),
                    icon_id: 0,
                    is_me: false,
                },
            ],
        };
        // PartyMember::from_lobby(&view) == [PartyMember { puuid: "p1", game_name: "Gracz0", tag_line: "EUNE" }]
        assert_eq!(
            PartyMember::from_lobby(&view),
            [PartyMember {
                puuid: "p1".into(),
                game_name: "Gracz0".into(),
                tag_line: "EUNE".into(),
            }]
        );
    }
}
