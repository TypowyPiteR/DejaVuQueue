//! Model danych przesyłanych między rdzeniem (Rust) a interfejsem (TypeScript).

use serde::{Deserialize, Serialize};

/// Konto, na którym grano — właściciel zapisanych meczów.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub last_seen_ms: i64,
}

/// Gracz, z którym było wspólnego meczu; nazwa z ostatniego spotkania.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
}

/// Mecz widziany z perspektywy konta właściciela.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchRecord {
    pub game_id: i64,
    pub account_puuid: String,
    pub created_at_ms: i64,
    pub duration_s: Option<i64>,
    pub queue_id: i64,
    pub queue_name: String,
    pub map_id: i64,
    pub owner_team: i64,
    pub owner_win: Option<bool>,
    pub game_version: Option<String>,
    pub stats_fetched: bool,
    pub players: Vec<MatchPlayerRecord>,
}

/// Występ gracza w meczu; pola statystyk są puste w meczu-szkieletcie.
/// `game_name` i `tag_line` służą do zapisania nazwy gracza w tabeli `player`
/// (już na starcie gry, zanim jest pełny mecz) — nie są kolumną występu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchPlayerRecord {
    pub puuid: String,
    pub game_name: Option<String>,
    pub tag_line: Option<String>,
    pub team: i64,
    pub is_owner: bool,
    pub champion_id: i64,
    pub kills: Option<i32>,
    pub deaths: Option<i32>,
    pub assists: Option<i32>,
    pub win: Option<bool>,
    pub spell1_id: Option<i64>,
    pub spell2_id: Option<i64>,
    pub perks: Option<[i64; 6]>,
    pub perk_primary_style: Option<i64>,
    pub perk_sub_style: Option<i64>,
    /// Reszta statystyk z meczu (obrażenia, złoto, wizja...) jako JSON.
    pub stats_json: Option<String>,
}

/// Notatka do gracza z konkretnego meczu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRecord {
    pub id: i64,
    pub puuid: String,
    pub game_id: i64,
    pub text: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Wiersz listy graczy w „Historia”.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerListRow {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub matches: u32,
    pub last_at_ms: i64,
    pub last_champion_id: i64,
}

/// Podsumowanie wspólnych meczów z graczem — liczone tylko z meczów ze statystykami.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub matches: u32,
    pub allies: u32,
    pub enemies: u32,
    /// Bilans z perspektywy użytkownika.
    pub wins: u32,
    pub losses: u32,
    pub avg_kda: Option<[f32; 3]>,
    pub first_at_ms: Option<i64>,
    pub last_at_ms: Option<i64>,
    /// Ile meczów konta zapisanych w bazie przyszło po ostatnim wspólnym meczu (0 = to była
    /// poprzednia gra użytkownika); `None`, gdy wspólnego meczu nie ma.
    pub games_since_last: Option<u32>,
    pub champions: Vec<ChampionCount>,
    pub notes_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampionCount {
    pub champion_id: i64,
    pub count: u32,
}

/// Jeden wspólny mecz na karcie gracza.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchLine {
    pub game_id: i64,
    pub created_at_ms: i64,
    pub queue_name: String,
    pub is_ally: bool,
    /// Wynik meczu z perspektywy użytkownika.
    pub owner_win: bool,
    pub champion_id: i64,
    pub kills: i32,
    pub deaths: i32,
    pub assists: i32,
    /// `false` dla meczu-szkieletu: statystyki nie są jeszcze znane (zera).
    pub stats_fetched: bool,
    /// Czas meczu w sekundach; `None` dla meczu-szkieletu.
    pub duration_s: Option<i64>,
    /// Ile meczów konta zapisanych w bazie przyszło po tym meczu (0 = to była poprzednia gra
    /// użytkownika).
    pub games_since: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMatch {
    pub line: MatchLine,
    pub note: Option<NoteRecord>,
    /// Postać użytkownika w tym meczu.
    pub my_champion_id: i64,
}

