//! Automat stanów gry: czysta logika przejść między ekranami, bez wejścia/wyjścia.
//! Supervisor (zadanie 9) podaje wejścia i wykonuje efekty.

use super::lobby::is_lobby_phase;
use crate::lcu::raw::{GameflowSession, Summoner};
use crate::matches::{Outside, is_arena, is_recorded_game, outside_of};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Nazwy faz klienta League (schemat LCU) używane w automacie i supervisore.
pub const PHASE_NONE: &str = "None";
pub const PHASE_LOBBY: &str = "Lobby";
pub const PHASE_MATCHMAKING: &str = "Matchmaking";
pub const PHASE_READY_CHECK: &str = "ReadyCheck";
pub const PHASE_CHECKED_INTO_TOURNAMENT: &str = "CheckedIntoTournament";
pub const PHASE_CHAMP_SELECT: &str = "ChampSelect";
pub const PHASE_GAME_START: &str = "GameStart";
pub const PHASE_IN_PROGRESS: &str = "InProgress";
pub const PHASE_RECONNECT: &str = "Reconnect";
pub const PHASE_WAITING_FOR_STATS: &str = "WaitingForStats";
pub const PHASE_PRE_END_OF_GAME: &str = "PreEndOfGame";
pub const PHASE_END_OF_GAME: &str = "EndOfGame";
pub const PHASE_REPLAY: &str = "Replay";
pub const PHASE_WATCHING: &str = "Watching";

/// Fazy, w których sesja opisuje mecz, który naprawdę trwa lub się odbył.
const IN_GAME_PHASES: [&str; 7] = [
    PHASE_CHAMP_SELECT,
    PHASE_GAME_START,
    PHASE_RECONNECT,
    PHASE_IN_PROGRESS,
    PHASE_WAITING_FOR_STATS,
    PHASE_PRE_END_OF_GAME,
    PHASE_END_OF_GAME,
];

/// Ile razy aplikacja sama czyta ponownie sesję tego samego meczu (skład po końcu wyboru
/// postaci, odświeżenia wyboru postaci, sesja pozostająca w tyle za końcem gry), zanim uzna,
/// że dalszych danych nie będzie (każdy odczyt co najmniej 2 s od poprzedniego). Twardy limit
/// trzyma jedną grę w budżecie żądań do klienta.
pub const ROSTER_RELOAD_CAP: u8 = 30;

/// Czy drużyna jest już znana: ma co najmniej jednego człowieka (niepuste `puuid`) i wszyscy jej
/// ludzie mają postać (`champion_id != 0`). Boty z pustym `puuid` się nie liczą — po końcu wyboru
/// postaci klient bywa ujawnia przeciwników z opóźnieniem, a w ARAM: Chaos postacie przychodzą
/// dopiero na ekranie ładowania [W-11].
fn team_known(team: &[crate::lcu::raw::TeamPlayer]) -> bool {
    let mut humans = team.iter().filter(|player| !player.puuid.is_empty());
    let Some(first) = humans.next() else {
        return false;
    };
    first.champion_id != 0 && humans.all(|player| player.champion_id != 0)
}

/// Czy obie drużyny są już znane — po końcu wyboru postaci klient bywa ujawnia przeciwników
/// z opóźnieniem. W Arenie wszyscy są na pierwszej liście, druga jest pusta z założenia — bez
/// wyjątku każdy mecz Areny przeładowywałby sesję 30 razy [recenzja pełna].
fn roster_known(session: &GameflowSession) -> bool {
    let game = &session.game_data;
    team_known(&game.team_one) && (is_arena(session) || team_known(&game.team_two))
}

/// Czy w tej fazie sesja opisuje mecz, który naprawdę trwa lub się odbył.
pub fn is_in_game_phase(phase: &str) -> bool {
    IN_GAME_PHASES.contains(&phase)
}

/// Czy w tej fazie gra już się skończyła: klient czeka na statystyki albo pokazuje ekran po meczu.
/// `PreEndOfGame` trwa u klienta od ułamka sekundy do kilkudziesięciu sekund i w trybie odpytywania
/// `WaitingForStats` (0,13–0,42 s) bywa pomijane — bez tej fazy „Koniec gry” czekałby na `EndOfGame`
/// albo ginął całkiem [W-2].
pub fn is_end_phase(phase: &str) -> bool {
    matches!(
        phase,
        PHASE_WAITING_FOR_STATS | PHASE_PRE_END_OF_GAME | PHASE_END_OF_GAME
    )
}

/// Czy w tej fazie gra trwa (wybór postaci, ładowanie, gra, ponowne połączenie) — bez faz końca.
pub fn is_ongoing_phase(phase: &str) -> bool {
    is_in_game_phase(phase) && !is_end_phase(phase)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    Setup,
    Now,
    Postgame,
    History,
}

/// Cel pytań o nazwy graczy w tle [W-5].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamesTarget {
    /// Sesja meczu o podanym identyfikatorze.
    Session { game_id: i64 },
    /// Osoby z lobby.
    Lobby,
}

/// Wynik pytań o nazwy graczy z zadania w tle [W-5]: kogo dotyczy i co udało się pobrać
/// (`None` — pytanie się nie udało).
#[derive(Debug)]
pub struct NamesLoaded {
    pub target: NamesTarget,
    pub results: Vec<(String, Option<Summoner>)>,
}

pub enum Input {
    ClientGone,
    /// Klienta nie ma od dwóch tyknięć [zgłoszenie 9, pkt 15]: to już nie chwilowa przerwa
    /// (restart klienta), więc ekrany gry ustępują ekranowi stanu.
    ClientAbsent,
    Connected,
    Phase(String),
    Session(Box<GameflowSession>),
    /// Odczyt sesji z etykietą epoki fazy — supervisor odrzuca wynik rozpoczęty przed resecie
    /// danych albo zmianie fazy, zanim trafi do automatu [W-4, recenzja].
    SessionRead {
        epoch: u64,
        session: Box<GameflowSession>,
    },
    SkeletonSaved(i64),
    FullMatchSaved(i64),
    StatsFailed(i64),
    /// Uzupełnianie braków się skończyło — baza mogła się zmienić.
    BackfillDone,
    /// Klient odpowiada, ale nie ma jeszcze zalogowanego konta: uzupełnianie braków wróci przy
    /// następnej zmianie fazy (zgłoszenie 9, pkt 4).
    AccountMissing,
    /// Zadanie w tle nie powiodło się (komunikat). Supervisor zapamiętuje je w stanie
    /// aplikacji i nie podaje automatu.
    Problem(String),
    /// Wyniki pytań o nazwy graczy, które przyszły z zadania w tle [W-5]. Supervisor scala je
    /// z pamięcią i odświeża widok; automat go nie widzi (jak `Problem`).
    NamesLoaded(Box<NamesLoaded>),
    OpenHistory,
    CloseHistory,
    /// Minął czas bezczynności na ekranie „Koniec gry” [zgłoszenie 9, pkt 8]: ma ustąpić ekranowi
    /// „Teraz”. Supervisor pilnuje zegara i kasuje go przy aktywności (`PostgameActivity`).
    PostgameIdle,
    /// Użytkownik otworzył pole notatki, wpisuje w nim albo je zamknął: zegar bezczynności ekranu
    /// „Koniec gry” startuje od nowa. Supervisor zapamiętuje je i nie podaje automatu.
    PostgameActivity,
    /// Pole notatki na ekranie „Koniec gry” zostało otwarte (`true`) albo zamknięte (`false`).
    /// Otwarte pole wstrzymuje zegar bezczynności tego ekranu, a po zamknięciu zegar startuje
    /// od nowa — słowa użytkownika z 2026-12-23. Supervisor zapamiętuje je i nie podaje automatu.
    PostgameEditing(bool),
    /// Język interfejsu się zmienił: ekrany idą od nowa z tekstami w nowym języku.
    LanguageChanged,
    /// Pierwsze uruchomienie dokończone.
    SetupCompleted,
    /// Wszystkie dane usunięte — wracamy do pierwszego uruchomienia.
    SetupReset,
    /// Import ZIP: baza zaraz zostanie podmieniona — przerwij zadania tła i wstrzymaj odczyty,
    /// a po podpisaniu `ack` supervisor czeka na [`Input::DatabaseReplaced`]. Supervisor
    /// obsługuje je sam; automat go nie widzi.
    RestoreBegin(tokio::sync::oneshot::Sender<()>),
    /// Baza została podmieniona (import ZIP): pamięć starej bazy przestaje obowiązywać, a nowej
    /// nie wolno kasować. Automat resetuje bieżący mecz i „Koniec gry”; „Setup” i „Historia” zostają.
    DatabaseReplaced,
}

impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `RestoreBegin` trzyma `oneshot::Sender`, który nie ma `Debug`; wejście nie jest
        // wypisywane w dziennikach ani testach, więc wystarczy nazwa typu.
        f.write_str("Input")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    ShowView(View),
    SaveSkeleton(i64),
    LoadSession,
    StartStats(i64),
    StopStats,
    StartBackfill,
    EmitState,
    /// Nowy mecz do zapisania: okno ma go zasygnalizować tak, jak każe ustawienie pokazywania
    /// okna po wykryciu gry.
    GameFound,
    /// Mecz, który się nie rozpoczął (unik w wyborze postaci): jego szkielet znika z bazy.
    ForgetGame(i64),
}

/// Stan aplikacji między ekranami. Jedna instancja, używana przez supervisor.
#[derive(Debug)]
pub struct Machine {
    view: View,
    connected: bool,
    phase: Option<String>,
    /// Mecz, którego dotyczy bieżący ekran.
    current_game: Option<i64>,
    /// Ostatnio widziany mecz — ten sam identyfikator nie zapisuje się drugi raz.
    last_game: Option<i64>,
    /// Czy bieżący mecz naprawdę się rozpoczął (a nie był unikiem w wyborze postaci).
    game_started: bool,
    /// Ponowne odczyty sesji w wyborze postaci (własny limit, żeby wybór nie wyczerpał limitu
    /// dociągania składu po starcie gry) [W-10].
    pick_reloads: u8,
    /// Ponowne odczyty sesji dociągające skład po wyborze i nadganiające sesję za końcem gry
    /// (patrz ROSTER_RELOAD_CAP) [W-10].
    roster_reloads: u8,
    /// Ekran „Koniec gry” należny meczowi, którego koniec przyszedł w trakcie pierwszego
    /// uruchomienia: pokazujemy go po `SetupCompleted`, nie w tle.
    postgame_pending: bool,
    /// Ekran „Koniec gry” należny meczowi, którego koniec przyszedł przy otwartej „Historii”
    /// z wyłączonym „Pokaż okno aplikacji po wykryciu gry”: pokazujemy go po zamknięciu
    /// „Historii” (`CloseHistory`), a statystyki liczą się w tle. Osobno od `postgame_pending`
    /// (tamten dotyczy ekranu pierwszego uruchomienia).
    postgame_after_history: bool,
    stats_running: Option<i64>,
    stats_done: bool,
    /// Mecz w fazie gry poza zakresem [D17] (trening, mecz bez innych graczy, TFT): ekran „Teraz”
    /// mówi o nim zamiast czekać na grę [zgłoszenie 9, pkt 2].
    outside: Option<Outside>,
    /// „Pokaż okno aplikacji po wykryciu gry”: wspólne z ustawieniami, bo zmienia się w trakcie.
    /// Bez niego nowy mecz nie ściąga użytkownika z otwartej „Historii”.
    wake_on_game: Arc<AtomicBool>,
    /// Mecz, dla którego już wysłano sygnał „znaleziono grę”: po powrocie klienta w trakcie gry
    /// ten sam mecz wraca na ekran bez drugiego sygnału [zgłoszenie 9, pkt 15].
    announced: Option<i64>,
}

impl Machine {
    /// `setup_done = false` trzyma aplikację na ekranie pierwszego uruchomienia.
    pub fn new(setup_done: bool) -> Self {
        Self {
            view: if setup_done { View::Now } else { View::Setup },
            connected: false,
            phase: None,
            current_game: None,
            last_game: None,
            game_started: false,
            pick_reloads: 0,
            roster_reloads: 0,
            postgame_pending: false,
            postgame_after_history: false,
            stats_running: None,
            stats_done: false,
            wake_on_game: Arc::new(AtomicBool::new(true)),
            outside: None,
            announced: None,
        }
    }

