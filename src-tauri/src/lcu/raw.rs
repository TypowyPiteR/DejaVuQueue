//! Surowe typy odpowiedzi klienta League. Nazwy pól są camelCase jak w odpowiedziach,
//! a brakujące pola dostają wartości domyślne — odpowiedzi bywają niekompletne
//! (boty bez `puuid`, sesja przed grą, statystyki w ARAM bez perków).

use std::fmt;

use serde::de::{Deserializer, Visitor};
use serde::{Deserialize, Serialize};

/// Liczba całkowita, która w odpowiedzi może być zapisana jako ułamek.
fn lenient_i64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    struct Lenient;

    impl<'de> Visitor<'de> for Lenient {
        type Value = i64;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an integer")
        }

        fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<i64, E> {
            Ok(value)
        }

        fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<i64, E> {
            i64::try_from(value).map_err(E::custom)
        }

        fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<i64, E> {
            Ok(value.round() as i64)
        }
    }

    deserializer.deserialize_any(Lenient)
}

/// Pole, które w odpowiedzi bywa `null`: czyta się je jak brakujące — wartość domyślna.
fn null_is_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// `/lol-gameflow/v1/session` — w fazie `None` klient odpowiada 404.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameflowSession {
    pub phase: String,
    pub game_data: GameflowGameData,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameflowGameData {
    /// Identyfikator meczu; w `Lobby` po grze zostaje identyfikator poprzedniego meczu.
    pub game_id: i64,
    /// Tryb gry wg klienta, np. `CLASSIC`, `KIWI` (ARAM), `CHERRY` (Arena).
    pub game_mode: String,
    pub queue: QueueInfo,
    pub team_one: Vec<TeamPlayer>,
    pub team_two: Vec<TeamPlayer>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamPlayer {
    /// Pusty dla bota.
    pub puuid: String,
    pub summoner_id: u64,
    /// `0`, dopóki postać nie jest wybrana.
    pub champion_id: i64,
}

/// `/lol-summoner/v1/current-summoner`
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CurrentSummoner {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub summoner_id: u64,
}

/// `/lol-summoner/v1/summoners/{id}`
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Summoner {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
}

/// `/lol-match-history/v1/products/lol/current-summoner/matches` — strona listy meczów konta.
#[derive(Debug, Clone, Default)]
pub struct MatchIndex {
    /// Liczba meczów w tej stronie (nie łączna liczba meczów konta).
    pub game_count: u32,
    pub games: Vec<IndexGame>,
    /// Indeks pierwszego i ostatniego meczu strony na liście konta, jeśli klient je podał.
    /// Poza końcem załadowanej historii klient oddaje wcześniejszą stronę, niż proszono.
    pub index_begin: Option<u32>,
    pub index_end: Option<u32>,
}

/// Klient zagnieżdża listę: `{ "games": { "gameCount": …, "games": […] } }`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RawMatchIndex {
    games: RawMatchPage,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawMatchPage {
    game_count: u32,
    games: Vec<IndexGame>,
    game_index_begin: Option<u32>,
    game_index_end: Option<u32>,
}

impl<'de> Deserialize<'de> for MatchIndex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawMatchIndex::deserialize(deserializer)?;
        Ok(Self {
            game_count: raw.games.game_count,
            games: raw.games.games,
            index_begin: raw.games.game_index_begin,
            index_end: raw.games.game_index_end,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IndexGame {
    pub game_id: i64,
    /// `gameCreation` w milisekundach od epoki.
    #[serde(rename = "gameCreation")]
    pub created_at_ms: i64,
    #[serde(rename = "gameDuration", deserialize_with = "lenient_i64")]
    pub duration_s: i64,
    pub queue_id: i64,
    pub map_id: i64,
    pub game_mode: String,
}

/// `/lol-match-history/v1/games/{id}` — pełny mecz z dziesięcioma uczestnikami.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FullMatch {
    pub game_id: i64,
    pub participant_identities: Vec<Identity>,
    pub participants: Vec<Participant>,
    pub teams: Vec<Team>,
    pub queue_id: i64,
    pub map_id: i64,
    #[serde(deserialize_with = "lenient_i64")]
    pub game_duration: i64,
    /// Milisekundy od epoki.
    pub game_creation: i64,
    pub game_version: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Identity {
    pub participant_id: i64,
    pub player: IdentityPlayer,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct IdentityPlayer {
    /// Pusty dla bota.
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Participant {
    pub participant_id: i64,
    pub champion_id: i64,
    pub spell1_id: i64,
    pub spell2_id: i64,
    pub team_id: i64,
    /// Wszystkie statystyki (`kills`, `win`, `item0`–`item6`, `perk0`–`perk5`, ...).
    pub stats: serde_json::Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Team {
    pub team_id: i64,
    /// `Win` albo `Fail`.
    pub win: String,
}

/// Kolejka (`queue` w sesji, wpis z `/lol-game-queues/v1/queues`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QueueInfo {
    pub id: i64,
    pub description: String,
    pub map_id: i64,
}

/// `/lol-lobby/v2/lobby` — osoby, które są teraz w lobby klienta. Odpowiedź zawiera też
/// poświadczenia czatu (`mucJwtDto`, `multiUserChatPassword`): serde pomija pola niewymienione
/// tutaj, więc nigdzie nie są trzymane.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Lobby {
    pub members: Vec<LobbyMember>,
    /// Zalogowany gracz (`localMember`).
    pub local_member: LobbyMember,
    pub game_config: LobbyGameConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LobbyMember {
    /// Pusty dla bota.
    pub puuid: String,
    pub summoner_id: u64,
    pub summoner_icon_id: i64,
    pub is_bot: bool,
    pub is_spectator: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LobbyGameConfig {
    pub queue_id: i64,
    pub max_lobby_size: i64,
    /// Tryb gry wg klienta, np. `KIWI` (ARAM) — [zgłoszenie 20].
    pub game_mode: String,
}

/// Sesja wyboru postaci (`/lol-champ-select/v1/session`) — w ARAMie sesja gameflow nie istnieje
/// i skład jest tylko tutaj [zgłoszenie 19]. Czytane pola opisane; reszta pomijana. Odpowiedź
/// w trakcie wyboru bywa niekompletna: brakujące pole albo `null` czyta się jako wartość domyślną
/// (0, pusty tekst, pusta lista) — nieudany odczyt całej sesji zostawiłby drużynę bez kart.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectSession {
    /// Komórka lokalnego gracza — identyfikuje go wśród `my_team`. `None`, gdy klient jej nie
    /// podał albo dała `null`: `0` byłoby prawdziwą komórką sojusznika i wskazywałoby obcą osobę
    /// [recenzja 0.2.0..0.2.3].
    pub local_player_cell_id: Option<i64>,
    #[serde(deserialize_with = "null_is_default")]
    pub my_team: Vec<ChampSelectPlayer>,
    #[serde(deserialize_with = "null_is_default")]
    pub their_team: Vec<ChampSelectPlayer>,
}

/// Jedna osoba w sesji wyboru postaci.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectPlayer {
    #[serde(deserialize_with = "null_is_default")]
    pub cell_id: i64,
    #[serde(deserialize_with = "null_is_default")]
    pub summoner_id: u64,
    /// Zaciemniony na etapie wyboru — prawdziwy wraca z pełnym meczem.
    #[serde(deserialize_with = "null_is_default")]
    pub puuid: String,
    /// `0`, dopóki postać nie jest przydzielona (przeciwnicy w ARAMie do startu meczu).
    #[serde(deserialize_with = "null_is_default")]
    pub champion_id: i64,
}

#[cfg(test)]
mod champ_select_tests {
    use super::*;

    #[test]
    fn champ_select_session_parses_the_aram_shape() {
        let json = r#"{"localPlayerCellId": 3, "myTeam": [
            {"cellId": 3, "summonerId": 1005, "championId": 42, "puuid": "obf-me"},
            {"cellId": 4, "summonerId": 1006, "championId": 91, "puuid": "obf-a"}
        ], "theirTeam": [
            {"cellId": 0, "summonerId": 1007, "championId": 0, "puuid": "obf-e"}
        ]}"#;
        let cs: ChampSelectSession = serde_json::from_str(json).unwrap();
        assert_eq!(cs.local_player_cell_id, Some(3));
        assert_eq!(cs.my_team.len(), 2);
        assert_eq!(cs.my_team[0].cell_id, 3);
        assert_eq!(cs.my_team[0].champion_id, 42);
        assert_eq!(cs.my_team[0].summoner_id, 1005);
        assert_eq!(cs.their_team[0].champion_id, 0);
    }

    #[test]
    fn champ_select_session_reads_null_as_a_missing_field() {
        // Odpowiedź w trakcie wyboru bywa niekompletna: `null` w polu czyta się jak brak pola —
        // inaczej jedna pusta wartość wywala cały odczyt i drużyna nie ma kart.
        let json = r#"{"localPlayerCellId": null, "myTeam": [
            {"cellId": null, "summonerId": null, "championId": null, "puuid": null},
            {"cellId": 4, "summonerId": 1006, "championId": 91, "puuid": "obf-a"}
        ], "theirTeam": null}"#;

        let cs: ChampSelectSession = serde_json::from_str(json).expect("sesja z polami null");

        assert_eq!(cs.local_player_cell_id, None);
        assert_eq!(cs.my_team.len(), 2);
        let blank = &cs.my_team[0];
        assert_eq!(
            (
                blank.cell_id,
                blank.summoner_id,
                blank.champion_id,
                blank.puuid.as_str()
            ),
            (0, 0, 0, "")
        );
        assert_eq!(cs.my_team[1].champion_id, 91);
        assert!(cs.their_team.is_empty());
    }

    #[test]
    fn champ_select_session_reads_missing_fields_as_defaults() {
        let json = r#"{"myTeam": [{}]}"#;

        let cs: ChampSelectSession = serde_json::from_str(json).unwrap();

        assert_eq!(cs.local_player_cell_id, None);
        assert!(cs.their_team.is_empty());
        let player = &cs.my_team[0];
        assert_eq!(
            (
                player.cell_id,
                player.summoner_id,
                player.champion_id,
                player.puuid.as_str()
            ),
            (0, 0, 0, "")
        );
    }
}