/// Karta gracza w „Historia”.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPage {
    pub player: Player,
    pub summary: Summary,
    pub matches: Vec<PlayerMatch>,
}

/// Stan aplikacji wysyłany do interfejsu przy każdej zmianie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub client_connected: bool,
    /// Czy wynik sprawdzenia klienta jest już znany: `false` tylko w stanie neutralnym na starcie,
    /// zanim połączenie się uda albo klient zostanie uznany za niedostępnego.
    pub client_checked: bool,
    pub phase: Option<String>,
    pub view: crate::flow::state::View,
    pub setup_done: bool,
    /// Tryb demo — dane przykładowe, nie z prawdziwego klienta League.
    pub demo: bool,
    /// Problem widoczny dla użytkownika, gdy żaden mecz nie jest na ekranie.
    pub problem: Option<Problem>,
    /// Mecz bieżącego ekranu; `None`, gdy żadnego nie ma (np. po uniku w wyborze postaci).
    pub game_id: Option<i64>,
    /// Mecz, który u klienta naprawdę trwa (wybór postaci, start, gra) — nie liczy się do „ile
    /// gier temu” na karcie gracza [zgłoszenie 21, recenzja]; `None`, gdy żaden nie trwa.
    pub in_progress_game_id: Option<i64>,
    /// „Pokaż okno aplikacji po wykryciu gry”: przy wyłączonej opcji nowy mecz nie ściąga
    /// użytkownika z „Historii” ani z ustawień.
    pub wake_on_game: bool,
    /// Mecz poza zakresem [D17], który trwa u klienta (trening, mecz bez innych graczy, TFT):
    /// ekran „Teraz” mówi o nim zamiast czekać na grę.
    pub outside: Option<crate::matches::Outside>,
}

/// Problem zgłaszany w stanie aplikacji: klient niedostępny albo nieudana operacja.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub kind: ProblemKind,
    /// Komunikat w języku użytkownika.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProblemKind {
    /// Proces klienta League działa, ale klient nie odpowiada albo odrzuca poświadczenia.
    Unreachable,
    /// Operacja rdzenia się nie powiodła — np. zapis meczu do bazy.
    Failure,
}

impl Problem {
    pub fn unreachable(text: impl Into<String>) -> Self {
        Self {
            kind: ProblemKind::Unreachable,
            text: text.into(),
        }
    }

    pub fn failure(text: impl Into<String>) -> Self {
        Self {
            kind: ProblemKind::Failure,
            text: text.into(),
        }
    }
}

/// Ustawienia aplikacji i stan pierwszego uruchomienia — dla ekranu ustawień.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub autostart: bool,
    pub check_updates: bool,
    /// Obecny katalog z danymi.
    pub data_dir: String,
    pub setup_done: bool,
    /// Język interfejsu: wybrany w ustawieniach albo język systemu.
    pub language: crate::texts::Lang,
    /// „Pokaż okno aplikacji po wykryciu gry”: okno samo się pokazuje i dostaje fokus.
    pub wake_on_game: bool,
    /// „Dźwięk przy znanym graczu”: krótki dźwięk w wyborze bohaterów (sojusznicy) i w grze
    /// (wrogowie).
    pub sound_on_known_player: bool,
    /// Rozmiar okna zastosowany teraz [zgłoszenie 15, pkt 2]: nazwa jednego z trzech stałych rozmiarów
    /// (np. `2560x1440`); `None` — okno ma swobodny rozmiar.
    pub window_size: Option<String>,
    /// Rozmiary do wyboru w ustawieniach (te, które mieszczą się na monitorze), od najmniejszego.
    pub window_sizes: Vec<String>,
    /// Wersja tego programu.
    pub version: String,
}

/// Wynik wczytania kopii danych z pliku ZIP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    /// Mecze w bazie po wczytaniu.
    pub matches: u32,
    /// Nazwa pliku, pod jaką została poprzednia baza; `None`, gdy wcześniej nie było bazy.
    pub backup_file: Option<String>,
}