    /// Podaje ustawienie „Pokaż okno aplikacji po wykryciu gry”. Sam automat bez tej metody ma je
    /// włączone; program podaje wartość z konfiguracji, a w niej jest ono domyślnie wyłączone.
    pub fn with_wake_on_game(mut self, wake: Arc<AtomicBool>) -> Self {
        self.wake_on_game = wake;
        self
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn current_game(&self) -> Option<i64> {
        self.current_game
    }

    /// Ostatnio widziany mecz — identyfikator ostatniej gry przyjętej z sesji.
    pub fn last_game(&self) -> Option<i64> {
        self.last_game
    }

    pub fn client_connected(&self) -> bool {
        self.connected
    }

    pub fn phase(&self) -> Option<&str> {
        self.phase.as_deref()
    }

    /// Mecz poza zakresem, który trwa u klienta, jeśli jakiś trwa.
    pub fn outside(&self) -> Option<Outside> {
        self.outside
    }

    /// Klient skończył grę, a żaden mecz nie jest bieżący [zgłoszenie 9, pkt 13]: następna sesja
    /// zakończonego meczu ma stać się meczem bieżącym — także mecz, który baza już ma ze statystykami.
    pub fn wants_ended_game(&self) -> bool {
        self.current_game.is_none() && self.phase.as_deref().is_some_and(is_end_phase)
    }

    /// Podaje wejście i zwraca efekty do wykonania; sam nie dotyka plików ani sieci.
    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        match input {
            Input::Connected => {
                self.connected = true;
                let mut effects = vec![Effect::StartBackfill, Effect::EmitState];
                let showing_postgame = self.view == View::Postgame
                    || (self.view == View::History && self.postgame_after_history);
                if showing_postgame
                    && !self.stats_done
                    && let Some(game_id) = self.current_game
                {
                    self.stats_running = Some(game_id);
                    effects.push(Effect::StartStats(game_id));
                }
                effects
            }
            Input::ClientGone => {
                self.connected = false;
                self.phase = None;
                self.outside = None;
                let mut effects = Vec::new();
                if self.stats_running.take().is_some() {
                    effects.push(Effect::StopStats);
                }
                effects.push(Effect::EmitState);
                effects
            }
            Input::ClientAbsent => self.on_client_absent(),
            Input::PostgameIdle => self.leave_postgame(),
            // Aktywność przy polu notatki tylko startuje zegar w supervisorze; ekran się nie zmienia.
            Input::PostgameActivity => Vec::new(),
            Input::PostgameEditing(_) => Vec::new(),
            Input::NamesLoaded(_) => Vec::new(),
            Input::Phase(phase) => self.on_phase(phase),
            Input::Session(session) => self.on_session(*session),
            // Supervisor sprawdza epokę i podaje sesję jako `Input::Session`; tu na wypadek
            // bezpośredniego użycia w testach automatu.
            Input::SessionRead { session, .. } => self.on_session(*session),
            Input::SkeletonSaved(game_id) => {
                if self.current_game == Some(game_id) {
                    vec![Effect::EmitState]
                } else {
                    Vec::new()
                }
            }
            Input::FullMatchSaved(game_id) => {
                if self.current_game == Some(game_id) {
                    self.stats_done = true;
                    self.stats_running = None;
                    vec![Effect::EmitState]
                } else {
                    Vec::new()
                }
            }
            // Uzupełnianie braków się skończyło: baza mogła się zmienić, ekran idzie od nowa.
            Input::BackfillDone => vec![Effect::EmitState],
            Input::Problem(_) | Input::AccountMissing => Vec::new(),
            // Po dziesięciu minutach mecz zostaje szkieletem; dokończy go uzupełnianie braków [D15]
            // — także gdy ekran już go nie pokazuje (np. po wejściu użytkownika do kolejki).
            Input::StatsFailed(game_id) => {
                let mut effects = vec![Effect::StartBackfill];
                if self.current_game == Some(game_id) {
                    self.stats_done = true;
                    self.stats_running = None;
                    effects.push(Effect::EmitState);
                }
                effects
            }
            // Ekranu pierwszego uruchomienia nie da się opuścić paskiem okna.
            Input::OpenHistory if self.view != View::Setup => {
                // „Koniec gry” kończy się też na otwarciu „Historia” [D20]: zakończony mecz przestaje
                // być bieżący, więc po powrocie do „Gra” ekran „Teraz” jest w spoczynku.
                let ended = self.view == View::Postgame;
                let effects = self.show(View::History);
                if ended {
                    self.current_game = None;
                    self.postgame_pending = false;
                    self.postgame_after_history = false;
                }
                effects
            }
            Input::CloseHistory if self.view != View::Setup => {
                // Koniec gry, który przyszedł przy otwartej „Historii” z wyłączonym wzbudzaniem:
                // ekran „Koniec gry” czekał i pokazuje się teraz, bez pytań o statystyki drugi raz.
                let pending = self.view == View::History
                    && self.postgame_after_history
                    && self.current_game.is_some();
                self.postgame_after_history = false;
                if pending {
                    self.show(View::Postgame)
                } else {
                    self.show(View::Now)
                }
            }
            Input::OpenHistory | Input::CloseHistory => Vec::new(),
            Input::LanguageChanged => vec![Effect::EmitState],
            // Pierwsze uruchomienie dokończone [D14]. Gdy już było dokończone, nic się nie zmienia.
            // Mecz zakończony w trakcie pierwszego uruchomienia dostaje wtedy należny ekran
            // „Koniec gry” [zgłoszenie 24.4].
            Input::SetupCompleted => {
                if self.view == View::Setup {
                    let pending = self.postgame_pending && self.current_game.is_some();
                    self.postgame_pending = false;
                    self.postgame_after_history = false;
                    if pending {
                        self.view = View::Postgame;
                        vec![Effect::ShowView(View::Postgame)]
                    } else {
                        self.view = View::Now;
                        vec![Effect::EmitState]
                    }
                } else {
                    Vec::new()
                }
            }
            // „Usuń wszystkie dane”: aplikacja wraca do ekranu pierwszego uruchomienia.
            Input::SetupReset => {
                self.view = View::Setup;
                // Baza jest pusta i nowy początek: żaden mecz nie jest bieżący ani zapamiętany —
                // inaczej gra trwająca w chwili resetu nigdy nie wróciłaby na karty [recenzja].
                self.current_game = None;
                self.last_game = None;
                self.game_started = false;
                self.pick_reloads = 0;
                self.roster_reloads = 0;
                self.postgame_pending = false;
                self.postgame_after_history = false;
                self.stats_running = None;
                self.stats_done = false;
                self.outside = None;
                self.announced = None;
                vec![Effect::EmitState]
            }
            // Import ZIP podmienił bazę: pamięć meczów starej bazy znika (supervisor sam zeruje
            // resztę i nie kasuje przywróconej bazy). „Ekran pierwszego uruchomienia” i „Historia”
            // zostają; „Koniec gry” starej bazy ustępuje „Teraz”.
            Input::DatabaseReplaced => self.on_database_replaced(),
            // Supervisor obsługuje to wejście sam (przerywa zadania i wysyła ack); automat
            // nie zmienia stanu.
            Input::RestoreBegin(_) => Vec::new(),
        }
    }

    /// Import ZIP: reset pamięci meczów i ekranu po starej bazie, bez dotykania przywróconej.
    fn on_database_replaced(&mut self) -> Vec<Effect> {
        self.current_game = None;
        self.last_game = None;
        self.game_started = false;
        self.pick_reloads = 0;
        self.roster_reloads = 0;
        self.postgame_pending = false;
        self.postgame_after_history = false;
        self.stats_running = None;
        self.stats_done = false;
        self.outside = None;
        self.announced = None;
        if self.view == View::Postgame {
            self.view = View::Now;
        }
        vec![Effect::EmitState]
    }

    /// Zamyka pamięć poprzedniego meczu: karty, „ostatnio widziany”, statystyki i oczekujący
    /// „Koniec gry” (ekranu pierwszego uruchomienia albo „Historii”). Nowa gra, która nie jest tym
    /// meczem (także gra poza zakresem [D17]), nie może zostawić po nim stanu — inaczej „Teraz”
    /// pokazywałoby skończony mecz jak trwający [#47].
    fn clear_previous_game(&mut self) {
        self.current_game = None;
        self.last_game = None;
        self.game_started = false;
        self.pick_reloads = 0;
        self.roster_reloads = 0;
        self.postgame_pending = false;
        self.postgame_after_history = false;
        self.stats_running = None;
        self.stats_done = false;
    }

    /// Zapamiętuje fazę i mówi, czy się zmieniła.
    fn remember_phase(&mut self, phase: &str) -> bool {
        let changed = self.phase.as_deref() != Some(phase);
        self.phase = Some(phase.to_string());
        changed
    }

    fn show(&mut self, view: View) -> Vec<Effect> {
        if self.view == view {
            return Vec::new();
        }
        self.view = view;
        vec![Effect::ShowView(view)]
    }