/// Ekran „Teraz”: bieżący mecz i wspólne historie z każdym graczem (bez bieżącego meczu).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowView {
    pub game_id: i64,
    pub queue_name: String,
    /// Arena [zgłoszenie 12, pkt 8]: klient w trakcie meczu nie dzieli jej graczy na drużyny
    /// (sam użytkownik jest wśród sojuszników), więc interfejs układa wszystkich w dwóch kolumnach
    /// po kolei. Rozpoznawane po kolejce 1700 albo 1710.
    pub arena: bool,
    pub me: NowPlayer,
    pub allies: Vec<NowPlayer>,
    pub enemies: Vec<NowPlayer>,
}

/// Wspólne pola gracza z jego historią wspólnych meczów — ekran „Teraz” i lobby.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerHistory {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    /// `None`, gdy nie było jeszcze wspólnego meczu ze statystykami.
    pub summary: Option<Summary>,
    pub last_match: Option<MatchLine>,
    pub latest_note: Option<String>,
    /// Ostatnie wspólne mecze ze statystykami, od najnowszego (dymek karty).
    pub recent_matches: Vec<MatchLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlayer {
    #[serde(flatten)]
    pub history: PlayerHistory,
    pub champion_id: i64,
    pub is_ally: bool,
}

/// Ekran lobby: osoby, które są teraz w lobby klienta, i ich wspólna historia z użytkownikiem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyView {
    /// Nazwa kolejki albo trybu; pusta, gdy klient jej nie podał.
    pub queue_name: String,
    /// Ile osób zmieści się w lobby.
    pub capacity: i64,
    /// Użytkownik pierwszy.
    pub members: Vec<LobbyPlayer>,
}

/// Osoba w lobby. W lobby nie ma jeszcze postaci, więc zamiast portretu jest ikona przywoływacza.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyPlayer {
    #[serde(flatten)]
    pub history: PlayerHistory,
    pub icon_id: i64,
    pub is_me: bool,
}

/// Ekran „Koniec gry”: zakończony mecz i notatki do graczy z tego meczu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostgameView {
    pub game_id: i64,
    pub queue_name: String,
    /// `None`, dopóki statystyki nie są dostępne.
    pub owner_win: Option<bool>,
    pub duration_s: Option<i64>,
    pub me: PostgamePlayer,
    /// Sojusznicy, potem przeciwnicy; bez użytkownika.
    pub players: Vec<PostgamePlayer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostgamePlayer {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub champion_id: i64,
    pub is_ally: bool,
    /// `None` w meczu-szkieletcie.
    pub kills: Option<i32>,
    pub deaths: Option<i32>,
    pub assists: Option<i32>,
    /// Wynik drużyny tego gracza w tym meczu [zgłoszenie 9, pkt 14]; `None` w meczu-szkieletcie.
    /// Sojusznicy mają wynik użytkownika, przeciwnicy odwrotny — ale w trybach z więcej niż dwiema
    /// drużynami (Arena) decyduje wynik zapisany dla samego gracza.
    pub win: Option<bool>,
    /// Wspólne mecze łącznie z tym.
    pub matches_after: u32,
    /// Notatka z tego meczu.
    pub note: Option<NoteRecord>,
    /// Notatki o graczu z wcześniejszych meczów.
    pub older_notes_count: u32,
}

/// Statystyki gracza z jednego meczu (pola ze `stats` klienta).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerStats {
    pub champ_level: i64,
    pub kills: i32,
    pub deaths: i32,
    pub assists: i32,
    pub gold_earned: i64,
    pub total_damage_dealt_to_champions: i64,
    pub magic_damage_dealt_to_champions: i64,
    pub physical_damage_dealt_to_champions: i64,
    pub true_damage_dealt_to_champions: i64,
    pub total_damage_taken: i64,
    pub damage_self_mitigated: i64,
    pub total_heal: i64,
    #[serde(rename = "timeCCingOthers")]
    pub time_ccing_others: i64,
    pub total_minions_killed: i64,
    pub vision_score: i64,
    pub wards_placed: i64,
    pub wards_killed: i64,
    pub turret_kills: i64,
    pub inhibitor_kills: i64,
    pub double_kills: i64,
    pub triple_kills: i64,
    pub quadra_kills: i64,
    pub penta_kills: i64,
    pub largest_killing_spree: i64,
    pub longest_time_spent_living: i64,
    pub first_blood_kill: Option<bool>,
    pub first_tower_kill: Option<bool>,
}

/// Wszystko o występie gracza w meczu — do rozwiniętego meczu w „Historia”.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchPlayerDetail {
    /// Siedem slotów; indeks 6 to przedmiot dodatkowy. `None` = pusty slot.
    pub items: Vec<Option<i64>>,
    pub spells: [Option<i64>; 2],
    /// `None`, gdy tryb nie używa run.
    pub perks: Option<[i64; 6]>,
    pub perk_primary_style: Option<i64>,
    pub perk_sub_style: Option<i64>,
    pub stats: PlayerStats,
    pub duration_s: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(puuid: &str, is_owner: bool) -> MatchPlayerRecord {
        MatchPlayerRecord {
            puuid: puuid.into(),
            game_name: Some("Nick".into()),
            tag_line: Some("TAG".into()),
            team: 100,
            is_owner,
            champion_id: 4,
            kills: Some(2),
            deaths: Some(0),
            assists: Some(3),
            win: Some(true),
            spell1_id: Some(4),
            spell2_id: Some(12),
            perks: Some([1, 2, 3, 4, 5, 6]),
            perk_primary_style: Some(8100),
            perk_sub_style: Some(8200),
            stats_json: Some(r#"{"totalDamageDealtToChampions":123}"#.into()),
        }
    }

    /// Nazwy pól w JSON, posortowane — kolejność w obiekcie nie ma znaczenia.
    fn keys(value: &serde_json::Value) -> Vec<&str> {
        let mut keys: Vec<&str> = value
            .as_object()
            .expect("obiekt JSON")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn match_record_uses_camel_case_keys() {
        let record = MatchRecord {
            game_id: 1,
            account_puuid: "konto".into(),
            created_at_ms: 2,
            duration_s: Some(1800),
            queue_id: 420,
            queue_name: "Ranked Solo".into(),
            map_id: 11,
            owner_team: 100,
            owner_win: Some(true),
            game_version: Some("16.24.1".into()),
            stats_fetched: true,
            players: vec![player("p", true)],
        };

        let json = serde_json::to_value(&record).unwrap();

        assert_eq!(
            keys(&json),
            [
                "accountPuuid",
                "createdAtMs",
                "durationS",
                "gameId",
                "gameVersion",
                "mapId",
                "ownerTeam",
                "ownerWin",
                "players",
                "queueId",
                "queueName",
                "statsFetched",
            ]
        );
    }

    #[test]
    fn match_player_record_uses_camel_case_keys() {
        let json = serde_json::to_value(player("p", false)).unwrap();

        assert_eq!(
            keys(&json),
            [
                "assists",
                "championId",
                "deaths",
                "gameName",
                "isOwner",
                "kills",
                "perkPrimaryStyle",
                "perkSubStyle",
                "perks",
                "puuid",
                "spell1Id",
                "spell2Id",
                "statsJson",
                "tagLine",
                "team",
                "win",
            ]
        );
    }

    #[test]
    fn skeleton_without_stats_keeps_none_as_null() {
        let skeleton = MatchPlayerRecord {
            kills: None,
            perks: None,
            ..player("p", false)
        };

        let json = serde_json::to_value(&skeleton).unwrap();
        assert!(json["kills"].is_null());
        assert!(json["perks"].is_null());

        let back: MatchPlayerRecord = serde_json::from_value(json).unwrap();
        assert_eq!((back.kills, back.perks), (None, None));
    }

    #[test]
    fn records_roundtrip_through_json() {
        let note = NoteRecord {
            id: 7,
            puuid: "p".into(),
            game_id: 1,
            text: "gra tylko Yasuo".into(),
            created_at_ms: 10,
            updated_at_ms: 20,
        };
        assert_eq!(
            serde_json::from_value::<NoteRecord>(serde_json::to_value(&note).unwrap()).unwrap(),
            note
        );

        let account = Account {
            puuid: "konto".into(),
            game_name: "Nick".into(),
            tag_line: "TAG".into(),
            last_seen_ms: 5,
        };
        assert_eq!(
            serde_json::from_value::<Account>(serde_json::to_value(&account).unwrap()).unwrap(),
            account
        );

        let player = Player {
            puuid: "p".into(),
            game_name: "Nick".into(),
            tag_line: "TAG".into(),
            first_seen_ms: 1,
            last_seen_ms: 5,
        };
        assert_eq!(
            serde_json::from_value::<Player>(serde_json::to_value(&player).unwrap()).unwrap(),
            player
        );
        assert_eq!(
            keys(&serde_json::to_value(&player).unwrap()),
            ["firstSeenMs", "gameName", "lastSeenMs", "puuid", "tagLine"]
        );
    }

    #[test]
    fn app_state_carries_the_in_progress_game_id_in_camel_case() {
        let state = AppState {
            client_connected: true,
            client_checked: true,
            phase: Some("InProgress".into()),
            view: crate::flow::state::View::Now,
            setup_done: true,
            demo: false,
            problem: None,
            game_id: None,
            in_progress_game_id: Some(42),
            wake_on_game: false,
            outside: None,
        };

        let json = serde_json::to_value(&state).unwrap();

        assert_eq!(json["inProgressGameId"], 42);
        let back: AppState = serde_json::from_value(json).unwrap();
        assert_eq!(back, state);
    }

    fn player_history() -> PlayerHistory {
        PlayerHistory {
            puuid: "p".into(),
            game_name: "Nick".into(),
            tag_line: "TAG".into(),
            summary: None,
            last_match: None,
            latest_note: None,
            recent_matches: Vec::new(),
        }
    }

    #[test]
    fn now_and_lobby_players_keep_the_flat_player_history_json() {
        let now = NowPlayer {
            history: player_history(),
            champion_id: 4,
            is_ally: true,
        };
        let lobby = LobbyPlayer {
            history: player_history(),
            icon_id: 7,
            is_me: false,
        };

        assert_eq!(
            keys(&serde_json::to_value(&now).unwrap()),
            [
                "championId",
                "gameName",
                "isAlly",
                "lastMatch",
                "latestNote",
                "puuid",
                "recentMatches",
                "summary",
                "tagLine",
            ]
        );
        assert_eq!(
            keys(&serde_json::to_value(&lobby).unwrap()),
            [
                "gameName",
                "iconId",
                "isMe",
                "lastMatch",
                "latestNote",
                "puuid",
                "recentMatches",
                "summary",
                "tagLine",
            ]
        );
        let back: NowPlayer = serde_json::from_value(serde_json::to_value(&now).unwrap()).unwrap();
        assert_eq!(back, now);
        let back: LobbyPlayer =
            serde_json::from_value(serde_json::to_value(&lobby).unwrap()).unwrap();
        assert_eq!(back, lobby);
    }

    #[test]
    fn match_player_detail_has_no_team_totals_in_json() {
        let detail = MatchPlayerDetail {
            items: vec![None; 7],
            spells: [None, None],
            perks: None,
            perk_primary_style: None,
            perk_sub_style: None,
            stats: PlayerStats::default(),
            duration_s: Some(1800),
        };

        let json = serde_json::to_value(&detail).unwrap();
        let fields = keys(&json);

        assert!(!fields.contains(&"teamKills"), "{fields:?}");
        assert!(!fields.contains(&"teamGold"), "{fields:?}");
    }
}