    fn on_phase(&mut self, phase: String) -> Vec<Effect> {
        match phase.as_str() {
            // Powtórka i oglądanie nie zmieniają ekranu i niczego nie zapisują, ale faza jest
            // zapamiętana: bez tego automat trzymałby poprzednią (np. InProgress/EndOfGame) i w
            // tle czytał sesję w kółko, a licznik prób rósłby bez końca [recenzja pełna].
            PHASE_REPLAY | PHASE_WATCHING => {
                let changed = self.remember_phase(&phase);
                let mut effects = Vec::new();
                // Powtórka i oglądanie to nie gra bieżąca: rozpoczęty mecz schodzi z kart jak
                // w spoczynku, inaczej zasłaniałby ekran [W-9].
                if self.current_game.is_some_and(|id| id > 0) && self.game_started {
                    self.current_game = None;
                    self.game_started = false;
                    self.postgame_pending = false;
                    self.postgame_after_history = false;
                    // Zamknięty mecz nie jest już „ostatnio widzianym” — gdyby ta sama gra wróciła
                    // jako faza gry (np. fałszywy spoczynek w trakcie meczu), ma znów wejść na ekran
                    // [W-9, recenzja]. Drugi sygnał „znaleziono grę” blokuje `announced`.
                    self.last_game = None;
                    if self.view == View::Postgame {
                        self.view = View::Now;
                        return vec![Effect::ShowView(View::Now)];
                    }
                }
                if changed {
                    effects.push(Effect::EmitState);
                }
                effects
            }

            PHASE_CHAMP_SELECT => {
                let changed = self.remember_phase(&phase);
                let mut effects = Vec::new();
                // Faza nowej gry zdejmuje oczekujący „Koniec gry” starej (otwarta „Historia”,
                // wyłączone wzbudzanie) od razu, choćby sesja nowej gry nadchodziła z opóźnieniem
                // (w ARAM: Chaos kilkanaście sekund) — inaczej zamknięcie „Historii” w tym oknie
                // pokazałoby „Koniec gry” starego meczu [#47].
                if self.postgame_after_history {
                    self.clear_previous_game();
                    effects.push(Effect::EmitState);
                }
                // Bez bieżącego meczu powtórzone zdarzenie fazy nadal czyta sesję: nieudany
                // odczyt wyboru nie może zostać bez odpowiedzi [W-3].
                if changed || self.current_game.is_none() {
                    effects.push(Effect::LoadSession);
                }
                effects
            }

            // „Teraz” bez zmian; sesję czytamy od nowa — także dla znanego meczu, bo klient może
            // właśnie teraz ujawnić drużynę przeciwną. `Reconnect` to faza trwającej gry (klient
            // łączy się ponownie w trakcie meczu) — nie spoczynek i nie unik. Powtórzona ta sama
            // faza nie czyta sesji ponownie: odświeżenia w trakcie gry wywołuje sesja, a duplikat
            // zdarzenia nie może kasować zaplanowanego odczytu [W-3].
            PHASE_GAME_START | PHASE_IN_PROGRESS | PHASE_RECONNECT => {
                let changed = self.remember_phase(&phase);
                let mut effects = Vec::new();
                // Jak w wyborze postaci: faza nowej gry zdejmuje oczekujący „Koniec gry”
                // poprzedniej, zanim przyjdzie sesja nowej [#47].
                if self.postgame_after_history {
                    self.clear_previous_game();
                    effects.push(Effect::EmitState);
                }
                self.game_started = true;
                if changed {
                    effects.push(Effect::LoadSession);
                }
                effects
            }

            PHASE_WAITING_FOR_STATS | PHASE_PRE_END_OF_GAME | PHASE_END_OF_GAME => {
                let changed = self.remember_phase(&phase);
                // Syntetyczny wybór ARAM (ujemny identyfikator) nie jest rozegranym meczem: faza
                // końca bez prawdziwej sesji nie może pokazać „Koniec gry” ani pytać o statystyki
                // ujemnego id — szkielet znika, a sesja końca może przyjść przy zmianie fazy
                // [recenzja 0.2.0..0.2.3].
                if let Some(synthetic) = self.current_game.filter(|id| *id < 0) {
                    self.current_game = None;
                    self.game_started = false;
                    self.stats_running = None;
                    self.stats_done = false;
                    let mut effects = vec![Effect::ForgetGame(synthetic)];
                    if changed {
                        effects.push(Effect::LoadSession);
                    }
                    effects.push(Effect::EmitState);
                    return effects;
                }
                self.game_started = true;
                let effects = self.show_end_of_game();
                // Mecz nigdy nie stał się bieżący [zgłoszenie 9, pkt 13]: sesja powie, czy to
                // mecz do zapisania — czytana raz na zmianę fazy, nie bez końca.
                if effects.is_empty() && changed && self.current_game.is_none() {
                    return vec![Effect::LoadSession];
                }
                effects
            }

            // Lobby, Matchmaking, ReadyCheck, None — spoczynek [D19].
            _ => {
                let lobby_or_queue = is_lobby_phase(&phase);
                let changed = self.remember_phase(&phase);
                // Gra poza zakresem się skończyła: jej napis znika ze stanu.
                let ended = self.outside.take().is_some();
                // Także przy otwartej „Historii”: po jej zamknięciu uniknięty mecz nie może być
                // bieżącym meczem. Syntetyczny wybór ARAM (ujemny identyfikator) znika tu także,
                // gdy `game_started` było ustawione (np. faza GameStart bez realnej sesji) — tego
                // meczu nie da się rozegrać.
                if self
                    .current_game
                    .is_some_and(|id| id < 0 || !self.game_started)
                {
                    // Unik w wyborze postaci: ten mecz się nie odbył — jego szkielet ma zniknąć z bazy.
                    let dodged = self.current_game.take().unwrap_or(0);
                    self.game_started = false;
                    self.stats_running = None;
                    self.stats_done = false;
                    if self.view == View::Postgame {
                        // Ekran „Koniec gry” nie może zostać z nieodbytym meczem.
                        self.view = View::Now;
                        return vec![Effect::ForgetGame(dodged), Effect::ShowView(View::Now)];
                    }
                    return vec![Effect::ForgetGame(dodged), Effect::EmitState];
                }
                // Powrót do spoczynku bez złapanego końca gry (np. pominięty `PreEndOfGame`/`EndOfGame`)
                // zamyka rozpoczęty mecz: inaczej stare karty wisiałyby na „Teraz” i zasłaniały
                // lobby/kolejkę [W-9]. Szkielet zostaje w bazie, a pytania o statystyki mogą biec
                // dalej w tle.
                if self.current_game.is_some_and(|id| id > 0) && self.game_started {
                    self.current_game = None;
                    self.game_started = false;
                    self.postgame_pending = false;
                    self.postgame_after_history = false;
                    // Jak przy `Replay`/`Watching`: zamknięty mecz nie jest „ostatnio widziany”,
                    // żeby ta sama gra wracająca jako faza gry znów pokazała karty [W-9, recenzja].
                    self.last_game = None;
                    if self.view == View::Postgame {
                        self.view = View::Now;
                        return vec![Effect::ShowView(View::Now)];
                    }
                    return vec![Effect::EmitState];
                }
                // Wejście do lobby albo kolejki kończy ekran „Koniec gry” [zgłoszenie 9, pkt 9;
                // zgłoszenie 22]: użytkownik gra dalej, a zakończony mecz przestaje być bieżący —
                // nie może pokazać się na „Teraz” jak trwający. Zapytania o jego statystyki biegną
                // dalej w tle.
                if lobby_or_queue {
                    if self.view == View::Setup {
                        // Kolejka przerwała czekanie na dokończenie pierwszego uruchomienia:
                        // „Koniec gry” starego meczu nie wyskoczy już po nim.
                        self.postgame_pending = false;
                        self.postgame_after_history = false;
                    }
                    let left = self.leave_postgame();
                    if !left.is_empty() {
                        return left;
                    }
                }
                // Zmiana fazy w spoczynku też dociera do interfejsu: po wyjściu z kolejki ekran
                // wraca do „Czekam na rozpoczęcie gry”, a po grze poza zakresem znika jej napis.
                if changed || ended {
                    vec![Effect::EmitState]
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn on_session(&mut self, session: GameflowSession) -> Vec<Effect> {
        // Odczyt sesji, który zaczął się przed unikiem albo powrotem do lobby, może dojść po nim
        // z przestarzałą fazą: ostatnia faza maszyny mówi wtedy, że gry nie ma. Sesja spoza gry
        // (stare lobby z identyfikatorem poprzedniego meczu) nie rozpoczyna meczu.
        if !self.phase.as_deref().is_some_and(is_in_game_phase) || !is_in_game_phase(&session.phase)
        {
            return Vec::new();
        }
        // Mecz poza zakresem [D17] — trening, mecz bez innych graczy, TFT: nic z niego nie jest
        // zapisywane, ale ekran „Teraz” mówi o nim zamiast czekać na grę [zgłoszenie 9, pkt 2];
        // kończy też „Koniec gry” i pamięć poprzedniego meczu, jak każdy nowy mecz.
        if let Some(outside) = outside_of(&session) {
            let mut effects = Vec::new();
            let game_id = session.game_data.game_id;
            if self.current_game == Some(game_id) {
                // Szkielet tego meczu z pierwszego odczytu (puste listy graczy): mecz jest poza
                // zakresem, więc szkielet ma zniknąć i przestać być bieżącym meczem.
                effects.push(Effect::ForgetGame(game_id));
            }
            // Gra poza zakresem to nowy mecz: oczekujący „Koniec gry” poprzedniej gry przepada,
            // a jej stan (karty, „ostatnio widziany”, statystyki) schodzi od razu — inaczej po
            // zamknięciu „Historii” „Teraz” pokazywałoby skończony mecz jak trwający [#47].
            let postgame = self.view == View::Postgame;
            let had_game = postgame
                || self.current_game.is_some()
                || self.postgame_pending
                || self.postgame_after_history
                || self.stats_running.is_some()
                || self.stats_done;
            if postgame {
                self.view = View::Now;
                effects.push(Effect::ShowView(View::Now));
            }
            self.clear_previous_game();
            if had_game && !postgame {
                effects.push(Effect::EmitState);
            }
            if self.outside != Some(outside) {
                self.outside = Some(outside);
                if !effects.contains(&Effect::EmitState) {
                    effects.push(Effect::EmitState);
                }
            }
            return effects;
        }
        if !is_recorded_game(&session) {
            return Vec::new();
        }
        let game_id = session.game_data.game_id;

        if self.last_game == Some(game_id) {
            // Ten sam mecz: odśwież dane (postacie), ale nie zapisuj drugi raz.
            let mut effects = Vec::new();
            if self.current_game == Some(game_id) {
                if is_end_phase(&session.phase) {
                    // Koniec gry zgłoszony przez sesję: faza u klienta zmieniła się, zanim mecz
                    // stał się bieżący, i ta zmiana nie wróci [zgłoszenie 9, pkt 13].
                    effects.extend(self.show_end_of_game());
                } else if session.phase == PHASE_CHAMP_SELECT {
                    // Wybór postaci trwa: sesja zmienia się (postacie, zamiany). Twardy limit
                    // odczytów trzyma wybór w budżecie żądań do klienta; ma go osobno od
                    // dociągania składu, żeby wybór nie wyczerpał limitu po starcie gry [W-10].
                    if self.pick_reloads < ROSTER_RELOAD_CAP {
                        self.pick_reloads += 1;
                        effects.push(Effect::LoadSession);
                    }
                } else if self.phase.as_deref().is_some_and(is_end_phase)
                    && self.stats_running != Some(game_id)
                    && !self.stats_done
                {
                    // Klient zgłosił już koniec gry, a sesja jeszcze mówi o grze trwającej, i koniec
                    // nie został jeszcze pokazany: ten odczyt jest przestarzały — czytamy dalej, aż
                    // sesja nadgoni albo skończy się limit odczytów. Gdy ekran „Koniec gry” już
                    // jest, nie ma czego czytać.
                    if self.roster_reloads < ROSTER_RELOAD_CAP {
                        self.roster_reloads += 1;
                        effects.push(Effect::LoadSession);
                    } else {
                        // Limit się skończył, a sesja nadal nie wie o końcu gry: koniec jest znany
                        // z fazy, więc karty ustępują „Koniec gry” zamiast zostać do następnej gry.
                        effects.extend(self.show_end_of_game());
                    }
                } else if is_in_game_phase(&session.phase)
                    && !roster_known(&session)
                    && self.roster_reloads < ROSTER_RELOAD_CAP
                {
                    // Po końcu wyboru postaci skład bywa niepełny: czytamy dalej, aż obie drużyny
                    // się pojawią albo skończy się limit odczytów.
                    self.roster_reloads += 1;
                    effects.push(Effect::LoadSession);
                }
                effects.push(Effect::EmitState);
            }
            return effects;
        }

        // Prawdziwy mecz zastępujący syntetyczny wybór ARAM to wciąż ten sam mecz dla gracza:
        // sygnał „znaleziono grę” poszedł już przy wyborze, drugi raz wybudziłby okno [recenzja].
        let replaced_synthetic = self.current_game.is_some_and(|id| id < 0);
        self.last_game = Some(game_id);
        self.current_game = Some(game_id);
        self.pick_reloads = 0;
        self.roster_reloads = 0;
        self.postgame_pending = false;
        self.postgame_after_history = false;
        self.stats_running = None;
        self.stats_done = false;
        self.outside = None;
        // Sesja w fazach gry opisuje mecz trwający (także `Reconnect`); tylko wybór postaci
        // jest fazą przed rozpoczęciem meczu.
        self.game_started = session.phase != PHASE_CHAMP_SELECT;
        // O zakończeniu meczu mówi tylko faza jego sesji: faza automatu może być końcem
        // *poprzedniej* gry, gdy sesja nowej wyprzedza zmianę fazy u klienta. Faza automatu zostaje
        // tylko wtedy, gdy już mówi o końcu, a sesja jeszcze nie — wtedy sesja jest czytana dalej.
        let caught_up = !self.phase.as_deref().is_some_and(is_end_phase);
        if caught_up {
            self.phase = Some(session.phase.clone());
        }

        let mut effects = vec![Effect::SaveSkeleton(game_id)];
        if is_end_phase(&session.phase) {
            // Koniec meczu, którego program nie widział od początku [zgłoszenie 9, pkt 13]: ekran
            // „Koniec gry” jak po meczu śledzonym od startu, tylko bez sygnału „znaleziono grę” —
            // gra już się skończyła. Z otwartej „Historii” przy włączonym wzbudzaniu zastępuje
            // ją jak każdy koniec meczu [D20]; bez wzbudzania „Historia” zostaje, a „Koniec gry”
            // czeka na jej zamknięcie (`show_end_of_game`).
            effects.extend(self.show_end_of_game());
            return effects;
        }
        // Sygnał „znaleziono grę” tylko raz na mecz: po powrocie klienta w trakcie gry ten sam
        // mecz wraca na ekran bez drugiego mignięcia czy wybudzenia okna. Bez sygnału jest też
        // mecz, którego sesja pozostaje w tyle za końcem gry podanym przez fazą: gra już się
        // skończyła, nie ma czego sygnalizować. Sesja „ChampSelect” to natomiast zawsze nowa
        // gra, która wyprzedziła zmianę fazy — sygnał jak zwykle.
        let lagging_end = !caught_up && session.phase != PHASE_CHAMP_SELECT;
        let signal_new_game =
            self.announced != Some(game_id) && !lagging_end && !replaced_synthetic;
        self.announced = Some(game_id);
        let staying_in_history =
            self.view == View::History && !self.wake_on_game.load(Ordering::Relaxed);
        if self.view == View::Setup {
            // Start aplikacji w trakcie gry: mecz jest zapisywany, ale ekran pierwszego uruchomienia
            // zostaje aż do jego dokończenia.
            effects.push(Effect::EmitState);
        } else if staying_in_history {
            // Bez pokazywania okna otwarta „Historia” zostaje: mecz tylko mignie przyciskiem okna.
            // „Gra” otwarta ręcznie pokazuje go jak zwykle.
            if signal_new_game {
                effects.push(Effect::GameFound);
            }
            effects.push(Effect::EmitState);
        } else {
            self.view = View::Now;
            effects.push(Effect::ShowView(View::Now));
            if signal_new_game {
                effects.push(Effect::GameFound);
            }
        }
        // W wyborze postaci dane się zmieniają — supervisor dociąga sesję ponownie (pierwszy
        // odczyt nowego meczu; dalsze odświeżenia liczy `pick_reloads` / `roster_reloads`).
        if session.phase == PHASE_CHAMP_SELECT || lagging_end {
            // Także gdy sesja nie wie jeszcze o końcu gry, który klient już zgłosił: czytamy dalej.
            effects.push(Effect::LoadSession);
        }
        effects
    }

    /// Klienta nie ma od dwóch tyknięć [zgłoszenie 9, pkt 15]: karty meczu i „Koniec gry” nie mogą
    /// zostać na ekranie — ustępują ekranowi stanu („Klient League nie jest uruchomiony”).
    /// „Historia” i ekran pierwszego uruchomienia zostają.
    fn on_client_absent(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        // Zamknięcie klienta w wyborze postaci to unik (a awaria w tym czasie — też): szkielet
        // meczu, który się nie odbył, znika z bazy jak przy każdym uniku [zgłoszenie 6, pkt 16].
        // Syntetyczny wybór ARAM (ujemny identyfikator) znika tak samo także po fazie GameStart
        // bez realnej sesji — tego meczu nie da się rozegrać.
        if let Some(dodged) = self.current_game.filter(|id| *id < 0 || !self.game_started) {
            effects.push(Effect::ForgetGame(dodged));
        }
        let had_game = self.current_game.take().is_some();
        // Po powrocie klienta ten sam mecz jest czytany jak nowy i wraca na ekran; przed drugim
        // sygnałem „znaleziono grę” pilnuje `announced`.
        self.last_game = None;
        self.game_started = false;
        self.postgame_pending = false;
        self.postgame_after_history = false;
        self.stats_running = None;
        self.stats_done = false;
        self.pick_reloads = 0;
        self.roster_reloads = 0;
        if self.view == View::Postgame {
            // Samo przejście na „Teraz” wysyła stan (bez meczu): karty „Koniec gry” znikają.
            self.view = View::Now;
            effects.push(Effect::ShowView(View::Now));
        } else if had_game {
            // Karty meczu na „Teraz” znikają ze stanem bez bieżącego meczu.
            effects.push(Effect::EmitState);
        }
        effects
    }

    /// Ekran „Koniec gry” kończy się bez nowej gry [D20; zgłoszenie 9, pkt 8 i 9 — wejście do
    /// kolejki, czas bezczynności]: zakończony mecz przestaje być bieżący, więc „Teraz” jest
    /// w spoczynku, a nie z kartami skończonej gry. Zapytania o jego statystyki biegną dalej
    /// w tle. Pusty wynik, gdy tego ekranu nie ma.
    fn leave_postgame(&mut self) -> Vec<Effect> {
        if self.view != View::Postgame {
            return Vec::new();
        }
        self.view = View::Now;
        self.postgame_pending = false;
        self.postgame_after_history = false;
        // Syntetyczny wybór ARAM nie może zostać w bazie po zejściu z ekranu.
        let synthetic = self.current_game.take().filter(|id| *id < 0);
        let mut effects = Vec::new();
        if let Some(id) = synthetic {
            effects.push(Effect::ForgetGame(id));
        }
        effects.push(Effect::ShowView(View::Now));
        effects
    }

    /// Ekran „Koniec gry” bieżącego meczu i uruchamianie pytań o statystyki — raz na mecz.
    /// Pusty wynik: żaden mecz nie jest bieżący albo pytania już biegną albo się skończyły.
    fn show_end_of_game(&mut self) -> Vec<Effect> {
        let Some(game_id) = self.current_game else {
            return Vec::new();
        };
        // Syntetyczny wybór ARAM nie jest rozegranym meczem — bez ekranu i bez pytań o stats.
        if game_id < 0 {
            return Vec::new();
        }
        if self.stats_running == Some(game_id) || self.stats_done {
            return Vec::new();
        }
        self.stats_running = Some(game_id);
        // Mecz, który doczekał ekranu „Koniec gry”, jest rozegrany — także gdy jego koniec
        // zgłosiła sesja bez wejścia fazy gry: zniknięcie klienta nie usuwa go jak uniku.
        self.game_started = true;
        // Ekran pierwszego uruchomienia zostaje: statystyki są zbierane w tle, a ekran „Koniec
        // gry” pokaże się po dokończeniu pierwszego uruchomienia (`SetupCompleted`).
        if self.view == View::Setup {
            self.postgame_pending = true;
            self.postgame_after_history = false;
            return vec![Effect::StartStats(game_id)];
        }
        // Otwarta „Historia” przy wyłączonym „Pokaż okno aplikacji po wykryciu gry” zostaje:
        // statystyki liczą się w tle, a „Koniec gry” pokaże się po zamknięciu „Historii”
        // (`CloseHistory`). Przy włączonym wzbudzaniu ekran zmienia się jak dotąd.
        if self.view == View::History && !self.wake_on_game.load(Ordering::Relaxed) {
            self.postgame_after_history = true;
            return vec![Effect::StartStats(game_id)];
        }
        self.postgame_after_history = false;
        self.view = View::Postgame;
        vec![
            Effect::ShowView(View::Postgame),
            Effect::StartStats(game_id),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcu::raw::{GameflowGameData, QueueInfo, TeamPlayer};

    fn member(puuid: &str) -> TeamPlayer {
        TeamPlayer {
            puuid: puuid.into(),
            summoner_id: 1,
            champion_id: 4,
        }
    }

    fn session(phase: &str, game_id: i64) -> Input {
        Input::Session(Box::new(GameflowSession {
            phase: phase.into(),
            game_data: GameflowGameData {
                game_id,
                game_mode: String::new(),
                queue: QueueInfo {
                    id: 450,
                    description: "ARAM".into(),
                    map_id: 11,
                },
                team_one: vec![member("ja"), member("a")],
                team_two: vec![member("b"), member("c")],
            },
        }))
    }

    /// Automat, w którym mecz 1 trwa: zapisany szkielet, ekran „Teraz”.
    fn in_game() -> Machine {
        let mut machine = Machine::new(true);
        assert_eq!(
            machine.step(Input::Phase("ChampSelect".into())),
            [Effect::LoadSession]
        );
        machine.step(session("ChampSelect", 1));
        assert_eq!(machine.step(Input::SkeletonSaved(1)), [Effect::EmitState]);
        machine
    }

    fn finished_game() -> Machine {
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));
        machine.step(Input::Phase("InProgress".into()));
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::ShowView(View::Postgame), Effect::StartStats(1)]
        );
        machine
    }

    /// Sesja meczu o podanym trybie gry, kolejce, mapie i składzie pierwszej listy.
    fn game(
        phase: &str,
        game_mode: &str,
        queue_id: i64,
        map_id: i64,
        team_one: Vec<TeamPlayer>,
    ) -> Input {
        Input::Session(Box::new(GameflowSession {
            phase: phase.into(),
            game_data: GameflowGameData {
                game_id: 7,
                game_mode: game_mode.into(),
                queue: QueueInfo {
                    id: queue_id,
                    description: String::new(),
                    map_id,
                },
                team_one,
                team_two: Vec::new(),
            },
        }))
    }

    #[test]
    fn a_game_outside_scope_is_named_on_the_idle_screen() {
        // Zgłoszenie 9, pkt 2: trening, mecz bez innych graczy i TFT nie są zapisywane [D17],
        // ale ekran „Teraz” mówi o tym zamiast „Czekam na rozpoczęcie gry”.
        for (game_mode, queue_id, map_id, expected) in [
            ("PRACTICETOOL", 4000, 11, Some(Outside::Training)),
            ("CLASSIC", 0, 11, Some(Outside::Alone)),
            ("CLASSIC", 1090, 22, Some(Outside::Tft)),
        ] {
            let mut machine = Machine::new(true);
            machine.step(Input::Phase("ChampSelect".into()));

            let effects = machine.step(game(
                "ChampSelect",
                game_mode,
                queue_id,
                map_id,
                vec![member("ja")],
            ));

            assert_eq!(
                effects,
                [Effect::EmitState],
                "{game_mode}, kolejka {queue_id}"
            );
            assert_eq!(machine.outside(), expected);
            assert_eq!(machine.view(), View::Now);
            assert!(machine.current_game().is_none());
            // Kolejny odczyt tej samej gry w innej fazie gry: stan bez zmian.
            machine.step(Input::Phase("InProgress".into()));
            assert!(
                machine
                    .step(game(
                        "InProgress",
                        game_mode,
                        queue_id,
                        map_id,
                        vec![member("ja")]
                    ))
                    .is_empty()
            );
            assert_eq!(machine.outside(), expected);

            // Koniec takiej gry: napis znika.
            assert_eq!(
                machine.step(Input::Phase("Lobby".into())),
                [Effect::EmitState]
            );
            assert_eq!(machine.outside(), None);
        }
    }

    #[test]
    fn a_game_outside_scope_ends_the_postgame_screen() {
        let mut machine = finished_game();

        let effects = machine.step(game(
            "ChampSelect",
            "PRACTICETOOL",
            4000,
            11,
            vec![member("ja")],
        ));

        assert_eq!(show_views(&effects), [View::Now]);
        assert!(effects.contains(&Effect::EmitState));
        assert_eq!(machine.outside(), Some(Outside::Training));
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn a_game_that_turns_out_to_be_outside_scope_forgets_its_skeleton() {
        // Pierwszy odczyt sesji miał puste listy (szkielet zapisany), kolejny — samego użytkownika:
        // mecz jest poza zakresem, więc jego szkielet ma zniknąć i przestać być bieżącym meczem.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        machine.step(game("ChampSelect", "CLASSIC", 0, 11, Vec::new()));
        assert!(machine.current_game().is_some());

        let effects = machine.step(game("ChampSelect", "CLASSIC", 0, 11, vec![member("ja")]));

        assert!(effects.contains(&Effect::ForgetGame(7)), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.outside(), Some(Outside::Alone));
    }

    #[test]
    fn recorded_games_are_not_outside_scope() {
        // Arena (wszyscy w jednej liście), normalny mecz i mecz z pustymi listami są zapisywane.
        for (game_mode, queue_id, map_id, team_one) in [
            (
                "CHERRY",
                1700,
                30,
                vec![member("ja"), member("a"), member("b")],
            ),
            ("KIWI", 450, 12, vec![member("ja"), member("a")]),
            ("CLASSIC", 420, 11, Vec::new()),
        ] {
            let mut machine = Machine::new(true);
            machine.step(Input::Phase("ChampSelect".into()));

            machine.step(game("ChampSelect", game_mode, queue_id, map_id, team_one));

            assert_eq!(machine.outside(), None, "{game_mode}");
            assert!(machine.current_game().is_some(), "{game_mode}");
        }
    }

    fn show_views(effects: &[Effect]) -> Vec<View> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::ShowView(view) => Some(*view),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn session_in_lobby_with_old_game_id_saves_nothing() {
        let mut machine = finished_game();

        let effects = machine.step(session("Lobby", 1));

        assert!(!effects.contains(&Effect::SaveSkeleton(1)));
        assert!(show_views(&effects).is_empty());
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn new_game_in_champ_select_shows_now_and_saves_skeleton() {
        let mut machine = finished_game();

        let effects = machine.step(session("ChampSelect", 2));

        assert!(effects.contains(&Effect::ShowView(View::Now)));
        assert!(effects.contains(&Effect::GameFound));
        assert!(effects.contains(&Effect::SaveSkeleton(2)));
        assert!(effects.contains(&Effect::LoadSession));
        assert_eq!(machine.view(), View::Now);
    }

    /// Automat z meczem 1 w toku i z ustawieniem „Pokaż okno aplikacji po wykryciu gry”.
    fn in_game_waking(wake: bool) -> Machine {
        let mut machine = in_game();
        machine.wake_on_game = Arc::new(AtomicBool::new(wake));
        machine
    }

    #[test]
    fn a_new_game_leaves_the_history_open_unless_waking_is_on() {
        // Pokazywanie okna wyłączone: otwarta „Historia” zostaje, mecz tylko sygnalizuje przyciskiem.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);

        let effects = machine.step(session("ChampSelect", 2));

        assert!(effects.contains(&Effect::GameFound));
        assert!(!effects.contains(&Effect::ShowView(View::Now)));
        assert_eq!(machine.view(), View::History);
        assert_eq!(machine.current_game(), Some(2));
        // „Gra” otwarta ręcznie pokazuje ten mecz.
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );

        // Pokazywanie okna włączone: jak dotąd — nowy mecz przestawia ekran na „Teraz”.
        let mut machine = in_game_waking(true);
        machine.step(Input::OpenHistory);

        let effects = machine.step(session("ChampSelect", 2));

        assert!(effects.contains(&Effect::ShowView(View::Now)));
        assert!(effects.contains(&Effect::GameFound));
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn the_waking_setting_is_read_when_the_game_comes() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut machine = in_game();
        machine.wake_on_game = flag.clone();
        machine.step(Input::OpenHistory);
        // Ustawienie zmienione po otwarciu „Historii” działa przy najbliższym meczu.
        flag.store(true, Ordering::Relaxed);

        machine.step(session("ChampSelect", 2));

        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn without_waking_the_end_of_game_waits_in_history_until_it_is_closed() {
        // Wyłączone „Pokaż okno aplikacji po wykryciu gry”: otwarta „Historia” zostaje, statystyki
        // liczą się w tle, a „Koniec gry” pokazuje się dopiero po zamknięciu „Historii”.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);

        let effects = machine.step(Input::Phase("EndOfGame".into()));

        assert_eq!(effects, [Effect::StartStats(1)]);
        assert_eq!(machine.view(), View::History);
        assert_eq!(machine.current_game(), Some(1));
        // Powtórzona faza końca nie zmienia ekranu ani nie uruchamia pytań drugi raz.
        assert!(machine.step(Input::Phase("EndOfGame".into())).is_empty());
        assert_eq!(machine.view(), View::History);

        // Zamknięcie Historii pokazuje „Koniec gry” bez drugiego uruchomienia statystyk.
        let effects = machine.step(Input::CloseHistory);
        assert_eq!(effects, [Effect::ShowView(View::Postgame)]);
        assert_eq!(machine.view(), View::Postgame);

        // Ponowne otwarcie Historii z „Koniec gry” zamyka mecz jak zwykle.
        assert_eq!(
            machine.step(Input::OpenHistory),
            [Effect::ShowView(View::History)]
        );
        assert_eq!(machine.current_game(), None);
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );
    }

    #[test]
    fn an_ended_game_found_in_history_without_waking_waits_for_history_to_close() {
        // Koniec meczu przyjęty dopiero z sesji (faza końca bez meczu bieżącego), przy otwartej
        // „Historii” i wyłączonym wzbudzaniu.
        let mut machine = Machine::new(true);
        machine.wake_on_game = Arc::new(AtomicBool::new(false));
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::LoadSession]
        );

        let effects = machine.step(session("EndOfGame", 7));

        assert_eq!(effects, [Effect::SaveSkeleton(7), Effect::StartStats(7)]);
        assert!(!show_views(&effects).contains(&View::Postgame));
        assert_eq!(machine.view(), View::History);
        assert_eq!(machine.current_game(), Some(7));
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Postgame)]
        );
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn with_waking_on_the_end_of_game_still_replaces_history() {
        let mut machine = in_game_waking(true);
        machine.step(Input::OpenHistory);

        let effects = machine.step(Input::Phase("EndOfGame".into()));

        assert_eq!(
            effects,
            [Effect::ShowView(View::Postgame), Effect::StartStats(1)]
        );
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn stats_done_and_failed_while_history_waits_keep_the_deferred_postgame() {
        // Sukces statystyk w tle nie zmienia ekranu i nie odbiera „Koniec gry” po zamknięciu Historii.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(1)]
        );

        assert_eq!(machine.step(Input::FullMatchSaved(1)), [Effect::EmitState]);
        assert_eq!(machine.view(), View::History);
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Postgame)]
        );
        assert_eq!(machine.view(), View::Postgame);

        // Nieudane statystyki: uzupełnianie braków w tle, ekran nadal czeka na zamknięcie Historii.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(1)]
        );

        assert_eq!(
            machine.step(Input::StatsFailed(1)),
            [Effect::StartBackfill, Effect::EmitState]
        );
        assert_eq!(machine.view(), View::History);
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Postgame)]
        );
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn a_new_game_or_lost_client_drops_the_deferred_postgame_in_history() {
        // Nowy mecz w otwartej Historii zamyka stary „Koniec gry”: po zamknięciu Historii widać „Gra”.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(1)]
        );

        let effects = machine.step(session("ChampSelect", 2));

        assert!(effects.contains(&Effect::GameFound), "{effects:?}");
        assert!(!effects.contains(&Effect::ShowView(View::Postgame)));
        assert_eq!(machine.view(), View::History);
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );
        assert_eq!(machine.view(), View::Now);

        // Zniknięcie klienta czyści oczekujący „Koniec gry”.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(1)]
        );
        machine.step(Input::ClientGone);
        let effects = machine.step(Input::ClientAbsent);
        assert!(show_views(&effects).is_empty(), "{effects:?}");
        assert_eq!(machine.view(), View::History);
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );

        // Reset danych czyści oczekujący „Koniec gry” i wraca na pierwsze uruchomienie.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(1)]
        );
        machine.step(Input::SetupReset);
        assert_eq!(machine.view(), View::Setup);
        assert_eq!(machine.step(Input::SetupCompleted), [Effect::EmitState]);
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn an_outside_game_in_history_drops_the_deferred_postgame_and_the_old_game() {
        // #47 MED-2: koniec gry przy otwartej „Historii” (wzbudzanie wyłączone) zostawia
        // oczekujący „Koniec gry”, a potem przychodzi sesja gry poza zakresem: poprzedni mecz nie
        // może zostać bieżący, bo po zamknięciu „Historii” „Teraz” pokazywałoby jego karty jak
        // trwające, a `inProgressGameId` byłby zły.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(1)]
        );
        assert!(machine.postgame_after_history);

        let effects = machine.step(game(
            "InProgress",
            "PRACTICETOOL",
            4000,
            11,
            vec![member("ja")],
        ));

        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
        assert!(!effects.contains(&Effect::ShowView(View::Postgame)));
        assert_eq!(machine.view(), View::History);
        assert!(!machine.postgame_after_history);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.last_game(), None);
        assert_eq!(machine.outside(), Some(Outside::Training));
        // „Koniec gry” starego meczu nie wraca po zamknięciu Historii — „Teraz” jest w spoczynku.
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );
        assert_eq!(machine.view(), View::Now);
        assert_eq!(machine.current_game(), None);
    }

    #[test]
    fn an_outside_game_with_the_current_id_forgets_its_skeleton_and_drops_the_deferred_postgame() {
        // #47 MED-2: gra poza zakresem z tym samym identyfikatorem co zakończony mecz w Historii
        // (np. odczyt ujawnił TFT) — szkielet tego meczu znika z bazy, a stan poprzedniego meczu
        // też jest kasowany.
        let mut machine = in_game_waking(false);
        machine.step(Input::OpenHistory);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(1)]
        );

        let Input::Session(mut tft) = session("InProgress", 1) else {
            unreachable!()
        };
        tft.game_data.queue.map_id = crate::matches::TFT_MAP_ID;
        let effects = machine.step(Input::Session(tft));

        assert!(effects.contains(&Effect::ForgetGame(1)), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
        assert!(!effects.contains(&Effect::ShowView(View::Postgame)));
        assert_eq!(machine.view(), View::History);
        assert!(!machine.postgame_after_history);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.last_game(), None);
        assert_eq!(machine.outside(), Some(Outside::Tft));
        assert!(machine.step(Input::FullMatchSaved(1)).is_empty());
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn a_new_game_phase_in_history_drops_the_deferred_postgame_before_its_session() {
        // #47 MED-3: po końcu gry w otwartej „Historii” (wzbudzanie wyłączone) sama faza nowej gry
        // — bez sesji, która w ARAM: Chaos potrafi przyjść kilkanaście sekund później — musi
        // zdjąć oczekujący „Koniec gry” starego meczu. Inaczej zamknięcie „Historii” w tym oknie
        // pokazałoby „Koniec gry” starego meczu, a sesja nowej gry zrobiłaby skok na „Teraz”.
        for phase in ["ChampSelect", "GameStart", "InProgress", "Reconnect"] {
            let mut machine = in_game_waking(false);
            machine.step(Input::OpenHistory);
            assert_eq!(
                machine.step(Input::Phase("EndOfGame".into())),
                [Effect::StartStats(1)]
            );
            assert!(machine.postgame_after_history, "{phase}");

            let effects = machine.step(Input::Phase(phase.into()));

            assert_eq!(
                effects,
                [Effect::EmitState, Effect::LoadSession],
                "{phase}: {effects:?}"
            );
            assert!(!effects.contains(&Effect::ShowView(View::Postgame)));
            assert_eq!(machine.view(), View::History, "{phase}");
            assert!(!machine.postgame_after_history, "{phase}");
            assert_eq!(machine.current_game(), None, "{phase}");
            assert_eq!(machine.last_game(), None, "{phase}");
            assert_eq!(
                machine.step(Input::CloseHistory),
                [Effect::ShowView(View::Now)],
                "{phase}"
            );
            assert_eq!(machine.view(), View::Now, "{phase}");
        }
    }

    #[test]
    fn without_waking_a_new_game_still_takes_over_other_screens() {
        // Chroniona jest tylko „Historia”: z „Teraz” i z „Koniec gry” nowy mecz pokazuje się jak dotąd.
        let mut machine = in_game_waking(false);
        machine.step(Input::Phase("EndOfGame".into()));
        assert_eq!(machine.view(), View::Postgame);

        let effects = machine.step(session("ChampSelect", 2));

        assert!(effects.contains(&Effect::ShowView(View::Now)));
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn end_of_game_shows_postgame_and_starts_stats() {
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));

        let effects = machine.step(Input::Phase("EndOfGame".into()));

        assert!(effects.contains(&Effect::ShowView(View::Postgame)));
        assert!(effects.contains(&Effect::StartStats(1)));
        assert_eq!(machine.view(), View::Postgame);
        // Powtórzone powiadomienie o tej samej fazie nie uruchamia pytań drugi raz.
        assert!(
            !machine
                .step(Input::Phase("EndOfGame".into()))
                .contains(&Effect::StartStats(1))
        );
    }

    #[test]
    fn end_of_a_game_that_never_became_current_reads_the_session_once_per_phase() {
        // Zgłoszenie 9, pkt 13: mecz nigdy nie stał się bieżący (odczyty sesji w trakcie gry się
        // nie udały albo program połączył się dopiero po grze). Koniec gry czyta sesję — raz na
        // zmianę fazy, nie bez końca.
        let mut machine = Machine::new(true);

        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::LoadSession]
        );
        assert!(machine.step(Input::Phase("EndOfGame".into())).is_empty());
        assert_eq!(
            machine.step(Input::Phase("WaitingForStats".into())),
            [Effect::LoadSession]
        );
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::LoadSession]
        );
        assert_eq!(machine.view(), View::Now);
        assert!(machine.current_game().is_none());
    }

    #[test]
    fn an_ended_game_is_adopted_from_the_session_without_announcing_a_new_game() {
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("EndOfGame".into()));

        let effects = machine.step(session("EndOfGame", 7));

        assert!(effects.contains(&Effect::SaveSkeleton(7)), "{effects:?}");
        assert_eq!(show_views(&effects), [View::Postgame]);
        assert!(effects.contains(&Effect::StartStats(7)), "{effects:?}");
        // Gra już się skończyła: nie ma czego ogłaszać ani czego dociągać w składzie.
        assert!(!effects.contains(&Effect::GameFound), "{effects:?}");
        assert!(!effects.contains(&Effect::LoadSession), "{effects:?}");
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(machine.current_game(), Some(7));
        assert_eq!(machine.phase(), Some("EndOfGame"));
        // Powtórzona faza końca nie uruchamia pytań drugi raz.
        assert!(machine.step(Input::Phase("EndOfGame".into())).is_empty());
    }

    #[test]
    fn an_ended_game_found_while_waiting_for_stats_is_shown_as_ended() {
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("WaitingForStats".into()));

        let effects = machine.step(session("WaitingForStats", 7));

        assert_eq!(show_views(&effects), [View::Postgame]);
        assert!(effects.contains(&Effect::StartStats(7)), "{effects:?}");
        assert!(!effects.contains(&Effect::GameFound), "{effects:?}");
        assert_eq!(machine.phase(), Some("WaitingForStats"));
    }

    #[test]
    fn a_game_whose_end_came_from_the_session_counts_as_played() {
        // Koniec zgłoszony przez sesję meczu przyjętego w wyborze postaci (bez wejścia fazy gry):
        // mecz jest rozegrany, więc zniknięcie klienta nie usuwa go z bazy jak uniku
        // (uwaga recenzenta — inaczej przepadałby z notatkami).
        let mut machine = in_game();
        let effects = machine.step(session("EndOfGame", 1));
        assert!(effects.contains(&Effect::StartStats(1)), "{effects:?}");

        machine.step(Input::ClientGone);
        let effects = machine.step(Input::ClientAbsent);

        assert!(!effects.contains(&Effect::ForgetGame(1)), "{effects:?}");
        assert_eq!(show_views(&effects), [View::Now]);
    }

    #[test]
    fn an_ended_game_during_the_first_run_keeps_the_setup_screen() {
        let mut machine = Machine::new(false);
        machine.step(Input::Phase("EndOfGame".into()));

        let effects = machine.step(session("EndOfGame", 7));

        assert!(show_views(&effects).is_empty(), "{effects:?}");
        assert!(effects.contains(&Effect::StartStats(7)), "{effects:?}");
        assert_eq!(machine.view(), View::Setup);
    }

    #[test]
    fn an_ended_game_shows_the_postgame_screen_also_from_history() {
        // Jak koniec meczu widzianego od początku [D20]: przy włączonym wzbudzaniu (domyślnym
        // w `Machine::new`) „Koniec gry” zastępuje otwartą „Historię”. Przy wyłączonym wzbudzaniu
        // „Historia” zostaje do zamknięcia (osobny test).
        let mut machine = Machine::new(true);
        machine.step(Input::OpenHistory);
        machine.step(Input::Phase("EndOfGame".into()));

        let effects = machine.step(session("EndOfGame", 7));

        assert_eq!(show_views(&effects), [View::Postgame]);
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn a_session_that_lags_behind_the_end_of_game_is_read_again_without_a_game_signal() {
        // Klient zgłosił już koniec gry, a jego sesja jeszcze mówi o grze trwającej: mecz staje
        // się bieżący (karty) i sesja jest czytana ponownie w limicie.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("EndOfGame".into()));
        let Input::Session(lagging) = session("InProgress", 7) else {
            unreachable!()
        };

        let effects = machine.step(Input::Session(lagging.clone()));

        assert!(effects.contains(&Effect::SaveSkeleton(7)), "{effects:?}");
        assert_eq!(show_views(&effects), [View::Now]);
        assert!(effects.contains(&Effect::LoadSession), "{effects:?}");
        // Gra już się skończyła według fazy: sygnał „znaleziono grę” (mignięcie okna, a przy
        // pokazywaniu okna jego podniesienie) nie ma prawa paść (uwaga recenzenta).
        assert!(!effects.contains(&Effect::GameFound), "{effects:?}");
        assert_eq!(machine.phase(), Some("EndOfGame"));
        assert_eq!(machine.view(), View::Now);

        // Odczyty sesji, która nie nadgania, są liczone jak odczyty składu — i ustają po limicie.
        let mut reloads = 0;
        for _ in 0..ROSTER_RELOAD_CAP {
            reloads += usize::from(
                machine
                    .step(Input::Session(lagging.clone()))
                    .contains(&Effect::LoadSession),
            );
        }
        assert_eq!(reloads, usize::from(ROSTER_RELOAD_CAP));

        // Sesja nadgoniła: ekran „Koniec gry” i statystyki, choć zmiana fazy końca już minęła.
        let effects = machine.step(session("EndOfGame", 7));

        assert!(
            show_views(&effects).contains(&View::Postgame),
            "{effects:?}"
        );
        assert!(effects.contains(&Effect::StartStats(7)), "{effects:?}");
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn when_the_lagging_session_never_catches_up_the_known_end_of_game_is_shown() {
        // Sesja nie dowiedziała się o końcu gry, zanim wyczerpał się limit odczytów: koniec jest
        // znany z fazy, więc karty ustępują „Koniec gry” (uwaga recenzenta) — nie zostają do
        // następnej gry — a sesja, która nadgoni później, niczego już nie uruchamia drugi raz.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("EndOfGame".into()));
        let Input::Session(lagging) = session("InProgress", 7) else {
            unreachable!()
        };
        machine.step(Input::Session(lagging.clone()));
        for _ in 0..ROSTER_RELOAD_CAP {
            machine.step(Input::Session(lagging.clone()));
        }

        let effects = machine.step(Input::Session(lagging.clone()));

        assert!(
            show_views(&effects).contains(&View::Postgame),
            "{effects:?}"
        );
        assert!(effects.contains(&Effect::StartStats(7)), "{effects:?}");
        assert!(!effects.contains(&Effect::GameFound), "{effects:?}");
        assert_eq!(machine.view(), View::Postgame);

        let late = machine.step(session("EndOfGame", 7));

        assert!(show_views(&late).is_empty(), "{late:?}");
        assert!(!late.contains(&Effect::StartStats(7)), "{late:?}");
    }

    #[test]
    fn stats_success_keeps_postgame_and_refreshes_it() {
        let mut machine = finished_game();

        let effects = machine.step(Input::FullMatchSaved(1));

        assert!(show_views(&effects).is_empty());
        assert!(effects.contains(&Effect::EmitState));
        assert_eq!(machine.view(), View::Postgame);
        // Po sukcesie powrót klienta nie wznawia pytań.
        machine.step(Input::ClientGone);
        assert!(
            !machine
                .step(Input::Connected)
                .contains(&Effect::StartStats(1))
        );
    }

    #[test]
    fn stats_failure_keeps_postgame_and_schedules_backfill() {
        let mut machine = finished_game();

        let effects = machine.step(Input::StatsFailed(1));

        assert!(show_views(&effects).is_empty());
        assert!(effects.contains(&Effect::StartBackfill));
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn postgame_stays_in_end_of_game_until_history() {
        let mut machine = finished_game();

        assert!(machine.step(Input::Phase("EndOfGame".into())).is_empty());
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(
            machine.step(Input::OpenHistory),
            [Effect::ShowView(View::History)]
        );
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );
    }

    #[test]
    fn an_idle_postgame_screen_gives_way_to_the_now_screen() {
        // Zgłoszenie 9, pkt 8: „Koniec gry” nie zostaje ciągle — po czasie bezczynności wraca
        // ekran „Teraz”, a zakończony mecz przestaje być bieżący (jak przy wejściu do kolejki).
        let mut machine = finished_game();

        assert_eq!(
            machine.step(Input::PostgameIdle),
            [Effect::ShowView(View::Now)]
        );
        assert_eq!(machine.view(), View::Now);
        assert!(machine.current_game().is_none());

        // Powtórzone tyknięcie nic nie zmienia; na innych ekranach też nie.
        assert!(machine.step(Input::PostgameIdle).is_empty());
        let mut machine = Machine::new(true);
        machine.step(Input::OpenHistory);
        assert!(machine.step(Input::PostgameIdle).is_empty());
        assert_eq!(machine.view(), View::History);
    }

    #[test]
    fn a_synthetic_pick_signals_the_real_game_only_once() {
        // Sygnał „znaleziono grę” idzie przy wyborze ARAM; prawdziwy mecz, który go zastępuje,
        // nie wybudza okna drugi raz [recenzja pełna].
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        let pick = machine.step(session("ChampSelect", -42));
        assert!(pick.contains(&Effect::GameFound), "{pick:?}");

        machine.step(Input::Phase("GameStart".into()));
        let started = machine.step(session("GameStart", 7));

        assert!(!started.contains(&Effect::GameFound), "{started:?}");
        assert_eq!(machine.current_game(), Some(7));
    }

    #[test]
    fn a_synthetic_aram_pick_never_reaches_postgame() {
        // Recenzja 0.2.0..0.2.3: ujemny identyfikator to wybór, nie mecz — faza końca bez
        // prawdziwej sesji usuwa szkielet, zamiast pokazać „Koniec gry” i pytać o stats(-id).
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        machine.step(session("ChampSelect", -42));
        assert_eq!(machine.current_game(), Some(-42));
        machine.step(Input::Phase("GameStart".into()));

        let effects = machine.step(Input::Phase("EndOfGame".into()));

        assert_eq!(
            effects,
            [
                Effect::ForgetGame(-42),
                Effect::LoadSession,
                Effect::EmitState
            ]
        );
        assert_eq!(machine.view(), View::Now);
        assert_eq!(machine.current_game(), None);
        assert!(!effects.contains(&Effect::StartStats(-42)));
        assert!(!show_views(&effects).contains(&View::Postgame));
    }

    #[test]
    fn entering_the_lobby_or_queue_ends_the_postgame_screen() {
        // Zgłoszenie 9, pkt 9; zgłoszenie 22: użytkownik wrócił do lobby albo wszedł do kolejki —
        // „Koniec gry” znika od razu, a zakończony mecz przestaje być bieżący (nie może pokazać
        // się na „Teraz” jak trwający).
        for phase in [
            "Lobby",
            "Matchmaking",
            "ReadyCheck",
            "CheckedIntoTournament",
        ] {
            let mut machine = finished_game();

            assert_eq!(
                machine.step(Input::Phase(phase.into())),
                [Effect::ShowView(View::Now)]
            );
            assert_eq!(machine.view(), View::Now);
            assert_eq!(machine.current_game(), None);
            assert_eq!(machine.phase(), Some(phase));

            // Powiadomienia o statystykach tego meczu już nie zmieniają ekranu…
            assert!(machine.step(Input::FullMatchSaved(1)).is_empty());
            // …ale nieudane pytania nadal uruchamiają uzupełnianie braków, żeby mecz został
            // dokończony [D15].
            assert_eq!(machine.step(Input::StatsFailed(1)), [Effect::StartBackfill]);
        }
    }

    #[test]
    fn queue_phase_moves_no_other_screen() {
        // W spoczynku wejście do kolejki zmienia tylko stan (interfejs pokazuje „Czekam w kolejce”).
        let mut machine = Machine::new(true);
        assert_eq!(
            machine.step(Input::Phase("Matchmaking".into())),
            [Effect::EmitState]
        );
        assert_eq!(machine.view(), View::Now);

        let mut machine = finished_game();
        machine.step(Input::OpenHistory);
        // W „Historia” zmienia się tylko stan, nie ekran.
        assert_eq!(
            machine.step(Input::Phase("Matchmaking".into())),
            [Effect::EmitState]
        );
        assert_eq!(machine.view(), View::History);
    }

    #[test]
    fn leaving_the_queue_is_told_to_the_interface() {
        // Po wyjściu z kolejki ekran wraca do „Czekam na rozpoczęcie gry”: zmiana fazy w spoczynku
        // też idzie do interfejsu; powtórzona faza — nie.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("Matchmaking".into()));

        assert_eq!(
            machine.step(Input::Phase("Lobby".into())),
            [Effect::EmitState]
        );
        assert!(machine.step(Input::Phase("Lobby".into())).is_empty());
    }

    #[test]
    fn history_opened_from_postgame_ends_the_game_as_current() {
        // Po „Historia” zamkniętej przyciskiem „Gra” ekran „Teraz” jest w spoczynku: zakończony
        // mecz nie pokazuje się jak trwający.
        let mut machine = finished_game();

        machine.step(Input::OpenHistory);
        assert_eq!(machine.current_game(), None);
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );
        assert!(machine.step(Input::FullMatchSaved(1)).is_empty());
    }

    #[test]
    fn replay_and_watching_phases_change_nothing() {
        let mut machine = in_game();

        // Faza jest zapamiętana (żeby tło nie czytało sesji w kółko), ekran i mecz bez zmian.
        assert_eq!(
            machine.step(Input::Phase("Replay".into())),
            [Effect::EmitState]
        );
        assert_eq!(machine.phase(), Some("Replay"));
        assert_eq!(
            machine.step(Input::Phase("Watching".into())),
            [Effect::EmitState]
        );
        assert_eq!(machine.phase(), Some("Watching"));
        assert!(machine.step(Input::Phase("Watching".into())).is_empty());

        assert_eq!(machine.view(), View::Now);
        assert_eq!(machine.current_game(), Some(1));
    }

    #[test]
    fn client_gone_stops_stats_and_emits_state() {
        let mut machine = finished_game();

        let effects = machine.step(Input::ClientGone);

        assert!(effects.contains(&Effect::StopStats));
        assert!(effects.contains(&Effect::EmitState));
        assert_eq!(machine.view(), View::Postgame);
        assert!(!machine.client_connected());
    }

    #[test]
    fn when_the_client_stays_away_a_game_that_never_started_is_forgotten() {
        // Zgłoszenie 9, pkt 15: klient wyłączony, a ekran „Gra” nadal pokazywał stary mecz —
        // reagowała tylko kropka w pasku okna. Zamknięcie klienta w wyborze postaci to unik
        // (uwaga recenzenta): szkielet meczu, który się nie odbył, znika z bazy jak przy każdym
        // uniku [zgłoszenie 6, pkt 16].
        let mut machine = in_game();
        machine.step(Input::ClientGone);
        assert_eq!(
            machine.current_game(),
            Some(1),
            "krótkie zniknięcie zostawia mecz"
        );

        let effects = machine.step(Input::ClientAbsent);

        assert_eq!(effects, [Effect::ForgetGame(1), Effect::EmitState]);
        assert!(machine.current_game().is_none());
        assert_eq!(machine.view(), View::Now);
        assert!(!machine.client_connected());
    }

    #[test]
    fn when_the_client_stays_away_the_cards_of_a_started_game_give_way() {
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));
        machine.step(Input::ClientGone);

        let effects = machine.step(Input::ClientAbsent);

        // Mecz się odbył: nie ma nic do usunięcia, tylko karty schodzą z ekranu.
        assert_eq!(effects, [Effect::EmitState]);
        assert!(machine.current_game().is_none());
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn when_the_client_stays_away_the_postgame_screen_gives_way() {
        let mut machine = finished_game();
        machine.step(Input::ClientGone);

        let effects = machine.step(Input::ClientAbsent);

        assert_eq!(effects, [Effect::ShowView(View::Now)]);
        assert!(machine.current_game().is_none());
        assert_eq!(machine.view(), View::Now);
        // Powrót klienta nie wznawia pytań o statystyki zakończonego meczu — dokończy go
        // uzupełnianie braków.
        assert!(
            !machine
                .step(Input::Connected)
                .iter()
                .any(|effect| matches!(effect, Effect::StartStats(_)))
        );
    }

    #[test]
    fn the_same_game_returns_with_the_client_without_a_second_signal() {
        // Restart klienta w trakcie gry: po połączeniu mecz wraca na ekran, ale bez drugiego
        // sygnału „znaleziono grę” (miganie okna albo jego wybudzenie).
        let mut machine = in_game();
        machine.step(Input::ClientGone);
        machine.step(Input::ClientAbsent);
        machine.step(Input::Connected);

        assert_eq!(
            machine.step(Input::Phase("InProgress".into())),
            [Effect::LoadSession]
        );
        let effects = machine.step(session("InProgress", 1));

        assert!(effects.contains(&Effect::SaveSkeleton(1)), "{effects:?}");
        assert_eq!(show_views(&effects), [View::Now]);
        assert!(
            !effects.contains(&Effect::GameFound),
            "drugi sygnał dla tego samego meczu: {effects:?}"
        );
        assert_eq!(machine.current_game(), Some(1));
    }

    #[test]
    fn a_different_game_after_the_clients_return_is_signalled() {
        let mut machine = in_game();
        machine.step(Input::ClientGone);
        machine.step(Input::ClientAbsent);
        machine.step(Input::Connected);
        machine.step(Input::Phase("ChampSelect".into()));

        let effects = machine.step(session("ChampSelect", 2));

        assert!(effects.contains(&Effect::GameFound), "{effects:?}");
    }

    #[test]
    fn history_stays_open_when_the_client_stays_away() {
        let mut machine = in_game();
        machine.step(Input::OpenHistory);
        machine.step(Input::ClientGone);

        let effects = machine.step(Input::ClientAbsent);

        assert!(show_views(&effects).is_empty(), "{effects:?}");
        assert_eq!(machine.view(), View::History);
        assert!(machine.current_game().is_none());
        // Po zamknięciu „Historia” ekran „Teraz” jest w spoczynku, nie ze starym meczem.
        assert_eq!(
            machine.step(Input::CloseHistory),
            [Effect::ShowView(View::Now)]
        );
    }

    #[test]
    fn the_setup_screen_stays_when_the_client_stays_away() {
        let mut machine = Machine::new(false);
        machine.step(Input::Phase("InProgress".into()));
        machine.step(session("InProgress", 7));

        machine.step(Input::ClientGone);
        let effects = machine.step(Input::ClientAbsent);

        assert!(show_views(&effects).is_empty(), "{effects:?}");
        assert_eq!(machine.view(), View::Setup);
        assert!(machine.current_game().is_none());
    }

    #[test]
    fn a_client_absent_without_a_game_changes_nothing() {
        let mut machine = Machine::new(true);

        assert!(machine.step(Input::ClientAbsent).is_empty());

        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn connect_runs_backfill_and_resumes_stats() {
        let mut machine = finished_game();
        machine.step(Input::ClientGone);

        let effects = machine.step(Input::Connected);

        assert!(effects.contains(&Effect::StartBackfill));
        assert!(effects.contains(&Effect::EmitState));
        assert!(effects.contains(&Effect::StartStats(1)));
        assert!(machine.client_connected());
    }

    #[test]
    fn finished_backfill_refreshes_the_screen() {
        let mut machine = Machine::new(true);

        let effects = machine.step(Input::BackfillDone);

        assert_eq!(effects, vec![Effect::EmitState]);
    }

    #[test]
    fn in_progress_game_is_shown_without_changes() {
        let mut machine = in_game();

        // Każde wejście fazy gry czyta sesję od nowa (klient może właśnie ujawnić przeciwników),
        // ale nie zmienia ekranu.
        assert_eq!(
            machine.step(Input::Phase("GameStart".into())),
            [Effect::LoadSession]
        );
        assert_eq!(
            machine.step(Input::Phase("InProgress".into())),
            [Effect::LoadSession]
        );
        assert!(show_views(&machine.step(session("InProgress", 1))).is_empty());

        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn incomplete_roster_is_read_again_until_known_or_capped() {
        let mut machine = in_game();
        let Input::Session(mut hidden) = session("GameStart", 1) else {
            unreachable!()
        };
        hidden.game_data.team_two.clear();

        // Pełny skład: żadnego ponownego odczytu.
        assert!(
            !machine
                .step(session("GameStart", 1))
                .contains(&Effect::LoadSession)
        );

        // Niepełny skład: odczyty aż do limitu, potem nic.
        let mut reloads = 0;
        for _ in 0..ROSTER_RELOAD_CAP + 5 {
            let effects = machine.step(Input::Session(hidden.clone()));
            assert!(effects.contains(&Effect::EmitState));
            reloads += usize::from(effects.contains(&Effect::LoadSession));
        }
        assert_eq!(reloads, usize::from(ROSTER_RELOAD_CAP));
    }

    #[test]
    fn app_started_mid_game_loads_session_and_shows_it() {
        let mut machine = Machine::new(true);

        assert_eq!(
            machine.step(Input::Phase("InProgress".into())),
            [Effect::LoadSession]
        );
        let effects = machine.step(session("InProgress", 7));

        assert!(effects.contains(&Effect::SaveSkeleton(7)));
        assert!(effects.contains(&Effect::ShowView(View::Now)));
        assert!(effects.contains(&Effect::GameFound));
        assert!(!effects.contains(&Effect::LoadSession));
        // Po meczu ekran „Koniec gry” dotyczy tego właśnie meczu.
        assert!(
            machine
                .step(Input::Phase("EndOfGame".into()))
                .contains(&Effect::StartStats(7))
        );
    }

    #[test]
    fn setup_screen_cannot_be_left_by_history_or_settings() {
        let mut machine = Machine::new(false);

        assert!(machine.step(Input::OpenHistory).is_empty());
        assert!(machine.step(Input::CloseHistory).is_empty());
        assert_eq!(machine.view(), View::Setup);

        machine.step(Input::SetupCompleted);
        assert_eq!(
            machine.step(Input::OpenHistory),
            [Effect::ShowView(View::History)]
        );
    }

    #[test]
    fn language_change_refreshes_the_screen_and_setup_reset_forgets_the_game() {
        let mut machine = in_game();

        assert_eq!(machine.step(Input::LanguageChanged), [Effect::EmitState]);

        machine.step(Input::SetupReset);

        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.view(), View::Setup);
    }

    #[test]
    fn dodge_is_forgotten_also_with_history_open() {
        let mut machine = in_game();
        machine.step(Input::OpenHistory);
        assert_eq!(machine.view(), View::History);

        let effects = machine.step(Input::Phase("Lobby".into()));

        assert!(effects.contains(&Effect::ForgetGame(1)));
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.view(), View::History);
    }

    #[test]
    fn stale_champ_select_session_after_a_dodge_is_ignored() {
        let mut machine = in_game();

        // Odczyt sesji z wyboru postaci dochodzi po zawiadomieniu o uniku.
        machine.step(Input::Phase("Lobby".into()));
        let effects = machine.step(session("ChampSelect", 1));

        assert!(effects.is_empty());
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn game_during_first_run_keeps_the_setup_screen() {
        let mut machine = Machine::new(false);
        assert_eq!(
            machine.step(Input::Phase("InProgress".into())),
            [Effect::LoadSession]
        );

        let effects = machine.step(session("InProgress", 7));

        assert!(effects.contains(&Effect::SaveSkeleton(7)));
        assert!(!show_views(&effects).contains(&View::Now));
        assert!(!effects.contains(&Effect::GameFound));
        assert_eq!(machine.view(), View::Setup);
        assert_eq!(
            machine.step(Input::Phase("EndOfGame".into())),
            [Effect::StartStats(7)]
        );
        assert_eq!(machine.view(), View::Setup);

        // Po dokończeniu pierwszego uruchomienia ekran „Koniec gry” zostaje pokazany [24.4].
        assert_eq!(
            machine.step(Input::SetupCompleted),
            [Effect::ShowView(View::Postgame)]
        );
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(machine.step(Input::FullMatchSaved(7)), [Effect::EmitState]);
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn dodged_champ_select_returns_to_idle() {
        let mut machine = in_game();

        let effects = machine.step(Input::Phase("Lobby".into()));

        // Mecz, który się nie odbył, ma zniknąć z bazy.
        assert_eq!(effects, [Effect::ForgetGame(1), Effect::EmitState]);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.view(), View::Now);
        // Nowy wybór postaci pyta o sesję od nowa.
        assert_eq!(
            machine.step(Input::Phase("ChampSelect".into())),
            [Effect::LoadSession]
        );
    }

    #[test]
    fn same_session_refreshes_data_without_saving_twice() {
        let mut machine = in_game();

        let effects = machine.step(session("ChampSelect", 1));

        assert!(!effects.contains(&Effect::SaveSkeleton(1)));
        assert!(show_views(&effects).is_empty());
        assert!(effects.contains(&Effect::EmitState));
    }

    #[test]
    fn session_of_unrecorded_game_changes_nothing() {
        let mut machine = Machine::new(true);
        let Input::Session(mut tft) = session("ChampSelect", 5) else {
            unreachable!()
        };
        tft.game_data.queue.map_id = crate::matches::TFT_MAP_ID;
        assert!(!is_recorded_game(&tft));

        assert!(machine.step(Input::Session(tft)).is_empty());

        assert_eq!(machine.view(), View::Now);
        assert_eq!(machine.current_game(), None);
    }

    #[test]
    fn initial_view_follows_setup() {
        assert_eq!(Machine::new(false).view(), View::Setup);
        assert_eq!(Machine::new(true).view(), View::Now);
    }

    #[test]
    fn setup_completed_moves_machine_from_setup_to_now() {
        let mut machine = Machine::new(false);

        let effects = machine.step(Input::SetupCompleted);

        assert_eq!(effects, vec![Effect::EmitState]);
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn setup_completed_changes_nothing_when_already_done() {
        let mut machine = finished_game();

        let effects = machine.step(Input::SetupCompleted);

        assert!(effects.is_empty());
        assert_eq!(machine.view(), View::Postgame);
    }

    #[test]
    fn reset_returns_machine_to_setup() {
        let mut machine = finished_game();

        let effects = machine.step(Input::SetupReset);

        assert_eq!(effects, vec![Effect::EmitState]);
        assert_eq!(machine.view(), View::Setup);
    }

    #[test]
    fn setup_reset_forgets_the_current_game_everywhere() {
        // Po „Usuń wszystkie dane” ta sama gra jest nowym meczem: karty wracają, szkielet zapisuje
        // się od nowa (wcześniej `last_game` blokował ją na zawsze) [recenzja pełna].
        let mut machine = in_game();
        machine.step(Input::SetupReset);
        assert_eq!(machine.last_game(), None);
        assert_eq!(machine.current_game(), None);

        machine.step(Input::SetupCompleted);
        let effects = machine.step(session("InProgress", 1));

        assert!(effects.contains(&Effect::SaveSkeleton(1)), "{effects:?}");
        assert!(effects.contains(&Effect::GameFound), "{effects:?}");
    }

    #[test]
    fn an_aram_pick_dodge_forggets_the_synthetic_game() {
        // Zgłoszenie 19: unik w wyborze ARAM — szkielet syntetyczny (ujemny identyfikator) do
        // usunięcia, mecz przestaje być bieżący; kolejny wybór to nowa gra, nie „ten sam mecz”.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        machine.step(session("ChampSelect", -42));
        assert_eq!(machine.current_game(), Some(-42));

        let effects = machine.step(Input::Phase("Lobby".into()));
        assert!(effects.contains(&Effect::ForgetGame(-42)), "{effects:?}");
        assert_eq!(machine.current_game(), None);

        // Świeży identyfikator kolejnego wyboru jest nową grą: klient najpierw zgłasza fazę
        // wyboru (to ona uruchamia odczyt sesji), dopiero potem przychodzi sesja.
        machine.step(Input::Phase("ChampSelect".into()));
        let effects = machine.step(session("ChampSelect", -43));
        assert!(effects.contains(&Effect::SaveSkeleton(-43)), "{effects:?}");
    }

    #[test]
    fn an_aram_pick_started_without_a_game_is_forgotten_in_rest() {
        // Faza GameStart bez realnej sesji (gra nigdy nie przyszła): wybór syntetyczny nie może
        // zostać kartami w spoczynku, choć `game_started` było ustawione.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        machine.step(session("ChampSelect", -42));
        assert_eq!(machine.current_game(), Some(-42));
        assert_eq!(
            machine.step(Input::Phase("GameStart".into())),
            [Effect::LoadSession]
        );

        let effects = machine.step(Input::Phase("Lobby".into()));

        assert!(effects.contains(&Effect::ForgetGame(-42)), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
        assert_eq!(machine.current_game(), None);
    }

    #[test]
    fn an_aram_pick_started_without_a_game_is_forgotten_when_the_client_stays_away() {
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        machine.step(session("ChampSelect", -42));
        machine.step(Input::Phase("GameStart".into()));
        machine.step(Input::ClientGone);

        let effects = machine.step(Input::ClientAbsent);

        assert_eq!(effects, [Effect::ForgetGame(-42), Effect::EmitState]);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn waiting_for_stats_then_end_of_game_then_lobby_walks_the_whole_tail_of_a_game() {
        // Pełna sekwencja końca gry: „WaitingForStats” pokazuje „Koniec gry” i pyta o pełny
        // mecz, „EndOfGame” nic nie powtarza, a wejście do lobby kończy ekran i uwalnia mecz.
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));

        assert_eq!(
            machine.step(Input::Phase("WaitingForStats".into())),
            [Effect::ShowView(View::Postgame), Effect::StartStats(1)]
        );
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(machine.phase(), Some("WaitingForStats"));

        assert!(machine.step(Input::Phase("EndOfGame".into())).is_empty());
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(machine.phase(), Some("EndOfGame"));

        assert_eq!(
            machine.step(Input::Phase("Lobby".into())),
            [Effect::ShowView(View::Now)]
        );
        assert_eq!(machine.view(), View::Now);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.phase(), Some("Lobby"));
        // Zapis statystyk zakończonego meczu nie wznawia ekranu ani nie rozpoczyna nowej gry.
        assert!(machine.step(Input::FullMatchSaved(1)).is_empty());
    }

    #[test]
    fn setup_reset_keeps_the_phase_but_clears_outside_and_stats_state() {
        // Po „Usuń wszystkie dane” w trakcie gry faza zostaje (po dokończeniu pierwszego
        // uruchomienia ta sama sesja ma wrócić na karty), a stan gry poza zakresem i liczniki
        // statystyk startują od nowa.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        let effects = machine.step(game(
            "ChampSelect",
            "PRACTICETOOL",
            4000,
            11,
            vec![member("ja")],
        ));
        assert!(effects.contains(&Effect::EmitState));
        assert_eq!(machine.outside(), Some(Outside::Training));

        let mut machine = finished_game();
        machine.step(Input::Phase("EndOfGame".into()));
        machine.step(Input::SetupReset);

        assert_eq!(machine.view(), View::Setup);
        assert_eq!(machine.phase(), Some("EndOfGame"));
        assert_eq!(machine.outside(), None);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.last_game(), None);

        // Statystyki poprzedniego meczu nie blokują pytań po resecie: nowy mecz kończy się
        // ekranem „Koniec gry” i pytaniami o statystyki od nowa.
        machine.step(Input::SetupCompleted);
        let effects = machine.step(session("EndOfGame", 1));
        assert!(
            effects.contains(&Effect::StartStats(1)),
            "pytania o statystyki zablokowane po resecie: {effects:?}"
        );
    }

    #[test]
    fn setup_reset_clears_the_outside_game_and_keeps_the_session_acceptable() {
        // Gra poza zakresem (trening) nie zostaje po resecie, a faza w grze pozwala przyjąć
        // ponownie tę samą sesję, gdy pierwsze uruchomienie się skończy.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        machine.step(game(
            "ChampSelect",
            "PRACTICETOOL",
            4000,
            11,
            vec![member("ja")],
        ));
        assert_eq!(machine.outside(), Some(Outside::Training));

        machine.step(Input::SetupReset);
        assert_eq!(machine.outside(), None);
        assert_eq!(machine.phase(), Some("ChampSelect"));
        machine.step(Input::SetupCompleted);
        let effects = machine.step(game(
            "ChampSelect",
            "CLASSIC",
            450,
            11,
            vec![member("ja"), member("a")],
        ));
        assert!(effects.contains(&Effect::SaveSkeleton(7)), "{effects:?}");
    }

    #[test]
    fn reconnect_is_an_ongoing_phase_and_accepts_the_in_progress_session() {
        // Faza `Reconnect` to trwająca gra (klient łączy się ponownie), nie spoczynek ani unik:
        // szkielet z wyboru postaci zostaje na kartach, a sesja gry jest przyjmowana.
        let mut machine = in_game();
        assert!(is_ongoing_phase("Reconnect"));
        assert!(is_ongoing_phase("ChampSelect"));
        assert!(!is_ongoing_phase("WaitingForStats"));
        assert!(!is_ongoing_phase("EndOfGame"));
        assert!(!is_ongoing_phase("Lobby"));

        assert_eq!(
            machine.step(Input::Phase("Reconnect".into())),
            [Effect::LoadSession]
        );
        let effects = machine.step(session("InProgress", 1));
        assert!(!effects.contains(&Effect::ForgetGame(1)), "{effects:?}");
        assert_eq!(machine.current_game(), Some(1));
        assert_eq!(machine.phase(), Some("Reconnect"));

        // Klient wraca z `Reconnect` do `InProgress` z tym samym meczem.
        assert_eq!(
            machine.step(Input::Phase("InProgress".into())),
            [Effect::LoadSession]
        );
        let effects = machine.step(session("InProgress", 1));
        assert_eq!(machine.current_game(), Some(1));
        assert!(show_views(&effects).is_empty());
        assert_eq!(machine.view(), View::Now);

        // Zniknięcie klienta po reconnectcie nie usuwa odbywającego się meczu jak uniku.
        machine.step(Input::ClientGone);
        let effects = machine.step(Input::ClientAbsent);
        assert!(!effects.contains(&Effect::ForgetGame(1)), "{effects:?}");
    }

    #[test]
    fn champ_select_refreshes_stop_at_the_cap() {
        // Sesja zostająca w `ChampSelect` nie może być czytana bez końca: odświeżenia liczy
        // wspólny twardy limit (jedna gra <100 żądań do klienta).
        let mut machine = in_game();
        let mut reloads = 0;
        for _ in 0..u16::from(ROSTER_RELOAD_CAP) + 10 {
            let effects = machine.step(session("ChampSelect", 1));
            reloads += u16::from(effects.contains(&Effect::LoadSession));
            assert!(effects.contains(&Effect::EmitState));
        }
        assert_eq!(reloads, u16::from(ROSTER_RELOAD_CAP));
        assert!(
            !machine
                .step(session("ChampSelect", 1))
                .contains(&Effect::LoadSession)
        );
    }

    #[test]
    fn database_replaced_forgets_the_old_games_and_leaves_setup_and_history() {
        let mut machine = finished_game();
        machine.step(Input::Phase("EndOfGame".into()));

        let effects = machine.step(Input::DatabaseReplaced);

        assert_eq!(effects, [Effect::EmitState]);
        assert_eq!(machine.view(), View::Now);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.last_game(), None);

        // „Historia” i ekran pierwszego uruchomienia zostają po podmianie bazy.
        let mut history = Machine::new(true);
        history.step(Input::OpenHistory);
        assert_eq!(history.step(Input::DatabaseReplaced), [Effect::EmitState]);
        assert_eq!(history.view(), View::History);

        let mut setup = Machine::new(false);
        assert_eq!(setup.step(Input::DatabaseReplaced), [Effect::EmitState]);
        assert_eq!(setup.view(), View::Setup);
    }

    #[test]
    fn restore_begin_does_not_touch_the_machine() {
        let mut machine = finished_game();
        let (ack, _wait) = tokio::sync::oneshot::channel();

        assert!(machine.step(Input::RestoreBegin(ack)).is_empty());
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(machine.current_game(), Some(1));
    }

    #[test]
    fn pre_end_of_game_is_an_end_phase_inside_games() {
        // W-2: `PreEndOfGame` trwa u klienta dłużej niż `WaitingForStats` (0,13–0,42 s), więc
        // w trybie odpytywania to zwykle ona jest pierwszą fazą końca, jaką automat widzi.
        assert!(is_in_game_phase("PreEndOfGame"));
        assert!(is_end_phase("PreEndOfGame"));
        assert!(!is_ongoing_phase("PreEndOfGame"));
    }

    #[test]
    fn pre_end_of_game_shows_postgame_and_starts_stats() {
        // W-2: faza końca z bieżącym meczem pokazuje „Koniec gry” od razu, bez czekania na
        // `EndOfGame`, i nie kasuje meczu jak unik.
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));

        let effects = machine.step(Input::Phase("PreEndOfGame".into()));

        assert!(
            effects.contains(&Effect::ShowView(View::Postgame)),
            "{effects:?}"
        );
        assert!(effects.contains(&Effect::StartStats(1)), "{effects:?}");
        assert!(!effects.contains(&Effect::ForgetGame(1)), "{effects:?}");
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(machine.phase(), Some("PreEndOfGame"));
        assert_eq!(machine.current_game(), Some(1));
        // Powtórzone powiadomienie o tej samej fazie nie uruchamia pytań drugi raz.
        assert!(machine.step(Input::Phase("PreEndOfGame".into())).is_empty());
    }

    #[test]
    fn an_ended_game_in_pre_end_of_game_is_adopted_from_the_session() {
        // W-2: start aplikacji w trakcie `PreEndOfGame` — sesja z tą fazą jest przyjmowana
        // i pokazuje „Koniec gry” bez sygnału nowej gry.
        let mut machine = Machine::new(true);
        assert_eq!(
            machine.step(Input::Phase("PreEndOfGame".into())),
            [Effect::LoadSession]
        );

        let effects = machine.step(session("PreEndOfGame", 7));

        assert!(effects.contains(&Effect::SaveSkeleton(7)), "{effects:?}");
        assert_eq!(show_views(&effects), [View::Postgame]);
        assert!(effects.contains(&Effect::StartStats(7)), "{effects:?}");
        assert!(!effects.contains(&Effect::GameFound), "{effects:?}");
        assert!(!effects.contains(&Effect::LoadSession), "{effects:?}");
        assert_eq!(machine.view(), View::Postgame);
        assert_eq!(machine.current_game(), Some(7));
        assert_eq!(machine.phase(), Some("PreEndOfGame"));
    }

    #[test]
    fn pre_end_of_game_then_lobby_ends_the_postgame_screen() {
        // W-2: faza `PreEndOfGame` bez `EndOfGame`, a potem powrót do lobby — ekran „Koniec gry”
        // ustępuje „Teraz” i mecz przestaje być bieżący.
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));
        assert_eq!(
            machine.step(Input::Phase("PreEndOfGame".into())),
            [Effect::ShowView(View::Postgame), Effect::StartStats(1)]
        );

        assert_eq!(
            machine.step(Input::Phase("Lobby".into())),
            [Effect::ShowView(View::Now)]
        );
        assert_eq!(machine.view(), View::Now);
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.phase(), Some("Lobby"));
    }

    #[test]
    fn resting_after_a_started_game_closes_it_without_the_postgame_screen() {
        // W-9: koniec gry pominięty (żadna faza końca nie przyszła), a klient wraca do spoczynku —
        // rozpoczęty mecz przestaje być bieżący, inaczej stare karty zasłaniają lobby/kolejkę.
        for phase in [
            "Lobby",
            "Matchmaking",
            "ReadyCheck",
            "CheckedIntoTournament",
            "None",
            "TerminatedInError",
        ] {
            let mut machine = in_game();
            machine.step(Input::Phase("GameStart".into()));
            machine.step(session("GameStart", 1));
            assert_eq!(machine.current_game(), Some(1), "{phase}");

            assert_eq!(
                machine.step(Input::Phase(phase.into())),
                [Effect::EmitState],
                "{phase}"
            );
            assert_eq!(machine.current_game(), None, "{phase}");
            assert_eq!(machine.last_game(), None, "{phase}");
            assert_eq!(machine.view(), View::Now, "{phase}");
            assert_eq!(machine.phase(), Some(phase), "{phase}");
        }
    }

    #[test]
    fn replay_or_watching_after_a_started_game_closes_it() {
        // W-9: powtórka i oglądanie też nie są bieżącą grą — rozpoczęty mecz schodzi z kart.
        for phase in ["Replay", "Watching"] {
            let mut machine = in_game();
            machine.step(Input::Phase("GameStart".into()));
            machine.step(session("GameStart", 1));

            assert_eq!(
                machine.step(Input::Phase(phase.into())),
                [Effect::EmitState],
                "{phase}"
            );
            assert_eq!(machine.current_game(), None, "{phase}");
            assert_eq!(machine.last_game(), None, "{phase}");
            assert_eq!(machine.view(), View::Now, "{phase}");
            assert_eq!(machine.phase(), Some(phase), "{phase}");
        }
    }

    #[test]
    fn a_game_closed_in_rest_returns_from_a_session_without_a_second_game_signal() {
        // W-9 (LOW z recenzji): po zamknięciu rozpoczętego meczu w spoczynku ta sama gra, która
        // wróci jako faza gry (np. fałszywy spoczynek w trakcie meczu), znów pokazuje karty —
        // bez drugiego sygnału „znaleziono grę”.
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));
        machine.step(session("InProgress", 1));
        assert_eq!(
            machine.step(Input::Phase("Lobby".into())),
            [Effect::EmitState]
        );
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.last_game(), None);

        assert_eq!(
            machine.step(Input::Phase("InProgress".into())),
            [Effect::LoadSession]
        );
        let effects = machine.step(session("InProgress", 1));
        assert!(
            effects.contains(&Effect::ShowView(View::Now)),
            "{effects:?}"
        );
        assert!(!effects.contains(&Effect::GameFound), "{effects:?}");
        assert_eq!(machine.current_game(), Some(1));
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn resting_or_replay_from_postgame_gives_way_to_now() {
        // W-9: ekran „Koniec gry” ustępuje „Teraz” także wtedy, gdy spoczynek nie jest kolejką.
        for phase in ["Replay", "Watching", "None"] {
            let mut machine = finished_game();

            assert_eq!(
                machine.step(Input::Phase(phase.into())),
                [Effect::ShowView(View::Now)],
                "{phase}"
            );
            assert_eq!(machine.view(), View::Now, "{phase}");
            assert_eq!(machine.current_game(), None, "{phase}");
        }
    }

    #[test]
    fn a_started_game_closed_in_rest_clears_the_pending_postgame_in_setup() {
        // W-9: pierwsze uruchomienie w trakcie gry — powrót do spoczynku zamyka mecz i jego
        // „Koniec gry” nie wyskakuje po dokończeniu pierwszego uruchomienia.
        let mut machine = Machine::new(false);
        machine.step(Input::Phase("InProgress".into()));
        machine.step(session("InProgress", 7));
        assert_eq!(machine.current_game(), Some(7));

        assert_eq!(
            machine.step(Input::Phase("Lobby".into())),
            [Effect::EmitState]
        );
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.view(), View::Setup);
        assert_eq!(machine.step(Input::SetupCompleted), [Effect::EmitState]);
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn a_closed_game_does_not_come_back_from_a_stale_session_and_its_failure_still_backfills() {
        // W-9: po zamknięciu meczu spóźniona sesja nie przywraca go jako bieżącego, a nieudane
        // pytania o statystyki nadal uruchamiają uzupełnianie braków [D15].
        let mut machine = in_game();
        machine.step(Input::Phase("GameStart".into()));
        machine.step(session("GameStart", 1));
        machine.step(Input::Phase("Lobby".into()));
        assert_eq!(machine.current_game(), None);

        assert!(machine.step(session("InProgress", 1)).is_empty());
        assert_eq!(machine.current_game(), None);
        assert_eq!(machine.step(Input::StatsFailed(1)), [Effect::StartBackfill]);
    }

    #[test]
    fn exhausted_champ_select_reloads_do_not_block_the_roster_reload_after_game_start() {
        // W-10: licznik odświeżeń wyboru postaci ma osobny limit od dociągania składu po starcie
        // gry — wyczerpanie go w wyborze nie może zablokować ponownego odczytu przeciwników.
        let mut machine = in_game();
        for _ in 0..u16::from(ROSTER_RELOAD_CAP) + 5 {
            machine.step(session("ChampSelect", 1));
        }
        assert!(
            !machine
                .step(session("ChampSelect", 1))
                .contains(&Effect::LoadSession)
        );

        machine.step(Input::Phase("GameStart".into()));
        let Input::Session(mut hidden) = session("GameStart", 1) else {
            unreachable!()
        };
        for opponent in &mut hidden.game_data.team_two {
            opponent.champion_id = 0;
        }

        let effects = machine.step(Input::Session(hidden));

        assert!(effects.contains(&Effect::LoadSession), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");

        let effects = machine.step(session("GameStart", 1));

        assert!(!effects.contains(&Effect::LoadSession), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
        assert_eq!(machine.current_game(), Some(1));
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn opponents_without_champions_are_read_again_until_their_champions_are_known() {
        // W-11: w ARAM: Chaos przeciwnicy mają niepuste `puuid`, ale `championId: 0` do ekranu
        // ładowania — sesja jest czytana dalej, aż postacie się pojawią.
        let mut machine = in_game();
        machine.step(Input::Phase("InProgress".into()));
        let Input::Session(mut hidden) = session("InProgress", 1) else {
            unreachable!()
        };
        for opponent in &mut hidden.game_data.team_two {
            opponent.champion_id = 0;
        }

        let effects = machine.step(Input::Session(hidden));

        assert!(effects.contains(&Effect::LoadSession), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");

        let effects = machine.step(session("InProgress", 1));

        assert!(!effects.contains(&Effect::LoadSession), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
        assert_eq!(machine.current_game(), Some(1));
        assert_eq!(machine.view(), View::Now);
    }

    #[test]
    fn an_arena_team_with_known_champions_is_not_read_again() {
        // W-11: w Arenie druga lista jest pusta z założenia — znane postacie w pierwszej
        // wystarczają, bez ponownego odczytu.
        let mut machine = Machine::new(true);
        machine.step(Input::Phase("ChampSelect".into()));
        machine.step(game(
            "ChampSelect",
            "CHERRY",
            1700,
            30,
            vec![member("ja"), member("a")],
        ));
        machine.step(Input::Phase("GameStart".into()));

        let effects = machine.step(game(
            "GameStart",
            "CHERRY",
            1700,
            30,
            vec![member("ja"), member("a")],
        ));

        assert!(!effects.contains(&Effect::LoadSession), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
    }

    #[test]
    fn bots_without_a_puuid_do_not_keep_the_roster_unknown() {
        // W-11: bot (puste `puuid`, brak postaci) nie jest człowiekiem i nie blokuje uznania składu.
        let mut machine = in_game();
        let Input::Session(mut with_bot) = session("InProgress", 1) else {
            unreachable!()
        };
        with_bot.game_data.team_two.push(TeamPlayer {
            puuid: String::new(),
            summoner_id: 2,
            champion_id: 0,
        });

        let effects = machine.step(Input::Session(with_bot));

        assert!(!effects.contains(&Effect::LoadSession), "{effects:?}");
        assert!(effects.contains(&Effect::EmitState), "{effects:?}");
    }
}
