//! Pętla pracy aplikacji: odnajduje klienta League, śledzi fazę gry i sesję,
//! wykonuje efekty automatu stanów i wysyła zdarzenia do interfejsu.
//! Wszystkie żądania do klienta są tylko do odczytu.

use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{self, MissedTickBehavior};

use crate::db::Db;
use crate::db::matches::{
    delete_synthetic_skeletons, delete_unfinished, get_match, has_match, upsert_skeleton,
};
use crate::error::{AppError, AppResult, LcuError};
use crate::journal;
use crate::lcu::finder::Credentials;
use crate::lcu::raw::{
    ChampSelectPlayer, ChampSelectSession, CurrentSummoner, GameflowGameData, GameflowSession,
    Lobby, LobbyMember, QueueInfo, Summoner, TeamPlayer,
};
use crate::lcu::ws::{LcuEvent, ReconnectPolicy, WS_PHASE_EVENTS};
use crate::matches::{Saved, skeleton_from_session};
use crate::model::{AppState, LobbyView, MatchRecord, Problem, ProblemKind};
use crate::queues::display_name;
use crate::sync::{Filtered, account_of, backfill_missing_filtered, queue_names};

use super::lobby::{LobbyPerson, build_lobby, is_lobby_phase, lobby_stays};
use super::now::build_now;
use super::postgame::build_postgame;
use super::sound::{PartyMember, SilentSound, SoundPlayer, SoundTracker};
use super::source::{EventFeed, LiveSource, Source};
use super::state::{
    Effect, Input, Machine, NamesLoaded, NamesTarget, PHASE_CHAMP_SELECT, View, is_end_phase,
    is_in_game_phase, is_ongoing_phase,
};

/// Tryby gry klienta dla ARAM: `KIWI` (ARAM: Chaos) i `ARAM`.
const GAME_MODES_ARAM: [&str; 2] = ["KIWI", "ARAM"];
const GAME_MODE_ARAM_CHAOS: &str = "KIWI";
/// Wartość `synthetic_game_id`, gdy syntetycznego wyboru ARAM nie ma.
const NO_SYNTHETIC_GAME: i64 = 0;

/// Wysyła zdarzenie do interfejsu; `payload` to JSON.
pub trait Emitter {
    fn emit(&self, event: &'static str, payload: &str);
}

/// Odstępy pętli; wartości produkcyjne w [`Timing::default`], testy podają milisekundy.
#[derive(Debug, Clone)]
pub struct Timing {
    /// Odstęp między sprawdzeniami, czy klient działa, i między odpytaniami fazy bez WebSocketu.
    pub tick: Duration,
    /// Najmniejszy odstęp między dwoma odczytami sesji tego samego meczu.
    pub session_reload: Duration,
    /// Odstępy przed kolejnymi pytaniami o pełny mecz.
    pub stats_delays: Vec<Duration>,
    /// Odstęp między pytaniami o konto klienta, który już odpowiada, a jeszcze się nie loguje.
    pub account_wait: Duration,
    /// Przerwa między kolejnymi pytaniami o nazwy graczy (sesja i lobby) — żeby nie słać ich
    /// do klienta jednym ciągiem.
    pub name_pause: Duration,
    /// Polityka ponownych połączeń gniazda zdarzeń.
    pub reconnect: ReconnectPolicy,
    /// Co jaki czas faza jest sprawdzana żądaniem także przy ruchliwym gnieździe zdarzeń.
    pub phase_check: Duration,
    /// Jak długo klient może być nieobecny albo niedostępny, zanim ekrany gry ustąpią ekranowi
    /// stanu [zgłoszenie 9, pkt 15]; krótsza przerwa (restart klienta) meczu z ekranu nie zdejmuje.
    pub absent_after: Duration,
    /// Jak długo ekran „Koniec gry” zostaje bez aktywności gracza, zanim ustąpi ekranowi „Teraz”
    /// [zgłoszenie 9, pkt 8]; zegar startuje od nowa przy zapisie statystyk i przy każdej akcji
    /// przy polu notatki, a stoi, dopóki jakieś pole notatki jest otwarte.
    pub postgame_idle: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        let minute = Duration::from_secs(60);
        let limit = minute * 10;
        // Ostatnia próba musi wypaść najpóźniej w 10 minut po końcu gry [design §7.3 pkt 5,
        // §15 pkt 3]: harmonogram 5, 10, 20, 40 s, potem co minutę aż do wyniku poniżej 10 minut.
        let mut stats_delays = vec![minute / 12, minute / 6, minute / 3, minute * 2 / 3];
        while stats_delays.iter().sum::<Duration>() + minute <= limit {
            stats_delays.push(minute);
        }
        Self {
            tick: minute / 12,
            session_reload: Duration::from_secs(2),
            stats_delays,
            account_wait: Duration::from_secs(5),
            name_pause: Duration::from_millis(150),
            reconnect: ReconnectPolicy::default(),
            phase_check: Duration::from_secs(30),
            absent_after: minute / 6,
            postgame_idle: minute / 2,
        }
    }
}

/// Ile przerw między pytaniami o konto wytrzyma program, gdy klient już odpowiada, a jeszcze się
/// nie loguje (zgłoszenie 9, pkt 4): pytań jest o jedno więcej. Po tym milknie do następnej
/// zmiany fazy — pytania do klienta nie mogą iść bez końca.
pub const ACCOUNT_RETRIES: u8 = 12;

/// Ile razy z rzędu odczyt sesji może zostać powtórzony, zanim aplikacja przestanie pytać
/// (klient nie zdążył zaktualizować sesji albo chwilowo nie odpowiada).
pub const SESSION_RETRIES: u8 = 6;

/// Co ile tyknięć odczyt sesji wraca wolnym tempem, gdy szybkie próby się skończyły, a faza gry
/// trwa bez meczu bieżącego [zgłoszenie 9, pkt 13]: jedno żądanie na dwa tyknięcia — kończy je
/// zmiana fazy, mecz bieżący, a w fazach po meczu także pierwsza dostarczona sesja tej fazy
/// (patrz `SessionReads::session_epoch`).
pub const SLOW_SESSION_EVERY: u8 = 2;

/// Co ile tyknięć lobby jest czytane w wolnym tempie — bez gniazda zdarzeń albo przy gnieździe,
/// które milczy [spec 2026-12-25, §5].
pub const LOBBY_POLL_EVERY: u8 = 2;

/// Ile razy z rzędu nieudany odczyt lobby — z innego powodu niż brak lobby — jest powtarzany na
/// następnych tyknięciach, po jednym na tyknięcie [zgłoszenie 12, pkt 7]. Potem program czeka na
/// zdarzenie gniazda albo na siatkę co `phase_check`; udany odczyt, brak lobby (404), zmiana fazy
/// i powrót klienta licznik od nowa.
pub const LOBBY_RETRIES: u8 = 5;

/// Ile razy pytanie o nazwę gracza może się nie udać, zanim program odpuści: w sesji do końca
/// meczu, w lobby póki ta osoba jest w składzie. Nieudane nazwy są ponawiane przy kolejnych
/// odczytach sesji/lobby, z przerwą `name_pause` między pytaniami [W-5].
pub const NAME_RETRIES: u8 = 3;

/// Kanał, którym komendy interfejsu podają automatu wejścia (np. otwarcie „Historia”).
pub type InputSender = UnboundedSender<Input>;

/// Zgłaszanie zadań w tle: zdarzenie `error` (komunikat w JSON) trafia do pętli jako wejście
/// `Problem`, zamiast znikać bez odbiorcy.
struct FailureReporter(InputSender);

impl Emitter for FailureReporter {
    fn emit(&self, event: &'static str, payload: &str) {
        if event == "error" {
            let text =
                serde_json::from_str::<String>(payload).unwrap_or_else(|_| payload.to_string());
            let _ = self.0.send(Input::Problem(text));
        }
    }
}

pub struct Supervisor<S: Source = LiveSource> {
    db: Arc<Db>,
    source: PhantomData<fn() -> S>,
    /// Tryb demo: stan aplikacji niesie znacznik dla interfejsu.
    demo: bool,
    emitter: Arc<dyn Emitter + Send + Sync>,
    timing: Timing,
    websocket: bool,
    setup_done: bool,
    /// Ustawienie „Pokaż okno aplikacji po wykryciu gry”: czy okno ma się pokazać i dostać fokus.
    wake_on_game: Arc<AtomicBool>,
    /// Ustawienie „Dźwięk przy znanym graczu”; wspólne z komendą ustawień.
    sound_on_known_player: Arc<AtomicBool>,
    /// Odtwarzacz pikacza: produkcja podaje `WindowsSound`, testy domyślnie ciszę.
    sound_player: Arc<dyn SoundPlayer>,
    input: UnboundedSender<Input>,
    receiver: UnboundedReceiver<Input>,
    /// Identyfikator syntetycznej sesji ARAM [zgłoszenie 19] — ujemny, stały na czas wyboru;
    /// czyszczony przy realnym meczu.
    synthetic_game_id: AtomicI64,
}

/// Poznane nazwy graczy bieżącego meczu, pytania w locie i nieudane próby (limit
/// [`NAME_RETRIES`]) [W-5].
#[derive(Default)]
struct MatchNames {
    /// Nazwy (klucz: `puuid`).
    by_puuid: HashMap<String, Summoner>,
    /// Mecz, dla którego poznano nazwy.
    game: Option<i64>,
    /// Ile razy pytanie o nazwę danego gracza się nie udało (limit [`NAME_RETRIES`]).
    attempts: HashMap<String, u8>,
    /// Gracze, o których nazwę pytamy teraz w zadaniu w tle.
    in_flight: HashSet<String>,
    /// Ostatnia przyjęta sesja — migawka do ponownego zapisu szkieletu, gdy dojdą nazwy.
    last_session: Option<GameflowSession>,
}

/// Kolejka pytań o nazwy graczy [W-5]: zadania w tle pytają po kolei, z przerwą `name_pause`
/// przed każdym pytaniem — wspólną dla sesji i lobby, dzięki czemu pytania nie idą do klienta
/// jednym ciągiem.
struct NamePacer {
    lock: AsyncMutex<()>,
}

impl NamePacer {
    fn new() -> Self {
        Self {
            lock: AsyncMutex::new(()),
        }
    }

    async fn summoner<S: Source>(
        &self,
        lcu: &S,
        pause: Duration,
        summoner_id: u64,
    ) -> Option<Summoner> {
        let _turn = self.lock.lock().await;
        if !pause.is_zero() {
            time::sleep(pause).await;
        }
        lcu.summoner(summoner_id).await.ok()
    }
}

/// Stan odczytów sesji meczu: umówione ponowienie, liczniki i epoki.
struct SessionReads {
    /// Odczyt sesji umówiony na termin `pending_at` [W-4].
    pending: bool,
    /// Termin umówionego odczytu sesji — `last_load + session_reload`, żeby bramka 2 s nie
    /// czekała na następne tyknięcie; trzymany w stanie, więc przerwanie `select!` go nie gubi.
    pending_at: Option<Instant>,
    /// Ponowne odczyty sesji z rzędu bez rezultatu (limit [`SESSION_RETRIES`]).
    retries: u8,
    /// Wynik odczytu sesji czeka w kolejce wejść na podanie automatowi — wolny odczyt nie może
    /// wtedy wystartować drugi raz (np. w wyborze postaci objąłby jeszcze `current_game == None`
    /// i wygenerował nowy syntetyczny identyfikator) [reinkarnacja wyboru ARAM].
    result_pending: bool,
    /// Zmienia się przy każdym wejściu fazy: odczyt sesji rozpoczęty przed zmianą jest przestarzały.
    phase_epoch: u64,
    last_load: Option<Instant>,
    /// Tyknięcia od ostatniego odczytu sesji w wolnym tempie (patrz [`SLOW_SESSION_EVERY`]).
    slow_ticks: u8,
    /// Faza (numer zmiany fazy), w której sesja była ostatnio podana automatu albo uznana
    /// za nieprzydatną — w fazach po meczu wolne odczyty kończą się po jednym.
    session_epoch: Option<u64>,
}

impl SessionReads {
    fn new() -> Self {
        Self {
            pending: false,
            pending_at: None,
            retries: 0,
            result_pending: false,
            phase_epoch: 0,
            last_load: None,
            slow_ticks: 0,
            session_epoch: None,
        }
    }

    /// Nowa faza: odczyty sesji rozpoczęte przed nią są przestarzałe, licznik startuje od nowa,
    /// a odczyt nowej fazy idzie od razu (bez czekania na bramkę `session_reload`) [W-4].
    fn new_phase(&mut self) {
        self.phase_epoch += 1;
        self.retries = 0;
        self.pending = false;
        self.pending_at = None;
        self.result_pending = false;
        self.last_load = None;
        self.slow_ticks = 0;
    }
}

/// Stan odczytów lobby i zapamiętane z nich dane.
struct LobbyReads {
    /// Ostatni obraz lobby wysłany interfejsowi [spec 2026-12-25]: zostaje też w fazach
    /// przedgry meczu, dopóki nie przyjdą karty meczu.
    view: Option<LobbyView>,
    /// Kolejka z ostatnio widzianego lobby — w ARAMie sesja wyboru postaci jej nie niesie
    /// [zgłoszenie 19].
    queue_id: Option<i64>,
    /// Tryb gry z ostatnio widzianego lobby — `KIWI` to ARAM [zgłoszenie 20]: zostaje na czas
    /// wyboru, żeby znać tryb, zanim klient poda sesję gameflow (w ARAM: Chaos odpowiedź bywa
    /// sesją poprzedniego meczu, a postacie przychodzą dopiero kilkanaście sekund po starcie).
    game_mode: Option<String>,
    /// Kiedy lobby było ostatnio czytane (przerwa między odczytami jak przy sesji).
    last_load: Option<Instant>,
    /// Zdarzenie lobby przyszło w czasie przerwy: odczyt na najbliższym tyknięciu.
    pending: bool,
    /// Tyknięcia od ostatniego odczytu lobby w wolnym tempie (patrz [`LOBBY_POLL_EVERY`]).
    ticks: u8,
    /// Pozostałe ponowienia nieudanego odczytu lobby (limit [`LOBBY_RETRIES`]).
    retries: u8,
    /// Nieudany odczyt lobby umówił ponowienie: następne tyknięcie czyta lobby jeszcze raz.
    retrying: bool,
    /// Poznane nazwy osób z lobby (klucz: `puuid`). Nieudane zapytanie nie jest zapamiętywane —
    /// przy następnym odczycie lobby jest próbowane znów, z limitem [`NAME_RETRIES`] na osobę.
    names: HashMap<String, (String, String)>,
    /// Ile razy pytanie o nazwę danej osoby z lobby się nie udało (limit [`NAME_RETRIES`]).
    attempts: HashMap<String, u8>,
    /// Osoby, o których nazwę pytamy teraz w zadaniu w tle.
    in_flight: HashSet<String>,
    /// Ostatnie lobby z klienta — skład i konfiguracja do przebudowy obrazu po dojściu nazw
    /// [W-5]. Czyszczone razem z obrazem lobby.
    last_lobby: Option<Lobby>,
    /// Identyfikator kolejki → opis z klienta, czytany raz na połączenie (to duża odpowiedź;
    /// pusta mapa — nie udało się).
    queue_names: Option<HashMap<i64, String>>,
    /// Zapasowa nazwa kolejki z opisu w sesji gameflow: `(identyfikator, opis)`.
    session_queue: Option<(i64, String)>,
    /// Sesja gameflow już pytana o zapasową nazwę kolejki (najwyżej raz na połączenie).
    session_queue_asked: bool,
    /// Skład lobby bez użytkownika — osoby z bieżącej partii nigdy nie wywołują pikacza.
    /// Przeżywa wejście w grę (czyszczony przy braku lobby, zniknięciu klienta, resecie/importcie).
    party: Vec<PartyMember>,
}

impl LobbyReads {
    fn new() -> Self {
        Self {
            view: None,
            queue_id: None,
            game_mode: None,
            last_load: None,
            pending: false,
            ticks: 0,
            retries: LOBBY_RETRIES,
            retrying: false,
            names: HashMap::new(),
            attempts: HashMap::new(),
            in_flight: HashSet::new(),
            last_lobby: None,
            queue_names: None,
            session_queue: None,
            session_queue_asked: false,
            party: Vec::new(),
        }
    }

    /// Nazwa kolejki znana z pamięci klienta albo z opisu w sesji gry.
    fn known_queue_name(&self, queue_id: i64) -> String {
        if let Some(name) = self
            .queue_names
            .as_ref()
            .and_then(|names| names.get(&queue_id))
        {
            return name.clone();
        }
        self.session_queue
            .as_ref()
            .filter(|(id, _)| *id == queue_id)
            .map(|(_, description)| description.clone())
            .unwrap_or_default()
    }
}

/// Stan żyjący między krokami automatu (poza samym automatem).
struct Live<S> {
    machine: Machine,
    connected: bool,
    /// Czy wynik sprawdzenia klienta jest już znany (udane połączenie albo niedostępny).
    client_checked: bool,
    creds: Option<Credentials>,
    lcu: Option<Arc<S>>,
    account: Option<CurrentSummoner>,
    names: MatchNames,
    /// Szkielety czekające na wykonanie efektu `SaveSkeleton`.
    skeletons: HashMap<i64, MatchRecord>,
    session: SessionReads,
    stats_tasks: Vec<StatsTask>,
    /// Zadania pytań o nazwy graczy (sesja i lobby) [W-5].
    names_tasks: Vec<NamesTask>,
    /// Wspólna kolejka pytań o nazwy — przerwa `name_pause` między każdymi dwoma pytaniami.
    name_pacer: Arc<NamePacer>,
    /// Czy uzupełnianie braków właśnie działa w tle (naraz jedno).
    backfill_running: bool,
    /// Zadanie uzupełniania braków i jego znacznik przerwania: czekanie na konto klienta trwa
    /// do minuty, więc zniknięcie klienta musi je przerwać, żeby po ponownym połączeniu nie
    /// został po nim błąd ani przejęte miejsce.
    backfill_task: Option<JoinHandle<()>>,
    backfill_cancelled: Arc<AtomicBool>,
    /// Klient jeszcze się nie loguje: uzupełnianie braków ruszy od nowa przy następnej zmianie
    /// fazy (zgłoszenie 9, pkt 4).
    account_pending: bool,
    /// Mecze niepodlegające zapisowi (np. sami boty) — uzupełnianie nie pyta o nie ponownie.
    filtered: Arc<Filtered>,
    /// Problem zgłoszony interfejsowi: klient niedostępny albo nieudana operacja.
    problem: Option<Problem>,
    /// Od kiedy trwa połączenie z klientem — do wpisu w dzienniku, gdy znika.
    connected_at: Option<Instant>,
    /// Import ZIP podmienia bazę: do `DatabaseReplaced` nie ruszamy zadań tła ani odczytów
    /// sesji/lobby, żeby nie pisać do podmienianej bazy.
    restoring: bool,
    /// „Usuń wszystkie dane” trwa na ekranie pierwszego uruchomienia: do `SetupCompleted` nie
    /// czytamy sesji ani lobby, żeby spóźnione fazy/odczyty sprzed resetu nie zapisały szkieletu
    /// z powrotem [recenzja przedwydaniowa].
    reset_pending: bool,
    /// Proces klienta istnieje, a połączenie się nie udaje — licznik do wpisu w dzienniku
    /// (pierwszy taki przypadek z rzędu, potem co dwunasty).
    unreachable: Throttle,
    /// Nieudane sprawdzenie fazy żądaniem — licznik do wpisu w dzienniku jak wyżej.
    phase_check_failed: Throttle,
    /// Kiedy faza była ostatnio sprawdzana żądaniem.
    last_phase_check: Option<Instant>,
    /// Czy gniazdo zdarzeń milczało przy ostatnim tyknięciu (do wpisu w dzienniku o zmianie).
    stream_silent: bool,
    /// Od kiedy klient jest nieobecny albo niedostępny bez przerwy (do progu [`Timing::absent_after`]).
    unusable_since: Option<Instant>,
    /// Czy dla obecnej nieobecności klienta ekrany gry już ustąpiły (raz na nieobecność).
    absence_settled: bool,
    /// Ostatnia aktywność na ekranie „Koniec gry” — pokazanie ekranu, zapis statystyk albo akcja
    /// gracza przy polu notatki (do czasu [`Timing::postgame_idle`]).
    postgame_active_since: Option<Instant>,
    /// Czy na ekranie „Koniec gry” jest otwarte pole notatki: zegar bezczynności wtedy stoi
    /// (słowa użytkownika z 2026-12-23 — „gdy otwarto edytor, resetuj zegar i startuj dopiero
    /// po zapisaniu”).
    postgame_editing: bool,
    lobby: LobbyReads,
    /// Pamięć i reguły pikacza o znanym graczu (bieżący mecz, skład lobby, ogłoszeni).
    sound: SoundTracker,
}

struct StatsTask {
    game_id: i64,
    handle: JoinHandle<()>,
}

/// Zadanie pytań o nazwy z celem: po zmianie meczu przerywamy tylko pytania sesji starego
/// meczu, a pytania lobby zostawiamy nietknięte [W-5].
struct NamesTask {
    target: NamesTarget,
    handle: JoinHandle<()>,
}

/// Licznik „pierwszy raz, potem co dwunasty" do wpisów w dzienniku, które powtarzają się co
/// tyknięcie: zapisuje, że zdarzenie przyszło, i mówi, czy teraz należy je zapisać.
#[derive(Debug, Default)]
struct Throttle(u16);

impl Throttle {
    /// Liczy zdarzenie; `true` przy pierwszym i przy każdym dwunastym dalej (13., 25., 37.…).
    /// Licznik zawija się po zakresie, żeby stan trwający dłużej niż 91 godzin nie uciszył
    /// dziennika na stałe.
    fn tick(&mut self) -> bool {
        self.0 = self.0.wrapping_add(1);
        self.0 % 12 == 1
    }

    /// Ile zdarzeń z rzędu policzono (do wpisu w dzienniku — mówi, jak długo trwa stan).
    fn count(&self) -> u16 {
        self.0
    }
}

/// Wynik próby złożenia sesji wyboru ARAM z sesji wyboru postaci.
enum ChampPick {
    /// Sesja przejściowa wyboru ARAM.
    Aram(GameflowSession),
    /// Klient nie ma sesji wyboru postaci (404) — poza wyborem.
    NoSession,
    /// Sesja wyboru postaci jest, ale nie w kształcie ARAM (klasyczny wybór): skład da sesja gameflow.
    NotAram,
    /// W sesji wyboru nie da się rozpoznać lokalnego gracza (brak komórki i identyfikatora
    /// przywoływacza konta): skład bez niego dałby 6 kart z „Ty” bez postaci — ponawiamy.
    NoLocal,
    /// Odczyt sesji wyboru postaci się nie udał.
    Failed(AppError),
}

/// Wynik odczytu sesji w wyborze postaci: czy skład pochodzi z sesji wyboru postaci.
enum PickOutcome {
    /// Sesja gameflow jest właściwa (nie próbujemy składu z wyboru postaci).
    NotPicking,
    /// Wybór postaci dał sesję przejściową albo powód odrzucenia.
    Picked(ChampPick),
    /// Odczyt wstrzymany: ponowienie umówione.
    Retry,
}

impl<S> Live<S> {
    fn new(setup_done: bool, wake_on_game: Arc<AtomicBool>) -> Self {
        Self {
            machine: Machine::new(setup_done).with_wake_on_game(wake_on_game),
            connected: false,
            client_checked: false,
            creds: None,
            lcu: None,
            account: None,
            names: MatchNames::default(),
            skeletons: HashMap::new(),
            session: SessionReads::new(),
            stats_tasks: Vec::new(),
            names_tasks: Vec::new(),
            name_pacer: Arc::new(NamePacer::new()),
            backfill_running: false,
            backfill_task: None,
            backfill_cancelled: Arc::new(AtomicBool::new(false)),
            account_pending: false,
            filtered: Arc::new(Filtered::new()),
            problem: None,
            connected_at: None,
            restoring: false,
            reset_pending: false,
            unreachable: Throttle::default(),
            phase_check_failed: Throttle::default(),
            last_phase_check: None,
            stream_silent: false,
            unusable_since: None,
            absence_settled: false,
            postgame_active_since: None,
            postgame_editing: false,
            lobby: LobbyReads::new(),
            sound: SoundTracker::default(),
        }
    }

    /// Proces klienta istnieje, a połączenie się nie udaje: do dziennika trafia pierwszy taki
    /// tyknięcie z rzędu i potem co dwunasty — nie każdy.
    fn note_unreachable(&mut self, error: &AppError) {
        if self.unreachable.tick() {
            journal::log(
                "client",
                format!(
                    "unreachable kind={} ticks={}",
                    error.kind(),
                    self.unreachable.count()
                ),
            );
        }
    }
}

impl Supervisor<LiveSource> {
    /// Supervisor nad prawdziwym klientem League.
    pub fn new(db: Arc<Db>, emitter: Arc<dyn Emitter + Send + Sync>) -> Self {
        Self::with_source(db, emitter)
    }
}

impl<S: Source> Supervisor<S> {
    /// Supervisor nad dowolnym źródłem danych (np. symulatorem trybu demo).
    pub fn with_source(db: Arc<Db>, emitter: Arc<dyn Emitter + Send + Sync>) -> Self {
        let (input, receiver) = unbounded_channel();
        Self {
            source: PhantomData,
            demo: false,
            db,
            emitter,
            timing: Timing::default(),
            websocket: true,
            setup_done: true,
            wake_on_game: Arc::new(AtomicBool::new(false)),
            sound_on_known_player: Arc::new(AtomicBool::new(false)),
            sound_player: Arc::new(SilentSound),
            input,
            receiver,
            synthetic_game_id: AtomicI64::new(NO_SYNTHETIC_GAME),
        }
    }

    pub fn with_timing(mut self, timing: Timing) -> Self {
        self.timing = timing;
        self
    }

    /// `false` wymusza odpytywanie fazy zamiast gniazda zdarzeń.
    pub fn with_websocket(mut self, enabled: bool) -> Self {
        self.websocket = enabled;
        self
    }

    pub fn with_setup_done(mut self, done: bool) -> Self {
        self.setup_done = done;
        self
    }

    /// Podaje ustawienie „Pokaż okno aplikacji po wykryciu gry”; wspólne z poleceniem ustawień,
    /// bo da się je zmienić w trakcie działania.
    pub fn with_wake_on_game(mut self, wake: Arc<AtomicBool>) -> Self {
        self.wake_on_game = wake;
        self
    }

    /// Ustawienie „Dźwięk przy znanym graczu”; wspólne z komendą ustawień.
    pub fn with_sound_on_known_player(mut self, on: Arc<AtomicBool>) -> Self {
        self.sound_on_known_player = on;
        self
    }

    /// Odtwarzacz pikacza; produkcja podaje `WindowsSound`, testy domyślnie ciszę.
    pub fn with_sound_player(mut self, player: Arc<dyn SoundPlayer>) -> Self {
        self.sound_player = player;
        self
    }

    /// Oznacza stan aplikacji jako demo (znacznik w pasku okna).
    pub fn in_demo(mut self, demo: bool) -> Self {
        self.demo = demo;
        self
    }

    /// Uchwyt do podawania wejść automatu z komend interfejsu.
    pub fn input(&self) -> InputSender {
        self.input.clone()
    }

    /// Działa bez końca: `creds_source` mówi, czy klient League działa i jakie ma poświadczenia.
    pub async fn run(mut self, creds_source: Arc<dyn Fn() -> Option<Credentials> + Send + Sync>) {
        let (discarded, spare) = unbounded_channel();
        let mut receiver = std::mem::replace(&mut self.receiver, spare);
        drop(discarded);
        let mut live = Live::new(self.setup_done, self.wake_on_game.clone());
        // Szkielety syntetyczne ARAM [zgłoszenie 19] mają ujemne identyfikatory: zamknięcie
        // programu w trakcie wyboru zostawia nieukończony wiersz — na starcie znika. Błąd
        // sprzątania (zablokowana baza, błąd SQL) trafia do dziennika z przyczyną.
        let cleaned = self
            .db
            .lock()
            .and_then(|conn| delete_synthetic_skeletons(&conn));
        match cleaned {
            Ok(removed) => journal::log("startup", format!("cleanup removed={removed}")),
            Err(error) => journal::log("startup", format!("cleanup failed kind={}", error.kind())),
        }
        let mut tick = time::interval(self.timing.tick);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        // Zgłoszenie 17: przy starcie bez klienta maszyna niczym się nie zmienia, więc bez
        // jednorazowej emisji stan startowy nie leci nigdy — „Teraz” zostaje czarne do przełączenia
        // zakładki. Stan startowy leci raz w każdej sytuacji startu: bez klienta — od razu z
        // `client_checked = true` (ekran „klient wyłączony”), a gdy klient działa — neutralny
        // (`client_checked = false`), żeby „Teraz” od pierwszego momentu czekało, a nie mignęło
        // „klientem wyłączonym”.
        let mut boot_state_sent = false;

        loop {
            let Some(creds) = find_creds(&creds_source).await else {
                // Start bez klienta to nieobecność jak każda inna: `ClientAbsent` ma zadziałać po
                // `absent_after`, a nie dopiero po pierwszym zniknięciu klienta.
                live.unusable_since.get_or_insert_with(Instant::now);
                let checked_now = !live.client_checked;
                live.client_checked = true;
                if !boot_state_sent || checked_now {
                    self.emit_state(&live);
                    boot_state_sent = true;
                }
                self.client_unusable(&mut live).await;
                self.idle(&mut receiver, &mut live, tick.tick()).await;
                self.check_postgame_idle(&mut live).await;
                continue;
            };
            if !boot_state_sent {
                // Są poświadczenia, ale klient jeszcze nie odpowiedział: stan neutralny.
                self.emit_state(&live);
                boot_state_sent = true;
            }
            let (source, mut events) =
                match S::open(&creds, self.timing.reconnect, self.websocket).await {
                    Ok(opened) => opened,
                    Err(error) => {
                        // Proces klienta działa, ale połączenie się nie udaje.
                        live.note_unreachable(&error);
                        self.set_problem(
                            &mut live,
                            Some(Problem::unreachable(unreachable_text(&error))),
                        );
                        self.client_unusable(&mut live).await;
                        self.idle(&mut receiver, &mut live, tick.tick()).await;
                        self.check_postgame_idle(&mut live).await;
                        continue;
                    }
                };
            let source = Arc::new(source);

            // Pierwsze zapytanie jeszcze przed połączeniem: klient, który nie odpowiada albo
            // odrzuca poświadczenia, jest „niedostępny”, a nie „połączony”.
            let phase = source.phase().await;
            if let Err(error) = &phase
                && client_gone(error)
            {
                live.note_unreachable(error);
                self.set_problem(
                    &mut live,
                    Some(Problem::unreachable(unreachable_text(error))),
                );
                self.client_unusable(&mut live).await;
                self.idle(&mut receiver, &mut live, tick.tick()).await;
                self.check_postgame_idle(&mut live).await;
                continue;
            }
            // Najpierw „połączony”, dopiero potem kasowanie „niedostępny”: inaczej interfejs
            // dostaje na moment stan „klient wyłączony”.
            live.client_checked = true;
            live.connected = true;
            live.unreachable = Throttle::default();
            live.phase_check_failed = Throttle::default();
            live.unusable_since = None;
            live.absence_settled = false;
            if live
                .problem
                .as_ref()
                .is_some_and(|problem| problem.kind == ProblemKind::Unreachable)
            {
                self.set_problem(&mut live, None);
            }

            live.creds = Some(creds);
            live.lcu = Some(source.clone());
            live.account = None;
            live.connected_at = Some(Instant::now());
            journal::log(
                "client",
                format!(
                    "connected stream={}",
                    if events.is_some() {
                        "events"
                    } else {
                        "polling"
                    }
                ),
            );
            self.apply(&mut live, Input::Connected).await;
            // Faza gry nie zawsze wywołuje efekt (np. „ChampSelect” tylko czyta sesję), a interfejs
            // ma ją znać od razu; zmianę fazy spoczynku podaje sam automat.
            if let Ok(phase) = phase {
                journal::log("phase", format!("{phase} source=connect"));
                self.apply(&mut live, Input::Phase(phase)).await;
                if live.machine.phase().is_some_and(is_in_game_phase) {
                    self.emit_state(&live);
                }
            }

            // Strumień zdarzeń bywa wymieniany: po zakończeniu [W-6] albo po nieudanym pierwszym
            // otwarciu [W-1] pętla odpytywania działa dalej, a nowy feed otwierało w tle zadanie
            // z odstępem od `initial` do `max` — handshake nie może blokować pętli.
            let mut open_backoff = self.timing.reconnect.initial;
            let mut open_retry_at = (self.websocket && WS_PHASE_EVENTS && events.is_none())
                .then(|| time::Instant::now() + open_backoff);
            let mut opening: Option<Opening> = None;
            let mut open_failed = Throttle::default();

            // Powód zakończenia połączenia, gdy zrywa je coś innego niż zniknięcie procesu.
            let ended: &'static str;
            loop {
                let want_events = self.websocket && WS_PHASE_EVENTS && events.is_none();
                // Termin zegara bezczynności „Koniec gry”: liczony od ostatniej aktywności
                // (pokazanie ekranu, zapis statystyk, akcja przy notatce), a otwarte pole notatki
                // wstrzymuje zegar [W-8]. Wyliczany na nowo w każdej iteracji, więc każda zmiana
                // `postgame_active_since` przesuwa termin.
                let postgame_deadline =
                    if live.machine.view() == View::Postgame && !live.postgame_editing {
                        live.postgame_active_since
                            .map(|since| since + self.timing.postgame_idle)
                    } else {
                        None
                    };
                tokio::select! {
                    input = receiver.recv() => {
                        let Some(input) = input else {
                            if let Some(opening) = opening.take() {
                                opening.task.abort();
                            }
                            return;
                        };
                        self.apply(&mut live, input).await;
                    }
                    // Termin kolejnej próby otwarcia strumienia — otwiera je zadanie w tle.
                    _ = wait_open_deadline(open_retry_at), if want_events && opening.is_none() => {
                        let (sender, result) = oneshot::channel();
                        let source = source.clone();
                        let policy = self.timing.reconnect;
                        let task = tokio::spawn(async move {
                            let opened = S::open_events(&source, policy).await;
                            let _ = sender.send(opened);
                        });
                        open_retry_at = None;
                        opening = Some(Opening { task, result });
                    }
                    // Wynik próby otwarcia strumienia w tle.
                    result = wait_opening(&mut opening), if opening.is_some() => {
                        if let Some(opening) = opening.take() {
                            let _ = opening.task.await;
                        }
                        match result {
                            Some(Ok(feed)) => {
                                journal::log("stream", "connected");
                                events = Some(feed);
                                open_failed = Throttle::default();
                                open_backoff = self.timing.reconnect.initial;
                                open_retry_at = None;
                                // Po powrocie strumienia faza jest pytana od razu — jedno żądanie
                                // na ponowne otwarcie gniazda: bez gniazda zmianę fazy łapało
                                // tylko tyknięcie, a z gniazdem siatką jest `phase_check` (do
                                // 30 s), więc bez tego odczytu interfejs czekałby na nią. Odczyt
                                // liczy się jako sprawdzenie fazy, żeby siatka nie dublowała
                                // żądania (przy gnieździe ruchliwym — do `phase_check`).
                                live.last_phase_check = Some(Instant::now());
                                match source.phase().await {
                                    Ok(phase) => {
                                        if live.machine.phase() != Some(phase.as_str()) {
                                            journal::log(
                                                "phase",
                                                format!("{phase} source=connect"),
                                            );
                                            self.apply(&mut live, Input::Phase(phase)).await;
                                        }
                                        // Jak przy połączeniu: stan fazy gry wysyła supervisor,
                                        // zmianę fazy spoczynku — sam automat.
                                        if live.machine.phase().is_some_and(is_in_game_phase) {
                                            self.emit_state(&live);
                                        }
                                    }
                                    Err(error) if client_gone(&error) => {
                                        // Klient zniknął albo odrzuca poświadczenia: koniec tego
                                        // połączenia, tak jak przy odczycie z siatki niżej.
                                        ended = "request-failed";
                                        break;
                                    }
                                    Err(error) => {
                                        // Inny błąd odczytu (np. odpowiedź klienta w nieoczekiwanym
                                        // kształcie): połączenie i strumień zostają, a dziennik
                                        // mówi o nieudanym odczycie raz na dwanaście prób — jak
                                        // siatka `phase_check` niżej.
                                        if live.phase_check_failed.tick() {
                                            journal::log(
                                                "phase-check",
                                                format!("failed kind={}", error.kind()),
                                            );
                                        }
                                    }
                                }
                            }
                            Some(Err(error)) => {
                                if open_failed.tick() {
                                    journal::log(
                                        "stream",
                                        format!("retry-failed kind={}", error.kind()),
                                    );
                                }
                                open_backoff = open_backoff
                                    .saturating_mul(2)
                                    .min(self.timing.reconnect.max);
                                open_retry_at = Some(time::Instant::now() + open_backoff);
                            }
                            None => {}
                        }
                    }
                    event = next_event(events.as_mut()), if events.is_some() => {
                        match event {
                            Some(LcuEvent::PhaseChanged(phase)) => {
                                // Dziennik tylko przy prawdziwej zmianie fazy: duplikat zdarzenia
                                // nie zaśmieca wpisów, ale i tak idzie do automatu [W-3].
                                if live.machine.phase() != Some(phase.as_str()) {
                                    journal::log("phase", format!("{phase} source=event"));
                                }
                                self.apply(&mut live, Input::Phase(phase)).await;
                            }
                            // Ktoś wszedł do lobby albo z niego wyszedł: lobby czytane od nowa,
                            // ale tylko wtedy, gdy faza klienta mówi, że lobby jest.
                            Some(LcuEvent::LobbyChanged) => {
                                if live.machine.phase().is_some_and(is_lobby_phase) {
                                    self.load_lobby(&mut live).await;
                                }
                            }
                            Some(LcuEvent::Other) => {}
                            // Strumień wyczerpał własne ponowienia gniazda: to nie jest koniec
                            // klienta. Przechodzimy na odpytywanie fazy (co tyknięcie), połączenie,
                            // lobby i zadania zostają, a nowy feed spróbujemy otworzyć w tle [W-6].
                            None => {
                                journal::log("stream", "ended");
                                events = None;
                                open_backoff = self.timing.reconnect.initial;
                                open_retry_at = Some(time::Instant::now() + open_backoff);
                            }
                        }
                    }
                    // Termin umówionego odczytu sesji — bramka `session_reload` z terminem,
                    // nie dopiero na tyknięciu [W-4]. Termin siedzi w stanie, więc przerwanie
                    // `select!` go nie gubi.
                    _ = wait_state_deadline(live.session.pending_at) => {
                        live.session.pending_at = None;
                        if live.session.pending {
                            live.session.pending = false;
                            live.session.slow_ticks = 0;
                            // Spóźniony termin z fazy gry, która już się skończyła, nie może
                            // uzbroić odczytu w Lobby [W-13].
                            if live.machine.phase().is_some_and(is_in_game_phase) {
                                live.session.last_load = Some(Instant::now());
                                self.load_session(&mut live).await;
                            }
                        }
                    }
                    // Termin zegara bezczynności „Koniec gry” [W-8].
                    _ = wait_state_deadline(postgame_deadline) => {
                        self.check_postgame_idle(&mut live).await;
                    }
                    _ = tick.tick() => {
                        // „Koniec gry” nie zostaje ciągle [zgłoszenie 9, pkt 8]: po czasie
                        // bezczynności ustępuje ekranowi „Teraz”; akcja gracza przy polu notatki
                        // startuje zegar od nowa. Termin w connected leci też w gałęzi wyżej;
                        // sprawdzenie na tyknięciu zostaje jako siatka bezpieczeństwa.
                        self.check_postgame_idle(&mut live).await;
                        // Klient zniknął albo zmienił poświadczenia (restart): to połączenie
                        // jest nieaktualne.
                        let current = find_creds(&creds_source).await;
                        if current != live.creds {
                            ended = if current.is_none() {
                                "process-missing"
                            } else {
                                "credentials-changed"
                            };
                            break;
                        }
                        // Faza jest sprawdzana najwyżej jednym żądaniem na tyknięcie [zgłoszenie 9,
                        // pkt 13]: bez gniazda — co tyknięcie; z gniazdem — gdy milczało przez całe
                        // tyknięcie (klient przestał wysyłać zdarzenia) albo gdy od ostatniego
                        // sprawdzania minęło `phase_check` (zmienił się format zdarzeń w kliencie).
                        // Gniazdo, które milczy przez całe tyknięcie, nie dowodzi, że klient żyje;
                        // zmiana tego stanu trafia do dziennika.
                        let quiet_socket = events.as_ref().is_some_and(|feed| {
                            feed.silent_for()
                                .is_some_and(|silence| silence >= self.timing.tick)
                        });
                        if quiet_socket != live.stream_silent {
                            live.stream_silent = quiet_socket;
                            journal::log(
                                "stream",
                                if quiet_socket { "silent" } else { "active" },
                            );
                        }
                        let polling = events.is_none();
                        let silent = polling || quiet_socket;
                        let checked_lately = live
                            .last_phase_check
                            .is_some_and(|at| at.elapsed() < self.timing.phase_check);
                        if silent || !checked_lately {
                            live.last_phase_check = Some(Instant::now());
                            match source.phase().await {
                                Ok(phase) => {
                                    // Odczytana faza trafia do automatu tylko przy zmianie — inaczej
                                    // przez cały mecz sesja byłaby czytana co tyknięcie. Porównanie
                                    // z automatem (nie z poprzednim odczytem): faza podana zdarzeniem
                                    // też liczy się jako bieżąca [W-7].
                                    if live.machine.phase() != Some(phase.as_str()) {
                                        journal::log("phase", format!("{phase} source=poll"));
                                        let before = live.machine.phase().map(str::to_string);
                                        self.apply(&mut live, Input::Phase(phase)).await;
                                        // Jak przy połączeniu: stan fazy gry wysyła supervisor,
                                        // zmianę fazy spoczynku — sam automat.
                                        if live.machine.phase() != before.as_deref()
                                            && live.machine.phase().is_some_and(is_in_game_phase)
                                        {
                                            self.emit_state(&live);
                                        }
                                    }
                                }
                                Err(error) if client_gone(&error) => {
                                    ended = "request-failed";
                                    break;
                                }
                                Err(error) => {
                                    // Inny błąd (np. odpowiedź klienta w nieoczekiwanym kształcie):
                                    // dziennik ma pokazać, że siatka bezpieczeństwa nie zadziałała —
                                    // pierwszy raz z rzędu i potem co dwunasty.
                                    if live.phase_check_failed.tick() {
                                        journal::log(
                                            "phase-check",
                                            format!("failed kind={}", error.kind()),
                                        );
                                    }
                                }
                            }
                        }
                        // Lobby [spec 2026-12-25, §5]: bez gniazda i przy milczącym gnieździe raz na
                        // `LOBBY_POLL_EVERY` tyknięć; przy żywym gnieździe tylko raz na `phase_check`
                        // (o zmianach mówią zdarzenia, to jest siatka bezpieczeństwa). Umówiony
                        // odczyt też przypada na tyknięcie — najwyżej jeden odczyt na tyknięcie.
                        if live.machine.phase().is_some_and(is_lobby_phase) {
                            live.lobby.ticks = live.lobby.ticks.saturating_add(1);
                            let stale = live
                                .lobby
                                .last_load
                                .is_none_or(|at| at.elapsed() >= self.timing.phase_check);
                            // Seria ponowień nieudanego odczytu [zgłoszenie 12, pkt 7].
                            let retrying = live.lobby.retrying;
                            if live.lobby.pending
                                || retrying
                                || (silent && live.lobby.ticks >= LOBBY_POLL_EVERY)
                                || stale
                            {
                                self.load_lobby(&mut live).await;
                            }
                        } else {
                            live.lobby.ticks = 0;
                        }
                        // W fazach po meczu bez meczu bieżącego sesja jest czytana raz na zmianę
                        // fazy [D3]: wolne odczyty służą tylko temu, by ten jeden odczyt doszedł
                        // do skutku, gdyby pierwsze próby się nie udały.
                        let end_phase = live.machine.phase().is_some_and(is_end_phase);
                        let read_in_this_phase =
                            end_phase && live.session.session_epoch == Some(live.session.phase_epoch);
                        if !read_in_this_phase
                            && !live.session.result_pending
                            && live
                                .machine
                                .phase()
                                .is_some_and(is_in_game_phase)
                            && live.machine.current_game().is_none()
                            && live.machine.outside().is_none()
                        {
                            // Po wyczerpaniu szybkich prób odczyt sesji wraca wolnym tempem, dopóki
                            // trwa faza gry, a mecz nie jest bieżący [zgłoszenie 9, pkt 13].
                            live.session.slow_ticks += 1;
                            if live.session.slow_ticks >= SLOW_SESSION_EVERY {
                                live.session.slow_ticks = 0;
                                live.session.last_load = Some(Instant::now());
                                self.load_session(&mut live).await;
                            }
                        } else {
                            live.session.slow_ticks = 0;
                        }
                    }
                }
            }

            // Próba otwarcia nowego strumienia nie przeżywa tego połączenia.
            if let Some(opening) = opening.take() {
                opening.task.abort();
            }
            if live.connected {
                live.connected = false;
                // Zniknięcie procesu klienta to własny powód wpisu (ścieżka strumienia i żądania
                // też go widzą, gdy poświadczeń już nie ma).
                let reason = if find_creds(&creds_source).await.is_none() {
                    "process-missing"
                } else {
                    ended
                };
                journal::log(
                    "client",
                    format!(
                        "gone reason={reason} after_s={}",
                        live.connected_at.map_or(0, |at| at.elapsed().as_secs())
                    ),
                );
                self.apply(&mut live, Input::ClientGone).await;
                // Nieobecność liczy się od zauważenia jej, nie od następnego okrążenia pętli.
                live.unusable_since.get_or_insert_with(Instant::now);
            }
            live.lcu = None;
            self.idle(&mut receiver, &mut live, tick.tick()).await;
            self.check_postgame_idle(&mut live).await;
        }
    }

    /// „Koniec gry” nie zostaje ciągle [zgłoszenie 9, pkt 8]: po czasie bezczynności ustępuje
    /// ekranowi „Teraz”. Sprawdzane na każdym tyknięciu, także w ścieżkach bez połączenia.
    async fn check_postgame_idle(&self, live: &mut Live<S>) {
        if live.machine.view() == View::Postgame
            && !live.postgame_editing
            && live
                .postgame_active_since
                .is_some_and(|since| since.elapsed() >= self.timing.postgame_idle)
        {
            journal::log("view", "postgame-idle");
            self.apply(live, Input::PostgameIdle).await;
        }
    }

    /// Klient jest nieobecny albo nie odpowiada. Gdy trwa to bez przerwy od [`Timing::absent_after`],
    /// ekrany gry ustępują ekranowi stanu [zgłoszenie 9, pkt 15] — raz na nieobecność; krótsza
    /// przerwa (restart klienta w trakcie gry) meczu z ekranu nie zdejmuje.
    async fn client_unusable(&self, live: &mut Live<S>) {
        if live.absence_settled {
            return;
        }
        let Some(since) = live.unusable_since else {
            return;
        };
        if since.elapsed() >= self.timing.absent_after {
            live.absence_settled = true;
            journal::log(
                "client",
                format!("absent after_s={}", since.elapsed().as_secs()),
            );
            self.apply(live, Input::ClientAbsent).await;
        }
    }

    /// Czeka jeden tick, obsłużąc w tym czasie wejścia automatu.
    async fn idle(
        &self,
        receiver: &mut UnboundedReceiver<Input>,
        live: &mut Live<S>,
        duration: impl std::future::Future,
    ) {
        tokio::select! {
            input = receiver.recv() => {
                if let Some(input) = input {
                    self.apply(live, input).await;
                }
            }
            _ = duration => {}
        }
    }

    /// Podaje wejście automatu i wykonuje jego efekty po kolei.
    async fn apply(&self, live: &mut Live<S>, input: Input) {
        // Odczyt sesji rozpoczęty przed resete danych / zmianą fazy nie może już niczego zapisać,
        // nawet jeśli w kolejce wejść wyprzedził go SetupReset (epoch zmienia się w reset_all_data)
        // [recenzja przedwydaniowa].
        let input = match input {
            Input::SessionRead { epoch, session } => {
                live.session.result_pending = false;
                if live.reset_pending || epoch != live.session.phase_epoch {
                    return;
                }
                Input::Session(session)
            }
            other => other,
        };
        // Spóźnione komunikaty zadań sprzed „Usuń wszystkie dane” nie mogą ustawić błędu ani
        // wznowić uzupełniania braków na ekranie pierwszego uruchomienia [recenzja].
        if Self::is_stale_after_reset(live, &input) {
            return;
        }
        // Wyniki pytań o nazwy z zadania w tle [W-5]: scalanie z pamięcią i odświeżenie ekranu
        // bez wołania automatu i bez czekania na klienta.
        if let Input::NamesLoaded(outcome) = &input {
            self.on_names_loaded(live, outcome.as_ref());
            return;
        }
        // Zgłoszenie z zadania w tle: błąd działania trafia tylko do stanu, nie do automatu.
        if let Input::Problem(text) = &input {
            self.set_problem(live, Some(Problem::failure(text.clone())));
            return;
        }
        if matches!(input, Input::PostgameActivity) {
            // Akcja gracza przy polu notatki na „Koniec gry” [zgłoszenie 9, pkt 8]: zegar
            // bezczynności startuje od nowego; ekran się nie zmienia, automat nie jest wołany.
            live.postgame_active_since = Some(Instant::now());
            return;
        }
        if let Input::PostgameEditing(open) = input {
            Self::note_postgame_editing(live, open);
            return;
        }
        if let Input::RestoreBegin(ack) = input {
            self.begin_restore(live).await;
            let _ = ack.send(());
            return;
        }
        if matches!(input, Input::DatabaseReplaced) {
            self.replace_database(live).await;
        }
        Self::note_postgame_saved(live, &input);
        self.before_machine(live, &input).await;
        let phase_changed = matches!(
            &input,
            Input::Phase(phase) if live.machine.phase() != Some(phase.as_str())
        );
        let lobby_phase = match &input {
            Input::Phase(phase) if is_lobby_phase(phase) => Some(true),
            Input::Phase(_) => Some(false),
            _ => None,
        };
        let client_gone = matches!(input, Input::ClientGone);
        let language_changed = matches!(input, Input::LanguageChanged);
        // Powrót do lobby z „Koniec gry” [zgłoszenie 22]: lobby czytane, zanim ekran wróci do
        // „Teraz”, żeby karty lobby były od pierwszej klatki — bez mignięcia „Czekam w kolejce”.
        let leaving_postgame_to_lobby =
            lobby_phase == Some(true) && live.machine.view() == View::Postgame;
        if leaving_postgame_to_lobby {
            self.load_lobby(live).await;
        }
        for effect in live.machine.step(input) {
            self.perform(live, effect).await;
        }
        if let Some(in_lobby) = lobby_phase {
            // Faza przedgry meczu (`ChampSelect`, `GameStart`) nie czyści danych lobby.
            // Powtórzone zdarzenie tej samej fazy nie czyta lobby od nowa [W-3]: zmiany lobby
            // niesie własne zdarzenie `LobbyChanged`, a siatką jest odczyt co `phase_check`.
            if in_lobby {
                if phase_changed && !leaving_postgame_to_lobby {
                    self.load_lobby(live).await;
                }
            } else if !live.machine.phase().is_some_and(lobby_stays) {
                self.clear_lobby(live);
            }
        }
        // Zmiana języka interfejsu: lobby czytane od nowa, żeby nazwa kolejki była w nowym języku
        // (sam stan wysyła „Teraz” i lobby od nowa przez `EmitState`).
        if language_changed && live.machine.phase().is_some_and(is_lobby_phase) {
            live.lobby.last_load = None;
            self.load_lobby(live).await;
        }
        if client_gone {
            self.forget_client_connection(live);
        }
    }

    /// Spóźnione komunikaty zadań sprzed „Usuń wszystkie dane” nie mogą ustawić błędu ani
    /// wznowić uzupełniania braków na ekranie pierwszego uruchomienia [recenzja].
    fn is_stale_after_reset(live: &Live<S>, input: &Input) -> bool {
        matches!(input, Input::StatsFailed(_) | Input::Problem(_))
            && live.machine.view() == View::Setup
            && live.machine.current_game().is_none()
    }

    /// Otwarte pole notatki wstrzymuje zegar bezczynności „Koniec gry”; po zamknięciu pola
    /// (zapis albo porzucenie) zegar startuje od nowa — ktoś otwiera pole i myśli dłużej niż
    /// czas bezczynności, a ekran zostaje z niedokończonym tekstem w spokoju. Dziennik mówi,
    /// czemu ekran został: otwarte pole bez wpisu o zamknięciu to pole zostawione otwarte.
    fn note_postgame_editing(live: &mut Live<S>, open: bool) {
        if live.postgame_editing != open {
            journal::log(
                "view",
                if open {
                    "postgame-editing open"
                } else {
                    "postgame-editing closed"
                },
            );
        }
        if live.postgame_editing && !open {
            live.postgame_active_since = Some(Instant::now());
        }
        live.postgame_editing = open;
    }

    /// Statystyki tego meczu właśnie przyszły: dopiero od nich liczy się bezczynność, żeby K/D/A
    /// zdążyło się pokazać. Zapis innego meczu (poprzedniej gry, dokończanej w tle) ekranu nie
    /// przedłuża.
    fn note_postgame_saved(live: &mut Live<S>, input: &Input) {
        if let Input::FullMatchSaved(game_id) = input
            && live.machine.current_game() == Some(*game_id)
            && live.machine.view() == View::Postgame
        {
            live.postgame_active_since = Some(Instant::now());
        }
    }

    /// Zmiany pamięci i bazy, które muszą zajść przed podaniem wejścia automatowi.
    async fn before_machine(&self, live: &mut Live<S>, input: &Input) {
        match input {
            Input::ClientGone => self.on_client_gone(live).await,
            Input::SetupReset => self.reset_all_data(live).await,
            Input::SetupCompleted => live.reset_pending = false,
            Input::Phase(phase) => {
                if live.account_pending {
                    // Klient loguje się później, niż czekało uzupełnianie braków: zmiana fazy to
                    // znak, że konto już jest.
                    self.start_backfill(live);
                }
                // Nowa faza: odczyty sesji rozpoczęte przed nią są przestarzałe, a licznik prób
                // startuje od nowa — także seria ponowień odczytu lobby. Umówiony odczyt sesji
                // z poprzedniej fazy przepada: inaczej w Lobby odpalałby się jeszcze raz
                // (i ponawiał) [CI: session_reads_stop_in_the_lobby]. Powtórzone zdarzenie tej
                // samej fazy (także `Update` sesji z tą samą fazą) nie może kasować zaplanowanego
                // odczytu ani liczników [W-3]: liczy się wyłącznie prawdziwa zmiana fazy.
                if live.machine.phase() != Some(phase.as_str()) {
                    live.session.new_phase();
                    Self::reset_lobby_retries(live);
                }
            }
            Input::AccountMissing => live.account_pending = true,
            Input::BackfillDone => live.backfill_running = false,
            _ => {}
        }
        if matches!(
            input,
            Input::BackfillDone | Input::FullMatchSaved(_) | Input::SkeletonSaved(_)
        ) {
            self.clear_failure(live);
        }
        // Baza zyskała mecze: gracze uznani wcześniej za nieznanych mogą być teraz znani.
        if matches!(input, Input::BackfillDone | Input::FullMatchSaved(_)) {
            live.sound.invalidate_unknown();
        }
    }

    /// Połączenie z klientem zniknęło: uzupełnianie braków (także czekanie na konto) i zadania
    /// statystyk z tego połączenia przerywa — po ponownym połączeniu ruszą od nowa.
    async fn on_client_gone(&self, live: &mut Live<S>) {
        self.stop_background_tasks(live).await;
        live.session.pending = false;
        live.session.pending_at = None;
        live.session.slow_ticks = 0;
    }

    /// Przerywa zadania w tle i czeka na ich koniec, żeby nic już nie pisało do bazy.
    async fn stop_background_tasks(&self, live: &mut Live<S>) {
        live.backfill_cancelled.store(true, Ordering::Relaxed);
        if let Some(task) = live.backfill_task.take() {
            task.abort();
            let _ = task.await;
        }
        live.backfill_running = false;
        live.account_pending = false;
        let tasks = std::mem::take(&mut live.stats_tasks);
        for task in tasks {
            task.handle.abort();
            let _ = task.handle.await;
        }
        // Pytania o nazwy z tego połączenia też są przerywane, a ślad pytań w locie znika —
        // po powrocie klienta (albo resecie) brakujące nazwy znów można pobrać [W-5].
        let names_tasks = std::mem::take(&mut live.names_tasks);
        for task in names_tasks {
            task.handle.abort();
            let _ = task.handle.await;
        }
        live.names.in_flight.clear();
        live.lobby.in_flight.clear();
    }

    /// Zeruje pamięć związaną z meczami, sesją i lobby (bez emisji zdarzeń i bez dotykania
    /// połączenia z klientem).
    fn reset_cached_state(&self, live: &mut Live<S>) {
        live.skeletons.clear();
        live.session.pending = false;
        live.session.pending_at = None;
        live.session.retries = 0;
        live.session.result_pending = false;
        live.session.slow_ticks = 0;
        live.session.last_load = None;
        live.lobby.ticks = 0;
        live.lobby.view = None;
        live.lobby.names.clear();
        live.lobby.attempts.clear();
        live.lobby.in_flight.clear();
        live.lobby.last_lobby = None;
        live.lobby.queue_names = None;
        live.lobby.session_queue = None;
        live.lobby.session_queue_asked = false;
        live.lobby.queue_id = None;
        live.lobby.game_mode = None;
        live.lobby.pending = false;
        live.lobby.last_load = None;
        Self::reset_lobby_retries(live);
        live.lobby.party.clear();
        live.sound.reset();
        live.names.by_puuid.clear();
        live.names.attempts.clear();
        live.names.in_flight.clear();
        live.names.game = None;
        live.names.last_session = None;
    }

    /// „Usuń wszystkie dane” [recenzja pełna]: zadania w tle nie mogą dopisać wierszy
    /// z powrotem, a pamięć połączenia nie może pokazać starego meczu ani lobby.
    async fn reset_all_data(&self, live: &mut Live<S>) {
        self.stop_background_tasks(live).await;
        self.synthetic_game_id
            .store(NO_SYNTHETIC_GAME, Ordering::Relaxed);
        live.reset_pending = true;
        live.session.phase_epoch += 1;
        live.session.session_epoch = Some(live.session.phase_epoch);
        live.postgame_active_since = None;
        live.postgame_editing = false;
        self.clear_lobby(live);
        self.reset_cached_state(live);
        // Zadanie mogło zdążyć dopisać wiersze między czyszczeniem w komendzie a przerwaniem.
        let wiped = self.db.lock().and_then(|conn| crate::db::wipe(&conn));
        if let Err(error) = wiped {
            journal::log("data", format!("reset failed kind={}", error.kind()));
        }
        self.clear_problem(live);
    }

    /// Import ZIP za chwilę podmieni bazę: przerywamy zadania tła i wstrzymujemy odczyty
    /// (flaga `restoring`), żeby nic nie pisało ani nie czytało w trakcie podmiany. Po ack
    /// komenda podmienia bazę i wysyła [`Input::DatabaseReplaced`].
    async fn begin_restore(&self, live: &mut Live<S>) {
        self.stop_background_tasks(live).await;
        live.session.pending = false;
        live.session.pending_at = None;
        live.session.slow_ticks = 0;
        live.lobby.pending = false;
        live.restoring = true;
    }

    /// Import ZIP podmienił bazę: przestajemy pamiętać mecze starej bazy, a przywróconej nie
    /// kasujemy. Interfejs dostaje puste widoki, żeby nie został z danymi starej bazy.
    async fn replace_database(&self, live: &mut Live<S>) {
        live.restoring = false;
        self.stop_background_tasks(live).await;
        self.synthetic_game_id
            .store(NO_SYNTHETIC_GAME, Ordering::Relaxed);
        live.filtered = Arc::new(Filtered::new());
        live.session.phase_epoch += 1;
        live.session.session_epoch = Some(live.session.phase_epoch);
        live.postgame_active_since = None;
        live.postgame_editing = false;
        self.reset_cached_state(live);
        self.clear_problem(live);
        // Widoki starej bazy znikają: puste zdarzenia, potem automat wyśle świeży stan.
        self.emitter.emit("now", "null");
        self.emitter.emit("postgame", "null");
        self.emitter.emit("lobby", "null");
    }

    /// Czyści zgłoszony problem bez osobnej emisji stanu (stan wyśle efekt automatu).
    fn clear_problem(&self, live: &mut Live<S>) {
        if live.problem.take().is_some() {
            journal::log("problem", "cleared");
        }
    }

    /// Po zniknięciu klienta lobby, kolejki i nazwy z tego połączenia znikają.
    fn forget_client_connection(&self, live: &mut Live<S>) {
        live.lobby.names.clear();
        live.lobby.attempts.clear();
        live.lobby.in_flight.clear();
        live.lobby.last_lobby = None;
        live.lobby.queue_names = None;
        live.lobby.session_queue = None;
        live.lobby.session_queue_asked = false;
        live.lobby.queue_id = None;
        live.lobby.game_mode = None;
        live.lobby.last_load = None;
        live.lobby.pending = false;
        Self::reset_lobby_retries(live);
        live.lobby.party.clear();
        // Po powrocie klienta nieudane pytania o nazwy sesji znów mają szansę [W-5].
        live.names.attempts.clear();
        live.names.in_flight.clear();
        self.clear_lobby(live);
    }

    /// Zapamiętuje problem i mówi o nim interfejsowi, gdy jest inny niż dotychczasowy.
    fn set_problem(&self, live: &mut Live<S>, problem: Option<Problem>) {
        // „Niedostępny” to już znany wynik sprawdzenia klienta — stan przestaje być neutralny.
        if matches!(&problem, Some(problem) if problem.kind == ProblemKind::Unreachable) {
            live.client_checked = true;
        }
        if live.problem != problem {
            journal::log(
                "problem",
                match &problem {
                    Some(problem) => format!("set kind={}", problem.kind.tag()),
                    None => "cleared".to_string(),
                },
            );
            live.problem = problem;
            self.emit_state(live);
        }
    }

    /// Udany zapis meczu albo zakończone uzupełnianie oznacza, że zgłoszony błąd działania
    /// już nie obowiązuje.
    fn clear_failure(&self, live: &mut Live<S>) {
        if live
            .problem
            .as_ref()
            .is_some_and(|problem| problem.kind == ProblemKind::Failure)
        {
            self.set_problem(live, None);
        }
    }

    /// Wynik zapisu meczu do bazy: błąd staje się problemem, sukces kasuje zgłoszony wcześniej
    /// błąd działania.
    fn note_write(&self, live: &mut Live<S>, written: AppResult<()>) {
        match written {
            Ok(()) => self.clear_failure(live),
            Err(error) => self.set_problem(live, Some(Problem::failure(error.to_string()))),
        }
    }

    async fn perform(&self, live: &mut Live<S>, effect: Effect) {
        match effect {
            Effect::ShowView(view) => {
                journal::log("view", view_name(view));
                if view == View::Postgame {
                    // Ekran „Koniec gry” pokazany: od tej chwili liczy się bezczynność
                    // [zgłoszenie 9, pkt 8].
                    live.postgame_active_since = Some(Instant::now());
                }
                self.emit_view(live, view);
                self.check_sound(live);
            }
            Effect::EmitState => {
                self.emit_view(live, live.machine.view());
                self.check_sound(live);
            }
            Effect::GameFound => {
                // Domyślnie gra znaleziona nie przejmuje focusa [zgłoszenie 6, pkt 14].
                let wake = self.wake_on_game.load(Ordering::Relaxed);
                journal::log("game", format!("found wake={wake}"));
                if let Some(event) = found_event(wake, self.demo) {
                    self.emitter.emit(event, "{}");
                }
            }
            Effect::ForgetGame(game_id) => {
                // Unik zamyka mecz także syntetyczny wybór: następny wybór ma dostać świeży
                // identyfikator, a nie wskrzesić ten zapomniany.
                if self.synthetic_game_id.load(Ordering::Relaxed) == game_id {
                    self.synthetic_game_id
                        .store(NO_SYNTHETIC_GAME, Ordering::Relaxed);
                }
                // Unik zamyka mecz: pytania o nazwy tej sesji i stan nazw tego meczu znikają,
                // żeby spóźnione `NamesLoaded` nie wskrzesiło szkieletu w bazie [W-5].
                live.names_tasks.retain(|task| match task.target {
                    NamesTarget::Session { game_id: id } if id == game_id => {
                        task.handle.abort();
                        false
                    }
                    _ => true,
                });
                if live.names.game == Some(game_id) {
                    live.names.by_puuid.clear();
                    live.names.attempts.clear();
                    live.names.in_flight.clear();
                    live.names.last_session = None;
                    live.names.game = None;
                }
                // Szkielet czekający na efekt `SaveSkeleton` też nie może zostać zapisany.
                live.skeletons.remove(&game_id);
                journal::log("game", "forgotten reason=dodge");
                let forgotten = self
                    .db
                    .lock()
                    .and_then(|conn| delete_unfinished(&conn, game_id));
                self.note_write(live, forgotten.map(|_| ()));
            }
            Effect::SaveSkeleton(game_id) => {
                if let Some(record) = live.skeletons.remove(&game_id) {
                    let players = record.players.len();
                    let saved = save_skeleton(&self.db, &record);
                    match saved {
                        Ok(kept) => {
                            journal::log(
                                "skeleton",
                                if kept {
                                    "kept-full-match".to_string()
                                } else {
                                    format!("saved players={players}")
                                },
                            );
                            self.clear_failure(live);
                            let _ = self.input.send(Input::SkeletonSaved(game_id));
                        }
                        Err(error) => {
                            journal::log("skeleton", format!("failed kind={}", error.kind()));
                            self.note_write(live, Err(error));
                        }
                    }
                }
            }
            Effect::LoadSession => {
                let now = Instant::now();
                let due = live
                    .session
                    .last_load
                    .is_none_or(|at| now.duration_since(at) >= self.timing.session_reload);
                if due {
                    live.session.pending = false;
                    live.session.pending_at = None;
                    live.session.last_load = Some(now);
                    self.load_session(live).await;
                } else {
                    // Odczyt umówiony na najwcześniejszy termin `last_load + session_reload`:
                    // termin liczy `select!`, nie następne tyknięcie [W-4].
                    live.session.pending = true;
                    let deadline = live
                        .session
                        .last_load
                        .map_or(now, |at| at + self.timing.session_reload);
                    live.session.pending_at = Some(match live.session.pending_at {
                        Some(existing) => existing.min(deadline),
                        None => deadline,
                    });
                }
            }
            Effect::StartStats(game_id) => self.start_stats(live, game_id),
            Effect::StopStats => {
                let tasks = std::mem::take(&mut live.stats_tasks);
                for task in tasks {
                    task.handle.abort();
                    let _ = task.handle.await;
                }
            }
            Effect::StartBackfill => self.start_backfill(live),
        }
    }

    /// Jeden zbiorczy pikacz, gdy w bieżącej fazie pojawił się nowy znany gracz spoza lobby.
    fn check_sound(&self, live: &mut Live<S>) {
        if !self.sound_on_known_player.load(Ordering::Relaxed) {
            return;
        }
        let Some(game_id) = live.machine.current_game() else {
            return;
        };
        let Some(phase) = live.machine.phase().map(str::to_string) else {
            return;
        };
        // Brak rekordu albo błąd blokady bazy to cisza — pętla supervisora działa dalej.
        let record = self
            .db
            .lock()
            .ok()
            .and_then(|conn| get_match(&conn, game_id).ok().flatten());
        let Some(record) = record else {
            return;
        };
        let Live { sound, lobby, .. } = live;
        sound.begin_game(game_id, &lobby.party);
        let Ok(conn) = self.db.lock() else {
            return;
        };
        match sound.observe(&conn, &record, &phase) {
            Ok(true) => {
                journal::log("sound", "beep");
                self.sound_player.play();
            }
            Ok(false) => {}
            Err(error) => journal::log("sound", format!("failed kind={}", error.kind())),
        }
    }

    /// Uzupełnianie braków [D15] w tle: najnowsze mecze, których baza nie ma albo ma bez
    /// statystyk. Naraz działa jedno; po jego końcu ekran idzie od nowa.
    fn start_backfill(&self, live: &mut Live<S>) {
        if live.restoring || live.reset_pending || live.backfill_running {
            return;
        }
        let Some(lcu) = live
            .lcu
            .as_ref()
            .and_then(|source| source.for_background().ok())
        else {
            return;
        };
        live.backfill_running = true;
        live.account_pending = false;
        let cancelled = Arc::new(AtomicBool::new(false));
        live.backfill_cancelled = Arc::clone(&cancelled);
        let db = self.db.clone();
        let input = self.input.clone();
        let filtered = live.filtered.clone();
        let known = live.account.clone();
        let account_wait = self.timing.account_wait;
        live.backfill_task = Some(tokio::spawn(async move {
            let account = match known {
                Some(current) => Ok(Some(account_of(&current))),
                None => wait_for_account(&lcu, account_wait)
                    .await
                    .map(|found| found.map(|current| account_of(&current))),
            };
            // Klient zniknął w trakcie (przerwanie zadania): wynik tego połączenia niczego nie zmienia.
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let (reported, missing) = match account {
                Ok(Some(account)) => (
                    backfill_missing_filtered(&lcu, &db, &account, &filtered)
                        .await
                        .map(|report| {
                            journal::log(
                                "backfill",
                                format!(
                                    "fetched={} existing={} filtered={} new_players={} failed={}",
                                    report.fetched,
                                    report.skipped_existing,
                                    report.skipped_filtered,
                                    report.new_players,
                                    report.failed
                                ),
                            );
                        }),
                    false,
                ),
                // Klient nadal bez konta: nic do zrobienia, następna próba przy zmianie fazy.
                Ok(None) => {
                    journal::log("backfill", "account-missing");
                    (Ok(()), true)
                }
                Err(error) => (Err(error), false),
            };
            if missing {
                let _ = input.send(Input::AccountMissing);
            }
            // Koniec dopiero po zapisie: odświeżenie ekranu ma zobaczyć to, co uzupełnianie
            // zapisało. Najpierw koniec, dopiero problem: koniec kasuje zgłoszony wcześniej błąd.
            let _ = input.send(Input::BackfillDone);
            if let Err(error) = reported {
                journal::log("backfill", format!("failed kind={}", error.kind()));
                let _ = input.send(Input::Problem(error.to_string()));
            }
        }));
    }

    /// Umawia kolejną próbę odczytu sesji na termin `last_load + session_reload` — najwyżej
    /// [`SESSION_RETRIES`] razy z rzędu, żeby pytania do klienta nigdy nie szły bez końca.
    /// Udany odczyt (nawet jeśli program nic z niego nie dostał) zamyka w fazie po meczu wolne
    /// odczyty: obowiązuje jeden odczyt na zmianę fazy.
    fn retry_later(&self, live: &mut Live<S>, epoch: u64, read_ok: bool) {
        // Spóźniony odczyt z poprzedniej fazy nie może uzbroić ponowienia w nowej fazie [W-13].
        if epoch != live.session.phase_epoch {
            return;
        }
        let retry = live.session.retries < SESSION_RETRIES;
        live.session.pending = retry;
        if retry {
            // Odczyt, który trwał dłużej niż przerwa, nie może od razu ponowić się z terminem
            // w przeszłości: pełna przerwa od teraz zostawia tyknięciu szansę na sprawdzenie
            // klienta (bez tego ponowienia potrafiły zagłodzić wykrycie zniknięcia klienta).
            let now = Instant::now();
            let deadline = live
                .session
                .last_load
                .map_or(now, |at| at + self.timing.session_reload)
                .max(now + self.timing.session_reload);
            live.session.pending_at = Some(match live.session.pending_at {
                Some(existing) => existing.min(deadline),
                None => deadline,
            });
        } else {
            live.session.pending_at = None;
        }
        live.session.retries = live.session.retries.saturating_add(1);
        if read_ok {
            live.session.session_epoch = Some(epoch);
        }
    }

    /// Czy baza ma już mecz `game_id` ze statystykami.
    fn has_finished(&self, game_id: i64) -> bool {
        self.db
            .lock()
            .ok()
            .and_then(|conn| get_match(&conn, game_id).ok().flatten())
            .is_some_and(|record| record.stats_fetched)
    }

    /// Czyta sesję, poznaje nazwy graczy i podaje sesję automatu.
    /// Składa przejściową sesję gameflow z sesji wyboru postaci [zgłoszenie 19]: `myTeam` jako
    /// drużyna pierwsza, `theirTeam` jako przeciwnicy, kolejka z zapamiętanych danych lobby
    /// (przed wyborem nie czyszczą się). Identyfikator meczu jest syntetyczny (ujemny, stały na
    /// czas wyboru), więc cała mechanika bieżącego meczu — unik, sprzątanie, prawdziwy mecz —
    /// działa bez zmian. Puuid lokalnego gracza podmieniany na prawdziwy z konta, żeby widok
    /// miał kartę „Ja”; puuid pozostałych jest zaciemniony przez klienta, więc ich liczniki
    /// wspólnych meczów wypełnią się dopiero z pełnym meczem. Lokalny gracz jest szukany tylko
    /// w `myTeam` ([`local_player`]): przeciwnik o tym samym numerze komórki albo identyfikatorze
    /// przywoływacza nie jest użytkownikiem i nie dostaje jego puuid. Wynik: sesja przejściowa,
    /// brak sesji wyboru, wybór nie w kształcie ARAM albo błąd odczytu ([`ChampPick`]).
    async fn champ_select_session(&self, live: &Live<S>, lcu: &S) -> ChampPick {
        let select = match lcu.champ_select().await {
            Ok(Some(select)) => select,
            Ok(None) => return ChampPick::NoSession,
            Err(error) => return ChampPick::Failed(error),
        };
        // Sygnatura ARAM: obie drużyny znane, sojusznicy z przydzielonymi postaciami (w ARAMie
        // losowane na start), przeciwnicy bez — ich postacie klient ujawnia dopiero przy starcie
        // meczu. Klasyczny wybór tak nie wygląda, a jego skład niesie sesja gameflow.
        // [zgłoszenie 20] W ARAM: Chaos klient przydziela postacie dopiero kilkanaście sekund po
        // starcie wyboru — gdy lobby mówi, że to ARAM (tryby klienta: `KIWI` — ARAM: Chaos,
        // `ARAM` — ARAM), brak postaci u sojuszników nie odrzuca składu: karty pokazują się od
        // razu, a postacie dochodzą z odświeżeniem.
        let aram_lobby = matches!(
            live.lobby.game_mode.as_deref(),
            Some(mode) if GAME_MODES_ARAM.contains(&mode)
        );
        if select.my_team.is_empty()
            || select.their_team.is_empty()
            || (!aram_lobby && select.my_team.iter().any(|player| player.champion_id == 0))
            || select
                .their_team
                .iter()
                .any(|player| player.champion_id != 0)
        {
            // Dziennik: dlaczego skład nie jest w kształcie ARAM — liczby jak w udanym wpisie
            // [zgłoszenie 20].
            journal::log(
                "champ-select",
                format!(
                    "rejected my={} their={} my-champions={} their-champions={} queue={}",
                    select.my_team.len(),
                    select.their_team.len(),
                    with_champion(&select.my_team),
                    with_champion(&select.their_team),
                    live.lobby.queue_id.unwrap_or(0)
                ),
            );
            return ChampPick::NotAram;
        }
        let queue_id = live.lobby.queue_id.unwrap_or(0);
        // Identyfikator jest świeży, gdy maszyna go nie pamięta jako bieżącego meczu: po uniku
        // jego szkielet znika, więc kolejny wybór dostaje nowy — inaczej sesja z tym samym id
        // wpada w gałąź „ten sam mecz” i wybór zostaje bez kart [zgłoszenie 19, recenzja].
        let stored = self.synthetic_game_id.load(Ordering::Relaxed);
        // Ten sam wybór: identyfikator zostaje, dopóki mecz jest bieżący albo czeka jeszcze w
        // kolejce na podanie automatowi (pierwszy odczyt wyboru). Unik czyści go przez `ForgetGame`.
        let same_pick = stored != NO_SYNTHETIC_GAME
            && (live.machine.current_game() == Some(stored)
                || (live.machine.current_game().is_none() && live.machine.last_game().is_none()));
        let game_id = if same_pick {
            stored
        } else {
            // Poprzedni syntetyczny wybór nie jest już bieżący — jego szkielet nie może zostać
            // i liczyć się w „ile gier temu” [recenzja 0.2.0..0.2.3].
            if stored != NO_SYNTHETIC_GAME {
                let deleted = self
                    .db
                    .lock()
                    .and_then(|conn| delete_unfinished(&conn, stored));
                if let Err(error) = deleted {
                    journal::log(
                        "session",
                        format!("synthetic cleanup failed kind={}", error.kind()),
                    );
                }
            }
            // Ujemny, z czasu startu wyboru — nie koliduje z prawdziwymi identyfikatorami.
            let millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|since| since.as_millis() as i64)
                .unwrap_or(1);
            let id = -millis;
            self.synthetic_game_id.store(id, Ordering::Relaxed);
            id
        };
        let account = live.account.clone();
        // Lokalny gracz jest tylko wśród sojuszników: komórki i identyfikatory przywoływaczy
        // bywają te same po obu stronach, więc przeciwnik ani nie jest użytkownikiem, ani nie
        // dostaje jego puuid (w bazie gracz meczu ma klucz `puuid` — zapis przeciwnika z
        // identyfikatorem konta zastąpiłby wiersz użytkownika).
        let (local, how) = local_player(&select, account.as_ref());
        let Some(local) = local else {
            // Bez lokalnego gracza nie składamy sesji: szkielet dostałby fallback właściciela bez
            // postaci (szósta karta „Ty”) albo podmiana puuid trafiłaby w nikogo [recenzja].
            journal::log(
                "champ-select",
                format!(
                    "rejected local=none my={} their={} my-champions={} their-champions={} queue={}",
                    select.my_team.len(),
                    select.their_team.len(),
                    with_champion(&select.my_team),
                    with_champion(&select.their_team),
                    queue_id
                ),
            );
            return ChampPick::NoLocal;
        };
        let account_puuid = account.map_or_else(String::new, |account| account.puuid);
        let ally = |(index, player): (usize, &ChampSelectPlayer)| -> TeamPlayer {
            TeamPlayer {
                // Zaciemniony puuid lokalnego gracza podmieniamy na prawdziwy z konta.
                puuid: if index == local {
                    account_puuid.clone()
                } else {
                    player.puuid.clone()
                },
                summoner_id: player.summoner_id,
                champion_id: player.champion_id,
            }
        };
        // Nazwa kolejki z listy klienta albo z opisu w sesji gry: wiersz trwającej gry
        // w „Historii” ma tryb także dla kolejek spoza skrótów programu (np. 450)
        // [recenzja 0.2.0..0.2.3; follow §5].
        let queue_name = display_name(queue_id, &live.lobby.known_queue_name(queue_id));
        let session = GameflowSession {
            phase: PHASE_CHAMP_SELECT.into(),
            game_data: GameflowGameData {
                game_id,
                game_mode: GAME_MODE_ARAM_CHAOS.into(),
                queue: QueueInfo {
                    id: queue_id,
                    description: queue_name,
                    map_id: 12,
                },
                team_one: select.my_team.iter().enumerate().map(ally).collect(),
                team_two: select
                    .their_team
                    .iter()
                    .map(|player| TeamPlayer {
                        puuid: player.puuid.clone(),
                        summoner_id: player.summoner_id,
                        champion_id: player.champion_id,
                    })
                    .collect(),
            },
        };
        // Dziennik: jak wyglądał wybór — jak poznano lokalnego gracza, ile osób po obu stronach,
        // ile ma już postać i jaka to kolejka (publiczny numer). Bez identyfikatorów i nazw;
        // o szkieletcie mówią własne wpisy.
        journal::log(
            "champ-select",
            format!(
                "local={} my={} their={} my-champions={} their-champions={} queue={}",
                how,
                select.my_team.len(),
                select.their_team.len(),
                with_champion(&select.my_team),
                with_champion(&select.their_team),
                queue_id
            ),
        );
        ChampPick::Aram(session)
    }

    async fn load_session(&self, live: &mut Live<S>) {
        if live.restoring || live.reset_pending {
            return;
        }
        let Some(lcu) = live.lcu.clone() else {
            return;
        };
        // Faza może się zmienić w czasie odczytu (np. unik): taka sesja jest przestarzała.
        let epoch = live.session.phase_epoch;
        let read = lcu.session().await;
        let read_ok = read.is_ok();
        let pick = match self
            .pick_from_champ_select(live, lcu.as_ref(), &read, epoch, read_ok)
            .await
        {
            PickOutcome::Retry => return,
            PickOutcome::NotPicking => None,
            PickOutcome::Picked(pick) => Some(pick),
        };
        let Some(session) = self.session_from_reads(live, pick, read, epoch, read_ok) else {
            return;
        };
        if live.session.phase_epoch != epoch {
            return;
        }
        let game_id = session.game_data.game_id;
        // Po wyjściu z wyboru postaci identyfikator syntetycznego wyboru ARAM [zgłoszenie 19]
        // ulega unieważnieniu, żeby kolejny wybór dostał świeży. Jego szkielet znika dopiero
        // z sesją prawdziwego meczu, która przeszła wszystkie sprawdzenia (koniec tej funkcji).
        let synthetic = self.synthetic_game_id.load(Ordering::Relaxed);
        if synthetic != NO_SYNTHETIC_GAME
            && live
                .machine
                .phase()
                .is_some_and(|phase| phase != PHASE_CHAMP_SELECT)
        {
            self.synthetic_game_id
                .store(NO_SYNTHETIC_GAME, Ordering::Relaxed);
        }
        // Stare lobby może wskazywać poprzedni mecz — jeśli ma już statystyki, to nie jest nowy
        // mecz. Wyjątek [zgłoszenie 9, pkt 13]: klient właśnie skończył grę, której program nie
        // widział — ten mecz dostaje ekran „Koniec gry”, także gdy baza ma go już ze statystykami.
        let after_end = live.machine.wants_ended_game();
        let finished = self.has_finished(game_id);
        if let Some(reason) = Self::session_blocker(live, &session, after_end, finished) {
            journal::log("session", format!("retry reason={reason}"));
            self.retry_later(live, epoch, read_ok);
            return;
        }
        Self::remember_session_queue(live, &session);
        Self::note_session_seen(live, &session, after_end);
        // Konto bez `puuid` (niekompletna odpowiedź klienta) jest jak brak konta: nie jest
        // zapamiętywane, więc następny odczyt sesji pyta o nie jeszcze raz.
        let Some(account) = self.ensure_account(live, lcu.as_ref()).await else {
            // Chwilowa porażka odczytu konta: spróbuj ponownie, bo bez niej nie ma ani szkieletu,
            // ani ekranu „Koniec gry”.
            journal::log("session", "retry reason=account");
            self.retry_later(live, epoch, read_ok);
            return;
        };
        // Mecz adoptowany po swoim końcu [zgłoszenie 9, pkt 13] musi być meczem użytkownika: sesja
        // z fazy końca cudzej gry (oglądanie, powtórka) ma na liście innych graczy, a nie jego
        // konto. Niczego nie adoptuje i nie jest pytana ponownie w tej fazie. O własnej sesji
        // program nie może zdecydować bez składu albo gdy ktoś na liście nie ma identyfikatora —
        // wtedy czeka i pyta dalej.
        if after_end && !self.accept_ended_session(live, &session, &account.puuid, epoch, read_ok) {
            return;
        }
        // Konto było dociągane żądaniem: faza mogła się w tym czasie zmienić — wtedy odczyt
        // jest przestarzały i nie może trafić do automatu ani zostawić szkieletu w pamięci
        // [recenzja pełna].
        if live.session.phase_epoch != epoch {
            return;
        }
        // Migawka ostatniej przyjętej sesji: po dojściu nazw szkielet i ekran są z niej budowane
        // od nowa [W-5].
        live.names.last_session = Some(session.clone());
        self.save_session_skeleton(live, &session, &account, game_id);
        // Licznik szybkich prób startuje od nowa dopiero przy odczycie, z którym program może coś
        // zrobić. Odczyt, który z niczym nie wraca (brak konta, pusty albo nierozstrzygnięty
        // skład), liczy się jak nieudany — inaczej pytania szłyby co tyknięcie do końca fazy.
        live.session.retries = 0;
        live.session.session_epoch = Some(epoch);
        // Nazw nie czekamy: szkielet jest już zapisany, ekran rusza od razu, a brakujące nazwy
        // dociąga zadanie w tle i odświeża widok [W-5].
        self.enqueue_session_names(live, &session, &account.puuid, game_id);
        live.session.result_pending = true;
        let _ = self.input.send(Input::SessionRead {
            epoch,
            session: Box::new(session),
        });
    }

    /// Wybór postaci ARAM [zgłoszenie 19]: gdy trwa wybór, a sesja gameflow nie opisuje tego
    /// wyboru, skład powstaje z sesji wyboru postaci. Konto musi być znane przed złożeniem —
    /// bez niego podmiana puuid lokalnego gracza nie zadziała, więc odczyt jest ponawiany.
    async fn pick_from_champ_select(
        &self,
        live: &mut Live<S>,
        lcu: &S,
        read: &AppResult<GameflowSession>,
        epoch: u64,
        read_ok: bool,
    ) -> PickOutcome {
        let picking = live.machine.phase() == Some(PHASE_CHAMP_SELECT);
        let use_pick = picking
            && match read {
                Ok(session) => !is_live_pick(
                    session,
                    self.has_finished(session.game_data.game_id),
                    live.machine.last_game(),
                    live.machine.current_game(),
                ),
                // 404: klient nie ma sesji gameflow (np. ARAM) — skład z sesji wyboru.
                Err(AppError::Lcu(LcuError::NotFound)) => true,
                // Inny błąd (transport, autoryzacja, protokół): klient, który nie odpowiedział
                // na jedno pytanie, nie odpowie i na drugie — bez dodatkowego żądania.
                Err(_) => false,
            };
        if !use_pick {
            return PickOutcome::NotPicking;
        }
        if self.ensure_account(live, lcu).await.is_none() {
            journal::log("session", "retry reason=account");
            self.retry_later(live, epoch, read_ok);
            return PickOutcome::Retry;
        }
        PickOutcome::Picked(self.champ_select_session(live, lcu).await)
    }

    /// Zamienia wynik odczytu i ewentualny skład z wyboru postaci na sesję do przyjęcia;
    /// `None`, gdy odczyt jest ponawiany (dziennik podaje powód).
    fn session_from_reads(
        &self,
        live: &mut Live<S>,
        pick: Option<ChampPick>,
        read: AppResult<GameflowSession>,
        epoch: u64,
        read_ok: bool,
    ) -> Option<GameflowSession> {
        let no_gameflow = matches!(read, Err(AppError::Lcu(LcuError::NotFound)));
        // Sesja wyboru postaci jest, ale nie w kształcie ARAM: skład da sesja gameflow.
        if matches!(pick, Some(ChampPick::NotAram)) {
            journal::log("session", "retry reason=champ-select-not-aram");
        }
        // Odczyt sesji wyboru się nie udał, a sesja gameflow odpowiada (stara): przyczyna do
        // dziennika; o dalszym losie odczytu decyduje jak dotąd sesja gameflow.
        if let Some(ChampPick::Failed(error)) = &pick
            && !no_gameflow
        {
            journal::log("champ-select", format!("failed kind={}", error.kind()));
        }
        let retry = |live: &mut Live<S>, why: String| {
            journal::log("session", format!("retry {why}"));
            self.retry_later(live, epoch, read_ok);
        };
        match pick {
            Some(ChampPick::Aram(session)) => Some(session),
            // W sesji wyboru nie ma kogo rozpoznać jako lokalnego gracza — jak przy niepełnej
            // odpowiedzi: ponawiamy przy następnym tyknięciu, aż komórka/identyfikator przyjdzie.
            Some(ChampPick::NoLocal) => {
                retry(live, "reason=champ-select-no-local".into());
                None
            }
            // Brak sesji gameflow (404): o przyczynie mówi odczyt sesji wyboru postaci — to nie
            // zawsze jest „brak wyboru”.
            Some(ChampPick::NoSession) if no_gameflow => {
                retry(live, "kind=not-found".into());
                None
            }
            Some(ChampPick::Failed(error)) if no_gameflow => {
                retry(live, format!("kind={}", error.kind()));
                None
            }
            // Bez sesji wyboru ARAM: jak dotąd — z oryginalnym wynikiem odczytu gameflow.
            _ => match read {
                Ok(session) => Some(session),
                Err(AppError::Lcu(LcuError::NotFound))
                    if live.machine.phase() == Some(PHASE_CHAMP_SELECT) =>
                {
                    retry(live, "kind=not-found".into());
                    None
                }
                Err(error) => {
                    retry(live, format!("kind={}", error.kind()));
                    None
                }
            },
        }
    }

    /// Dlaczego sesja nie nadaje się teraz do przyjęcia: przestarzały odczyt poprzedniego
    /// albo skończonego meczu, faza spoza gry albo sesja końca poprzedniej gry w nowej grze.
    fn session_blocker(
        live: &Live<S>,
        session: &GameflowSession,
        after_end: bool,
        finished: bool,
    ) -> Option<&'static str> {
        let game_id = session.game_data.game_id;
        if finished && live.machine.current_game() != Some(game_id) && !after_end {
            return Some("finished-game");
        }
        // Klient nie zdążył jeszcze zaktualizować sesji — spróbuj przy następnym tyknięciu.
        if !is_in_game_phase(&session.phase) {
            return Some("phase-not-in-game");
        }
        // Sesja mówi jeszcze o końcu poprzedniej gry, a klient rozpoczął już następną: przestarzały
        // odczyt niczego nie adoptuje — następny przy tyknięciu. Mecz bieżący może natomiast mieć
        // sesję wyprzedzającą zmianę fazy: wtedy to jego koniec.
        let live_phase = live.machine.phase().is_some_and(is_ongoing_phase);
        if live_phase
            && live.machine.current_game() != Some(game_id)
            && is_end_phase(&session.phase)
        {
            return Some("ended-session-in-new-game");
        }
        None
    }

    /// Zapisuje opis kolejki z sesji jako zapasową nazwę trybu dla lobby i wyboru postaci.
    fn remember_session_queue(live: &mut Live<S>, session: &GameflowSession) {
        let queue = &session.game_data.queue;
        if queue.id != 0 && !queue.description.is_empty() {
            live.lobby.session_queue = Some((queue.id, queue.description.clone()));
        }
    }

    /// Jedyny wpis o udanym odczycie sesji nowego meczu; nowy mecz czyści poznane nazwy.
    fn note_session_seen(live: &mut Live<S>, session: &GameflowSession, after_end: bool) {
        let game_id = session.game_data.game_id;
        if live.names.game != Some(game_id) {
            let players = session_players(session)
                .filter(|player| !player.puuid.is_empty())
                .count();
            journal::log(
                "game",
                format!(
                    "seen phase={} players={players} after-end={}",
                    session.phase,
                    after_end && is_end_phase(&session.phase)
                ),
            );
            // Pytania o nazwy starego meczu nie mają już czego uzupełniać — przerywamy je, żeby
            // nie zajmowały kolejki pytań nowego meczu [W-5]. Pytania o nazwy lobby zostają:
            // ich wyniki nadal są przydatne, a `on_lobby_names_loaded` filtruje po obecnych
            // członkach `last_lobby`.
            live.names_tasks.retain(|task| match task.target {
                NamesTarget::Session { .. } => {
                    task.handle.abort();
                    false
                }
                NamesTarget::Lobby => true,
            });
            live.names.by_puuid.clear();
            live.names.attempts.clear();
            live.names.in_flight.clear();
            live.names.last_session = None;
            live.names.game = Some(game_id);
        }
    }

    /// Sprawdza, czy mecz adoptowany po końcu (bez bieżącego meczu) jest meczem użytkownika.
    /// `false` znaczy, że ten odczyt jest końcem albo ponowieniem — odczyt nic nie robi.
    fn accept_ended_session(
        &self,
        live: &mut Live<S>,
        session: &GameflowSession,
        account_puuid: &str,
        epoch: u64,
        read_ok: bool,
    ) -> bool {
        let listed = session_players(session)
            .filter(|member| !member.puuid.is_empty())
            .count();
        // Gracz bez identyfikatora (niekompletna odpowiedź klienta) może być użytkownikiem:
        // takiej sesji nie da się uznać za cudzą.
        let unidentified = session_players(session).any(|member| member.puuid.is_empty());
        if listed == 0 {
            journal::log("session", "retry reason=empty-roster");
            self.retry_later(live, epoch, read_ok);
            return false;
        }
        if !session_lists(session, account_puuid) {
            if unidentified {
                journal::log("session", "retry reason=roster-undecided");
                self.retry_later(live, epoch, read_ok);
            } else {
                journal::log("session", "skip reason=ended-game-not-ours");
                live.session.session_epoch = Some(epoch);
            }
            return false;
        }
        true
    }

    /// Gracze sesji (oprócz konta), których nazw jeszcze nie znamy, nie pytamy o nie w tej chwili
    /// i nie wyczerpali limitu prób — do zadania w tle [W-5]. Pusty wynik nic nie robi.
    fn enqueue_session_names(
        &self,
        live: &mut Live<S>,
        session: &GameflowSession,
        account_puuid: &str,
        game_id: i64,
    ) {
        let requests: Vec<(String, u64)> = session_players(session)
            .filter(|member| !member.puuid.is_empty() && member.puuid != account_puuid)
            .filter(|member| !live.names.by_puuid.contains_key(&member.puuid))
            .filter(|member| !live.names.in_flight.contains(&member.puuid))
            .filter(|member| {
                live.names.attempts.get(&member.puuid).copied().unwrap_or(0) < NAME_RETRIES
            })
            .map(|member| (member.puuid.clone(), member.summoner_id))
            .collect();
        self.spawn_name_lookup(live, NamesTarget::Session { game_id }, requests);
    }

    /// Uruchamia pytania o nazwy `requests` w tle [W-5]: po kolei, przez wspólną kolejkę z przerwą
    /// `name_pause`; wyniki wracają wejściem [`Input::NamesLoaded`]. Pytani gracze są oznaczeni
    /// jako w locie, żeby kolejny odczyt sesji/lobby nie wysłał drugiego pytania o tę samą osobę.
    fn spawn_name_lookup(
        &self,
        live: &mut Live<S>,
        target: NamesTarget,
        requests: Vec<(String, u64)>,
    ) {
        if requests.is_empty() || live.restoring {
            return;
        }
        let Some(lcu) = live
            .lcu
            .as_ref()
            .and_then(|source| source.for_background().ok())
        else {
            return;
        };
        live.names_tasks.retain(|task| !task.handle.is_finished());
        match &target {
            NamesTarget::Session { .. } => {
                for (puuid, _) in &requests {
                    live.names.in_flight.insert(puuid.clone());
                }
            }
            NamesTarget::Lobby => {
                for (puuid, _) in &requests {
                    live.lobby.in_flight.insert(puuid.clone());
                }
            }
        }
        let pacer = Arc::clone(&live.name_pacer);
        let pause = self.timing.name_pause;
        let input = self.input.clone();
        let handle = tokio::spawn(async move {
            let mut results = Vec::with_capacity(requests.len());
            for (puuid, summoner_id) in requests {
                let looked = pacer.summoner(&lcu, pause, summoner_id).await;
                results.push((puuid, looked));
            }
            let _ = input.send(Input::NamesLoaded(Box::new(NamesLoaded {
                target,
                results,
            })));
        });
        live.names_tasks.push(NamesTask { target, handle });
    }

    /// Wyniki pytań o nazwy z zadania w tle [W-5]: scalenie z pamięcią i odświeżenie ekranu.
    /// Spóźnione wyniki (po resecie, zmianie meczu, restore) są ignorowane.
    fn on_names_loaded(&self, live: &mut Live<S>, outcome: &NamesLoaded) {
        match outcome.target {
            NamesTarget::Session { game_id } => {
                self.on_session_names_loaded(live, game_id, &outcome.results);
            }
            NamesTarget::Lobby => self.on_lobby_names_loaded(live, &outcome.results),
        }
    }

    /// Nazwy graczy sesji: sukces trafia do pamięci, porażka podnosi licznik prób (limit
    /// [`NAME_RETRIES`]); oba zdejmują gracza z pytań w locie. Jeśli to bieżący mecz, szkielet
    /// jest zapisywany od nowa z nowymi nazwami i ekran się odświeża.
    fn on_session_names_loaded(
        &self,
        live: &mut Live<S>,
        game_id: i64,
        results: &[(String, Option<Summoner>)],
    ) {
        // Spóźnione wyniki po resecie/restore/zmianie meczu niczego nie zmieniają [W-5].
        if live.restoring || live.names.game != Some(game_id) {
            return;
        }
        for (puuid, looked) in results {
            live.names.in_flight.remove(puuid);
            match looked {
                Some(summoner) => {
                    live.names.by_puuid.insert(puuid.clone(), summoner.clone());
                    live.names.attempts.remove(puuid);
                }
                None => {
                    let attempts = live.names.attempts.entry(puuid.clone()).or_insert(0);
                    *attempts = attempts.saturating_add(1);
                }
            }
        }
        let (Some(session), Some(account)) =
            (live.names.last_session.as_ref(), live.account.as_ref())
        else {
            return;
        };
        let Some(record) = skeleton_from_session(session, account, &live.names.by_puuid) else {
            return;
        };
        if live.machine.current_game() == Some(game_id) {
            // Bieżący mecz na ekranie: zapis i odświeżenie „Teraz”/„Koniec gry”.
            let saved = save_skeleton(&self.db, &record).map(|_| ());
            self.note_write(live, saved);
            let _ = self.input.send(Input::SkeletonSaved(game_id));
        } else if let Some(pending) = live.skeletons.get_mut(&game_id) {
            // Szkielet czeka na efekt `SaveSkeleton` — podmieniamy go, żeby zapisał się już z nazwami.
            *pending = record;
        } else if game_id > 0 {
            // Mecz bez efektu zapisu (np. po powrocie do bieżącego meczu w trakcie): zapis od razu.
            let saved = save_skeleton(&self.db, &record).map(|_| ());
            self.note_write(live, saved);
        }
    }

    /// Nazwy osób lobby: scalenie z pamięcią, przebudowa obrazu z zapamiętanego lobby i emisja,
    /// gdy obraz się zmienił. Bez żadnych nowych pytań do klienta i bez resetu serii ponowień
    /// odczytu lobby (to nie jest odczyt lobby) [W-5].
    fn on_lobby_names_loaded(&self, live: &mut Live<S>, results: &[(String, Option<Summoner>)]) {
        for (puuid, _) in results {
            live.lobby.in_flight.remove(puuid);
        }
        if live.restoring {
            return;
        }
        let (Some(lobby), Some(account)) = (live.lobby.last_lobby.clone(), live.account.clone())
        else {
            return;
        };
        let present: HashSet<&str> = lobby
            .members
            .iter()
            .filter(|member| !member.puuid.is_empty() && !member.is_bot && !member.is_spectator)
            .map(|member| member.puuid.as_str())
            .collect();
        for (puuid, looked) in results {
            if !present.contains(puuid.as_str()) {
                continue;
            }
            match looked {
                Some(summoner) => {
                    live.lobby.names.insert(
                        puuid.clone(),
                        (summoner.game_name.clone(), summoner.tag_line.clone()),
                    );
                    live.lobby.attempts.remove(puuid);
                }
                None => {
                    let attempts = live.lobby.attempts.entry(puuid.clone()).or_insert(0);
                    *attempts = attempts.saturating_add(1);
                }
            }
        }
        let (Some(persons), _) = Self::lobby_persons(live, &lobby, &account) else {
            return;
        };
        let Some(view) = live.lobby.view.as_ref() else {
            return;
        };
        let (queue_name, capacity) = (view.queue_name.clone(), view.capacity);
        match build_lobby(&self.db, &account.puuid, &queue_name, capacity, &persons) {
            Ok(view) => {
                // Skład partii z nazwami, gdy dojdą.
                live.lobby.party = PartyMember::from_lobby(&view);
                // Niezmieniony obraz nie jest wysyłany powtórnie.
                if live.lobby.view.as_ref() != Some(&view) {
                    journal::log("lobby", format!("shown members={}", view.members.len()));
                    self.emitter.emit("lobby", &json(&view));
                }
                live.lobby.view = Some(view);
            }
            Err(error) => {
                journal::log("lobby", format!("failed kind={}", error.kind()));
            }
        }
    }

    /// Zapisuje szkielet odczytu: znany mecz od razu do bazy, nowy czeka na efekt automatu;
    /// szkielet syntetycznego wyboru ARAM znika przy pierwszym prawdziwym meczu.
    fn save_session_skeleton(
        &self,
        live: &mut Live<S>,
        session: &GameflowSession,
        account: &CurrentSummoner,
        game_id: i64,
    ) {
        if let Some(record) = skeleton_from_session(session, account, &live.names.by_puuid) {
            if live.machine.current_game() == Some(record.game_id) {
                // Mecz, który już znamy (np. wybierane postacie): zapis od razu, bo ekran
                // „Teraz” buduje się z bazy. Nowy mecz czeka na efekt `SaveSkeleton` automatu.
                let saved = save_skeleton(&self.db, &record).map(|_| ());
                self.note_write(live, saved);
            } else {
                live.skeletons.insert(record.game_id, record);
            }
        }
        // Szkielet syntetycznego wyboru ARAM [zgłoszenie 19] przy prawdziwym meczu znika — nigdy
        // nie będzie miał statystyk. Dopiero tu, przy sesji, która przeszła wszystkie
        // sprawdzenia: w wyborze ARAM odczyt gameflow bywa sesją poprzedniego meczu, więc nieudany
        // odczyt sesji wyboru nie może zdjąć kart ani zmienić identyfikatora wyboru. Wybór do
        // usunięcia to ten, którego karty automat jeszcze pokazuje (ujemny identyfikator) — nie
        // zapamiętany identyfikator, bo ten po wyjściu z wyboru jest już wyzerowany.
        let shown_pick = live.machine.current_game().filter(|current| *current < 0);
        if game_id > 0
            && let Some(synthetic) = shown_pick
        {
            self.synthetic_game_id
                .store(NO_SYNTHETIC_GAME, Ordering::Relaxed);
            let deleted = self
                .db
                .lock()
                .and_then(|conn| delete_unfinished(&conn, synthetic));
            if let Err(error) = deleted {
                journal::log(
                    "session",
                    format!("synthetic cleanup failed kind={}", error.kind()),
                );
            }
        }
    }

    /// Dociąga konto klienta, jeśli brakuje go albo przyszło bez `puuid` (niepełna odpowiedź).
    async fn ensure_account(&self, live: &mut Live<S>, lcu: &S) -> Option<CurrentSummoner> {
        if live
            .account
            .as_ref()
            .is_none_or(|account| account.puuid.is_empty())
        {
            live.account = asked_account(lcu).await.ok().flatten();
        }
        live.account.clone()
    }

    /// Czyta lobby klienta i wysyła jego obraz do interfejsu [spec 2026-12-25, §5]. Między
    /// odczytami jest przerwa jak przy sesji: zdarzenie w czasie przerwy umawia odczyt na
    /// tyknięcie. Brak lobby (404) czyści obraz; inny błąd zostawia poprzedni obraz i umawia
    /// ponowienie na następne tyknięcie — najwyżej [`LOBBY_RETRIES`] razy z rzędu.
    async fn load_lobby(&self, live: &mut Live<S>) {
        if live.restoring || live.reset_pending {
            return;
        }
        let Some(lcu) = live.lcu.clone() else {
            return;
        };
        if live
            .lobby
            .last_load
            .is_some_and(|at| at.elapsed() < self.timing.session_reload)
        {
            live.lobby.pending = true;
            return;
        }
        live.lobby.pending = false;
        live.lobby.ticks = 0;
        live.lobby.last_load = Some(Instant::now());
        let lobby = match lcu.lobby().await {
            Ok(lobby) => lobby,
            Err(AppError::Lcu(LcuError::NotFound)) => {
                journal::log("lobby", "none");
                Self::reset_lobby_retries(live);
                live.lobby.party.clear();
                self.clear_lobby(live);
                return;
            }
            Err(error) => {
                self.retry_lobby(live, format!("kind={}", error.kind()));
                return;
            }
        };
        // Konto użytkownika jak przy sesji: niepełna odpowiedź klienta nie jest zapamiętywana.
        let Some(account) = self.ensure_account(live, lcu.as_ref()).await else {
            self.retry_lobby(live, "reason=account");
            return;
        };
        let (persons, missing) = Self::lobby_persons(live, &lobby, &account);
        let Some(persons) = persons else {
            // Lobby bez graczy (użytkownik zawsze jest graczem swojego lobby) to brak lobby.
            journal::log("lobby", "none");
            Self::reset_lobby_retries(live);
            live.lobby.party.clear();
            self.clear_lobby(live);
            return;
        };
        // Surowe lobby zostaje w pamięci: po dojściu nazw obraz jest z niego budowany od nowa
        // [W-5].
        live.lobby.last_lobby = Some(lobby.clone());
        // Kolejka i tryb zapamiętane na wybór postaci ARAM: sesja wyboru ich nie niesie
        // [zgłoszenie 19, 20]. Dopiero po sprawdzeniu, że lobby ma graczy — pusta odpowiedź
        // klienta nie może skasować znanego trybu [zgłoszenie 21, recenzja]. Pojedyncze puste
        // pole (niepełny `gameConfig`) też nie nadpisuje znanej wartości [recenzja 0.2.0..0.2.3].
        if lobby.game_config.queue_id != 0 {
            live.lobby.queue_id = Some(lobby.game_config.queue_id);
        }
        if !lobby.game_config.game_mode.is_empty() {
            live.lobby.game_mode = Some(lobby.game_config.game_mode.clone());
        }
        // Niepełny `gameConfig` nie może zgubić nazwy trybu ani rozmiaru lobby na ekranie:
        // przy zerach zostaje to, co pokazywał poprzedni odczyt [recenzja pełna].
        let queue_name = if lobby.game_config.queue_id != 0 {
            self.lobby_queue_name(live, lcu.as_ref(), lobby.game_config.queue_id)
                .await
        } else {
            live.lobby
                .view
                .as_ref()
                .map(|view| view.queue_name.clone())
                .unwrap_or_default()
        };
        let capacity = if lobby.game_config.max_lobby_size != 0 {
            lobby.game_config.max_lobby_size
        } else {
            live.lobby.view.as_ref().map_or(0, |view| view.capacity)
        };
        match build_lobby(&self.db, &account.puuid, &queue_name, capacity, &persons) {
            Ok(view) => {
                Self::reset_lobby_retries(live);
                // Skład partii do pikacza — także gdy obraz się nie zmienił.
                live.lobby.party = PartyMember::from_lobby(&view);
                // Niezmieniony obraz (sprawdzanie co 30 s) nie zasila ani interfejsu, ani dziennika.
                if live.lobby.view.as_ref() != Some(&view) {
                    journal::log("lobby", format!("shown members={}", view.members.len()));
                    self.emitter.emit("lobby", &json(&view));
                }
                live.lobby.view = Some(view);
            }
            // Odczyt u klienta się powiódł — to nie jest powód do ponawiania pytania (uwaga
            // recenzenta: bez tego seria ponowień czytałaby lobby co tyknięcie).
            Err(error) => {
                Self::reset_lobby_retries(live);
                journal::log("lobby", format!("failed kind={}", error.kind()));
            }
        }
        // Brakujących nazw nie czekamy — obraz lobby już poszedł, a nazwy dociąga zadanie w tle
        // [W-5].
        self.spawn_name_lookup(live, NamesTarget::Lobby, missing);
    }

    /// Osoby z lobby z już znanymi nazwami (użytkownik z konta, pozostali z pamięci nazw) oraz
    /// brakujące pary `(puuid, summoner_id)` do zadania w tle [W-5]: bez nazwy, nie w locie
    /// i z liczbą nieudanych prób poniżej [`NAME_RETRIES`]. `None`, gdy lobby nie ma graczy.
    fn lobby_persons(
        live: &mut Live<S>,
        lobby: &Lobby,
        account: &CurrentSummoner,
    ) -> (Option<Vec<LobbyPerson>>, Vec<(String, u64)>) {
        // Boty (puste `puuid`) i widzowie nie są graczami lobby.
        let members: Vec<&LobbyMember> = lobby
            .members
            .iter()
            .filter(|member| !member.puuid.is_empty() && !member.is_bot && !member.is_spectator)
            .collect();
        let is_me = |member: &LobbyMember| {
            member.puuid == account.puuid || member.puuid == lobby.local_member.puuid
        };
        let puuids: Vec<&str> = members.iter().map(|member| member.puuid.as_str()).collect();
        // Osób, których już nie ma w lobby, nazwy i próby nie są potrzebne.
        live.lobby
            .names
            .retain(|puuid, _| puuids.contains(&puuid.as_str()));
        live.lobby
            .attempts
            .retain(|puuid, _| puuids.contains(&puuid.as_str()));
        let missing: Vec<(String, u64)> = members
            .iter()
            .copied()
            .filter(|member| !is_me(member))
            .filter(|member| !live.lobby.names.contains_key(member.puuid.as_str()))
            .filter(|member| !live.lobby.in_flight.contains(member.puuid.as_str()))
            .filter(|member| {
                live.lobby
                    .attempts
                    .get(member.puuid.as_str())
                    .copied()
                    .unwrap_or(0)
                    < NAME_RETRIES
            })
            .map(|member| (member.puuid.clone(), member.summoner_id))
            .collect();
        if members.is_empty() {
            return (None, missing);
        }
        let persons = members
            .iter()
            .copied()
            .map(|member| {
                let me = is_me(member);
                let (game_name, tag_line) = if me {
                    (account.game_name.clone(), account.tag_line.clone())
                } else {
                    live.lobby
                        .names
                        .get(&member.puuid)
                        .cloned()
                        .unwrap_or_default()
                };
                LobbyPerson {
                    puuid: member.puuid.clone(),
                    game_name,
                    tag_line,
                    icon_id: member.summoner_icon_id,
                    is_me: me,
                }
            })
            .collect();
        (Some(persons), missing)
    }

    /// Nazwa kolejki lobby: z listy kolejek klienta (czytanej raz na połączenie), inaczej z opisu
    /// kolejki w sesji gry (pytanej o to najwyżej raz na połączenie); na końcu skrót trybu.
    async fn lobby_queue_name(&self, live: &mut Live<S>, lcu: &S, queue_id: i64) -> String {
        // Lista kolejek to duża odpowiedź: czytana raz na połączenie, także gdy się nie uda.
        if live.lobby.queue_names.is_none() {
            live.lobby.queue_names = Some(queue_names(lcu, &self.db).await);
        }
        let mut name = live.lobby.known_queue_name(queue_id);
        if name.is_empty() && !live.lobby.session_queue_asked {
            live.lobby.session_queue_asked = true;
            if let Ok(session) = lcu.session().await {
                let queue = &session.game_data.queue;
                if queue.id != 0 && !queue.description.is_empty() {
                    live.lobby.session_queue = Some((queue.id, queue.description.clone()));
                    if queue.id == queue_id {
                        name = queue.description.clone();
                    }
                }
            }
        }
        display_name(queue_id, &name)
    }

    /// Nieudany odczyt lobby z innego powodu niż brak lobby: następne tyknięcie czyta ponownie,
    /// najwyżej [`LOBBY_RETRIES`] razy z rzędu [zgłoszenie 12, pkt 7]. Błąd bazy przy budowaniu
    /// obrazu nie liczy się tu — to nie jest pytanie do klienta.
    fn retry_lobby(&self, live: &mut Live<S>, why: impl std::fmt::Display) {
        live.lobby.retrying = live.lobby.retries > 0;
        live.lobby.retries = live.lobby.retries.saturating_sub(1);
        journal::log("lobby", format!("retry {why} left={}", live.lobby.retries));
    }

    /// Seria ponowień się skończyła (udany odczyt, brak lobby) albo nic nie trwa (nowa faza,
    /// klient wrócił): licznik i umówione ponowienie od nowa.
    fn reset_lobby_retries(live: &mut Live<S>) {
        live.lobby.retries = LOBBY_RETRIES;
        live.lobby.retrying = false;
    }

    /// Lobby zniknęło: interfejs dostaje pusty obraz, a stary nie zostaje w pamięci.
    fn clear_lobby(&self, live: &mut Live<S>) {
        // Spóźnione wyniki pytań o nazwy z tego lobby nie mogą odbudować starego obrazu [W-5].
        live.lobby.last_lobby = None;
        live.lobby.in_flight.clear();
        if live.lobby.view.take().is_some() {
            self.emitter.emit("lobby", "null");
        }
    }

    /// Wysyła interfejsowi lobby, które ma teraz na ekranie — razem ze stanem, jak „Teraz”
    /// i „Koniec gry” (zmiana języka, powrót z pierwszego uruchomienia).
    fn emit_lobby(&self, live: &Live<S>) {
        if let Some(view) = &live.lobby.view {
            self.emitter.emit("lobby", &json(view));
        }
    }

    /// Stan aplikacji, stan bieżącego ekranu i jego dane — wspólne dla `ShowView` i `EmitState`.
    fn emit_view(&self, live: &Live<S>, view: View) {
        self.emit_state(live);
        match view {
            View::Now => {
                self.emit_now(live);
                self.emit_lobby(live);
            }
            View::Postgame => self.emit_postgame(live),
            View::Setup | View::History => {}
        }
    }

    /// Uruchamia odpytywanie o pełny mecz; poprzednie pytania o ten mecz są zapominane.
    fn start_stats(&self, live: &mut Live<S>, game_id: i64) {
        if live.restoring {
            return;
        }
        live.stats_tasks
            .retain(|task| task.game_id != game_id && !task.handle.is_finished());
        let Some(lcu) = live
            .lcu
            .as_ref()
            .and_then(|source| source.for_background().ok())
        else {
            return;
        };
        let db = self.db.clone();
        let input = self.input.clone();
        let delays = self.timing.stats_delays.clone();
        let handle = tokio::spawn(async move {
            let reporter = FailureReporter(input.clone());
            let saved = wait_for_stats_with(&lcu, &db, game_id, &reporter, &delays).await;
            journal::log("stats", if saved { "saved" } else { "not-available" });
            let done = if saved {
                Input::FullMatchSaved(game_id)
            } else {
                Input::StatsFailed(game_id)
            };
            let _ = input.send(done);
        });
        live.stats_tasks.push(StatsTask { game_id, handle });
    }

    fn emit_state(&self, live: &Live<S>) {
        // Mecz trwa tylko w fazie trwającej gry: w fazach końca jest już wspomnieniem.
        let in_progress_game_id = if live.machine.phase().is_some_and(is_ongoing_phase) {
            live.machine.current_game()
        } else {
            None
        };
        let state = AppState {
            client_connected: live.connected,
            client_checked: live.client_checked,
            phase: live.machine.phase().map(str::to_string),
            view: live.machine.view(),
            setup_done: live.machine.view() != View::Setup,
            demo: self.demo,
            problem: live.problem.clone(),
            game_id: live.machine.current_game(),
            in_progress_game_id,
            wake_on_game: self.wake_on_game.load(Ordering::Relaxed),
            outside: live.machine.outside(),
        };
        self.emitter.emit("app-state", &json(&state));
    }

    fn emit_now(&self, live: &Live<S>) {
        if let Some(record) = self.current_record(live)
            && let Ok(view) = build_now(&self.db, &record)
        {
            self.emitter.emit("now", &json(&view));
        }
    }

    /// Ekran „Koniec gry”: wysyłany od nowa po każdej zmianie (np. po zapisaniu statystyk).
    fn emit_postgame(&self, live: &Live<S>) {
        if let Some(record) = self.current_record(live)
            && let Ok(view) = build_postgame(&self.db, &record)
        {
            self.emitter.emit("postgame", &json(&view));
        }
    }

    /// Zapisany mecz, którego dotyczy bieżący ekran.
    fn current_record(&self, live: &Live<S>) -> Option<MatchRecord> {
        let game_id = live.machine.current_game()?;
        self.db
            .lock()
            .ok()
            .and_then(|conn| get_match(&conn, game_id).ok().flatten())
    }
}

/// Pyta o pełny mecz z odstępami `delays`; `true`, gdy mecz zapisany.
/// Mecz, w którym oprócz użytkownika nie było nikogo, jest usuwany (potwierdzenie [D17]).
/// Domyślne odstępy kończą się przed 10 minutą (5, 10, 20, 40 s, potem co minutę — 9:15).
pub async fn wait_for_stats_with<S: Source>(
    lcu: &S,
    db: &Db,
    game_id: i64,
    emitter: &(dyn Emitter + Send + Sync),
    delays: &[Duration],
) -> bool {
    for delay in delays {
        time::sleep(*delay).await;
        let full = match lcu.full_match(game_id).await {
            Ok(full) => full,
            // Klient zmienił poświadczenia — dokończy to uzupełnianie braków.
            Err(AppError::Lcu(LcuError::Unauthorized)) => return false,
            // Mecz jeszcze nie jest dostępny albo klient chwilowo nie odpowiada.
            Err(_) => continue,
        };
        // Pusta odpowiedź (bez listy graczy) to mecz jeszcze niedostępny — nie zapis i nie usunięcie.
        if full.participants.is_empty() {
            continue;
        }
        // Konto użytkownika: niepełna odpowiedź klienta (konto bez identyfikatora) jest jak brak
        // konta [zgłoszenie 12, pkt 2].
        let account_puuid = asked_account(lcu)
            .await
            .ok()
            .flatten()
            .map_or(String::new(), |summoner| summoner.puuid);
        // Mecz bez rekordu w bazie i bez znanego konta nie ma właściciela: to nie jest błąd
        // działania — mecz dopisze uzupełnianie braków, gdy konto będzie znane. Rekord, który już
        // jest (szkielet), ma zapisany identyfikator konta, więc statystyki można zapisać od razu.
        if account_puuid.is_empty() {
            // Bazy nie da się zapytać (zajęta, uszkodzona): mecz idzie dalej jak dotąd — sam zapis
            // zgłosi ewentualny błąd bazy.
            let known = db
                .lock()
                .ok()
                .and_then(|conn| has_match(&conn, game_id).ok())
                .unwrap_or(true);
            if !known {
                journal::log("stats", "waiting-for-account");
                return false;
            }
        }
        return match crate::matches::save_full_match(db, game_id, &full, &account_puuid, "") {
            Ok(Saved::Match { .. }) => true,
            Ok(Saved::Filtered) => false,
            Err(error) => {
                emitter.emit("error", &json(&error.to_string()));
                false
            }
        };
    }
    false
}

/// Pozycja lokalnego gracza wśród sojuszników (`myTeam`) sesji wyboru postaci i jak go poznano
/// (do dziennika): po komórce, a gdy żadna nie pasuje — po identyfikatorze przywoływacza konta.
/// `None`, gdy go tam nie ma. Tylko `myTeam`: komórki i identyfikatory przywoływaczy bywają te
/// same po obu stronach (zamiana drużyn, utrata gracza), więc ktoś w `theirTeam` o numerze komórki
/// lokalnego gracza nie jest użytkownikiem i nie może dostać jego puuid.
fn local_player(
    select: &ChampSelectSession,
    account: Option<&CurrentSummoner>,
) -> (Option<usize>, &'static str) {
    let by_cell = select.local_player_cell_id.and_then(|cell_id| {
        select
            .my_team
            .iter()
            .position(|player| player.cell_id == cell_id)
    });
    let by_summoner = || {
        let summoner_id = account?.summoner_id;
        select
            .my_team
            .iter()
            .position(|player| player.summoner_id != 0 && player.summoner_id == summoner_id)
    };
    match (by_cell, by_summoner()) {
        (Some(index), _) => (Some(index), "by-cell"),
        (None, Some(index)) => (Some(index), "by-summoner"),
        (None, None) => (None, "none"),
    }
}

/// Ile osób drużyny ma już przydzieloną postać.
fn with_champion(team: &[ChampSelectPlayer]) -> usize {
    team.iter().filter(|player| player.champion_id != 0).count()
}

/// Czy sesja gameflow opisuje wybór postaci, który właśnie trwa — a nie poprzedni, skończony
/// mecz, którego sesja bywa jeszcze dostępna w wyborze ARAM. Musi mieć identyfikator, którego
/// baza nie ma jako meczu ze statystykami (`finished`), którego automat nie widział jako minionej
/// gry (`seen`) albo który jest bieżącym meczem automatu (`current` — odświeżenie własnego
/// wyboru to nadal żywy wybór; `seen` ma wyłapywać poprzedni, skończony mecz, nie bieżący),
/// i mówić o grze trwającej: wyborze, starcie albo trakcie (sesja prawdziwego meczu może przyjść,
/// zanim klient zmieni fazę).
fn is_live_pick(
    session: &GameflowSession,
    finished: bool,
    seen: Option<i64>,
    current: Option<i64>,
) -> bool {
    let game_id = session.game_data.game_id;
    game_id != 0
        && !finished
        && (seen != Some(game_id) || current == Some(game_id))
        && is_ongoing_phase(&session.phase)
}

/// Wszyscy gracze sesji: pierwsza lista, potem druga.
fn session_players<'a>(session: &'a GameflowSession) -> impl Iterator<Item = &'a TeamPlayer> + 'a {
    session
        .game_data
        .team_one
        .iter()
        .chain(&session.game_data.team_two)
}

/// Czy lista graczy sesji zawiera konto `puuid` — czy sesja opisuje mecz tego konta.
fn session_lists(session: &GameflowSession, puuid: &str) -> bool {
    session_players(session).any(|member| member.puuid == puuid)
}

/// Zapisuje szkielet meczu, chyba że baza ma już ten mecz ze statystykami — wtedy zostawia go
/// w spokoju i podaje `true`. Szkielet niczego by nie dodał, a mógłby dopisać graczy, których
/// pełny mecz nie ma, albo przestawić drużyny (mecz skończony, zanim program go zobaczył
/// [zgłoszenie 9, pkt 13], albo uzupełniony w tle).
fn save_skeleton(db: &Db, record: &MatchRecord) -> AppResult<bool> {
    let conn = db.lock()?;
    if get_match(&conn, record.game_id)?.is_some_and(|saved| saved.stats_fetched) {
        return Ok(true);
    }
    upsert_skeleton(&conn, record).map(|_| false)
}

/// Jak [`wait_for_stats_with`] z odstępami produkcyjnymi: 5, 10, 20, 40, 60, 60, … s do 10 minut.
pub async fn wait_for_stats<S: Source>(
    lcu: &S,
    db: &Db,
    game_id: i64,
    emitter: &(dyn Emitter + Send + Sync),
) -> bool {
    wait_for_stats_with(lcu, db, game_id, emitter, &Timing::default().stats_delays).await
}

async fn next_event(feed: Option<&mut Box<dyn EventFeed>>) -> Option<LcuEvent> {
    match feed {
        Some(feed) => feed.next_event().await,
        None => None,
    }
}

/// Próba otwarcia nowego strumienia zdarzeń w tle: zadanie i kanał jego wyniku.
struct Opening {
    task: JoinHandle<()>,
    result: oneshot::Receiver<AppResult<Box<dyn EventFeed>>>,
}

/// Czeka do terminu ponowienia otwarcia strumienia; bez terminu gałąź `select!` jest nieaktywna.
async fn wait_open_deadline(at: Option<time::Instant>) {
    match at {
        Some(at) => time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Czeka do terminu trzymanego w stanie (odczyt sesji, zegar „Końca gry”); bez terminu gałąź
/// `select!` jest nieaktywna, a sam termin zostaje w stanie — przerwanie go nie gubi [W-4, W-8].
async fn wait_state_deadline(at: Option<Instant>) {
    match at {
        Some(at) => time::sleep_until(time::Instant::from_std(at)).await,
        None => std::future::pending().await,
    }
}

/// Czeka na wynik próby otwarcia strumienia w tle; bez próby gałąź `select!` jest nieaktywna.
async fn wait_opening(opening: &mut Option<Opening>) -> Option<AppResult<Box<dyn EventFeed>>> {
    match opening.as_mut() {
        // `Pin::new` zamiast `.await` na odbiorniku: odbiornika nie wolno przenosić, bo
        // przerwanie gałęzi przez `select!` musi zostawić go w strukturze.
        Some(opening) => Some(match std::pin::Pin::new(&mut opening.result).await {
            Ok(result) => result,
            // Zadanie zniknęło, zanim podało wynik (np. panika): traktujemy jak nieudaną próbę.
            Err(_) => Err(AppError::Message("stream open task stopped".into())),
        }),
        None => std::future::pending().await,
    }
}

/// Pyta o konto klienta: `Ok(None)`, gdy klient jeszcze go nie podał (404) albo podał bez
/// identyfikatora — niepełna odpowiedź w trakcie logowania nie jest kontem [zgłoszenie 12, pkt 2].
async fn asked_account<S: Source>(lcu: &S) -> AppResult<Option<CurrentSummoner>> {
    match lcu.current_summoner().await {
        Ok(current) => Ok((!current.puuid.is_empty()).then_some(current)),
        Err(AppError::Lcu(LcuError::NotFound)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Czeka na konto klienta, który już odpowiada, a jeszcze się nie loguje (404 na pytanie o konto):
/// pyta co `wait`, łącznie [`ACCOUNT_RETRIES`] + 1 razy. `Ok(None)` — klient nadal bez konta, a to
/// nie jest błąd; inne błędy (klient zniknął, odrzucił poświadczenia) wracają do zgłoszenia.
async fn wait_for_account<S: Source>(
    lcu: &S,
    wait: Duration,
) -> AppResult<Option<CurrentSummoner>> {
    for _ in 0..ACCOUNT_RETRIES {
        match asked_account(lcu).await {
            Ok(Some(current)) => return Ok(Some(current)),
            Ok(None) => tokio::time::sleep(wait).await,
            Err(error) => return Err(error),
        }
    }
    asked_account(lcu).await
}

/// Szuka poświadczeń klienta poza wątkami runtime'u: skan procesów (sysinfo z wierszami poleceń)
/// bywa dłuższy niż jedno zadanie async i blokowałby pozostałe [recenzja pełna].
async fn find_creds(
    source: &Arc<dyn Fn() -> Option<Credentials> + Send + Sync>,
) -> Option<Credentials> {
    let source = source.clone();
    tokio::task::spawn_blocking(move || source())
        .await
        .ok()
        .flatten()
}

/// Komunikat ekranu „klient niedostępny”: przy błędzie połączenia sam szczegół techniczny,
/// bo napis nad nim mówi już o braku połączenia.
fn unreachable_text(error: &AppError) -> String {
    match error {
        AppError::Lcu(LcuError::Transport(detail)) => detail.clone(),
        other => other.to_string(),
    }
}

/// Zdarzenie dla okna, gdy znajdzie się nowy mecz do zapisania: `show-window` podnosi okno
/// i daje mu fokus (ustawienie „Pokaż okno aplikacji po wykryciu gry”), `game-found` tylko sygnalizuje
/// grę, nie przejmując focusa. W trybie demo okno już jest widoczne — nic się nie dzieje.
pub fn found_event(wake: bool, demo: bool) -> Option<&'static str> {
    match (demo, wake) {
        (true, _) => None,
        (false, true) => Some("show-window"),
        (false, false) => Some("game-found"),
    }
}

/// Nazwa widoku do dziennika.
fn view_name(view: View) -> &'static str {
    match view {
        View::Setup => "setup",
        View::Now => "now",
        View::Postgame => "postgame",
        View::History => "history",
    }
}

impl ProblemKind {
    /// Nazwa rodzaju problemu do dziennika.
    fn tag(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Failure => "failure",
        }
    }
}

/// Czy błąd oznacza, że klient przestał odpowiadać.
fn client_gone(error: &AppError) -> bool {
    matches!(
        error,
        AppError::Lcu(LcuError::Unauthorized | LcuError::Transport(_))
    )
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        ChampSelectPlayer, ChampSelectSession, CurrentSummoner, GameflowGameData, GameflowSession,
        QueueInfo, Throttle, Timing, found_event, is_live_pick, local_player,
    };

    #[test]
    fn stats_polling_finishes_within_ten_minutes() {
        // [design §7.3 pkt 5, §15 pkt 3] ostatnie pytanie o pełny mecz wypada najpóźniej
        // 10 minut po końcu gry — śpiemy przed każdą próbą, więc suma odstępów to jej czas.
        let delays = Timing::default().stats_delays;
        let total: std::time::Duration = delays.iter().sum();
        assert!(!delays.is_empty());
        assert!(
            total <= std::time::Duration::from_secs(600),
            "ostatnia próba po {total:?}"
        );
        assert!(
            total >= std::time::Duration::from_secs(540),
            "harmonogram urwany za wcześnie: {total:?}"
        );
    }

    #[test]
    fn throttle_reports_the_first_event_and_then_every_twelfth() {
        // Wpisy powtarzające się co tyknięcie (klient niedostępny, nieudane sprawdzenie fazy)
        // trafiają do dziennika za pierwszym razem i potem co dwunasty — bez dwóch obok siebie.
        let mut throttle = Throttle::default();
        let mut reported = Vec::new();
        for _ in 1..=40 {
            if throttle.tick() {
                reported.push(throttle.count());
            }
        }

        assert_eq!(reported, [1, 13, 25, 37]);
    }

    #[test]
    fn throttle_keeps_reporting_after_its_counter_wraps() {
        // Stan trwający dłużej niż zakres licznika (u16 tyknięć, ponad 91 godzin) nie może
        // uciszyć dziennika na stałe (uwaga recenzenta).
        let mut throttle = Throttle::default();
        let mut later_reports = 0;
        for tick in 1..=70_000u32 {
            if throttle.tick() && tick > 70_000 - 24 {
                later_reports += 1;
            }
        }

        assert_eq!(later_reports, 2, "po przepełnieniu licznika wpisy ustały");
    }

    #[test]
    fn a_found_game_raises_the_window_only_when_waking_is_on() {
        assert_eq!(found_event(false, false), Some("game-found"));
        assert_eq!(found_event(true, false), Some("show-window"));
        assert_eq!(found_event(false, true), None);
        assert_eq!(found_event(true, true), None);
    }

    #[test]
    fn the_local_player_of_a_champ_select_is_sought_among_allies_only() {
        // Komórki 0–4 po obu stronach: użytkownik w komórce 3 sojuszników (identyfikator
        // przywoływacza konta), przeciwnik w komórce 3 — ktoś inny.
        let player = |cell_id: i64, summoner_id: u64| ChampSelectPlayer {
            cell_id,
            summoner_id,
            puuid: format!("obf-{summoner_id}"),
            champion_id: 0,
        };
        let select = ChampSelectSession {
            local_player_cell_id: Some(3),
            my_team: vec![
                player(0, 1006),
                player(1, 1007),
                player(2, 1008),
                player(3, 1005),
                player(4, 1009),
            ],
            their_team: vec![
                player(0, 1011),
                player(1, 1012),
                player(2, 1013),
                player(3, 1014),
                player(4, 1015),
            ],
        };
        let account = CurrentSummoner {
            puuid: "ja".into(),
            game_name: "Ja".into(),
            tag_line: "T".into(),
            summoner_id: 1005,
        };

        assert_eq!(local_player(&select, Some(&account)), (Some(3), "by-cell"));
        assert_eq!(local_player(&select, None), (Some(3), "by-cell"));

        // Obie wskazówki pasują do różnych osób (niespójne dane): decyduje komórka.
        let torn = ChampSelectSession {
            local_player_cell_id: Some(0),
            my_team: vec![player(0, 1006), player(1, 1005)],
            their_team: Vec::new(),
        };
        assert_eq!(local_player(&torn, Some(&account)), (Some(0), "by-cell"));

        // Brak komórki lokalnego gracza (null w odpowiedzi klienta) nie może wskazać sojusznika
        // z komórki 0 [recenzja 0.2.0..0.2.3]: zostaje sam identyfikator przywoływacza konta.
        let no_cell = ChampSelectSession {
            local_player_cell_id: None,
            my_team: vec![player(0, 1006), player(3, 1005)],
            their_team: select.their_team.clone(),
        };
        assert_eq!(
            local_player(&no_cell, Some(&account)),
            (Some(1), "by-summoner")
        );
        assert_eq!(local_player(&no_cell, None), (None, "none"));

        // Komórka lokalnego gracza nie pasuje do żadnego sojusznika (numeracja się zmieniła):
        // o użytkowniku mówi identyfikator przywoływacza konta.
        let renumbered = ChampSelectSession {
            local_player_cell_id: Some(9),
            my_team: vec![player(5, 1006), player(6, 1005)],
            their_team: select.their_team.clone(),
        };
        assert_eq!(
            local_player(&renumbered, Some(&account)),
            (Some(1), "by-summoner")
        );
        assert_eq!(local_player(&renumbered, None), (None, "none"));

        // Konto po stronie przeciwników — z tym samym numerem komórki i identyfikatorem: nikt
        // wśród sojuszników nie jest użytkownikiem, więc nikt nie dostaje jego puuid.
        let swapped = ChampSelectSession {
            local_player_cell_id: Some(3),
            my_team: vec![player(0, 1006), player(1, 1007)],
            their_team: vec![player(0, 1011), player(3, 1005)],
        };
        assert_eq!(local_player(&swapped, Some(&account)), (None, "none"));

        // Identyfikator 0 nie jest niczyim identyfikatorem.
        let unnamed = ChampSelectSession {
            local_player_cell_id: Some(9),
            my_team: vec![player(0, 0)],
            their_team: Vec::new(),
        };
        let no_account = CurrentSummoner {
            summoner_id: 0,
            ..account.clone()
        };
        assert_eq!(local_player(&unnamed, Some(&no_account)), (None, "none"));
    }

    #[test]
    fn only_the_session_of_the_live_pick_is_the_picks_own() {
        let session = |phase: &str, game_id: i64| GameflowSession {
            phase: phase.into(),
            game_data: GameflowGameData {
                game_id,
                game_mode: String::new(),
                queue: QueueInfo::default(),
                team_one: Vec::new(),
                team_two: Vec::new(),
            },
        };

        // Sesja własnego wyboru: nowy mecz w fazie gry trwającej — także starcie, gra i ponowne
        // połączenie, bo sesja prawdziwego meczu może wyprzedzić zmianę fazy u klienta.
        for phase in ["ChampSelect", "GameStart", "InProgress", "Reconnect"] {
            assert!(
                is_live_pick(&session(phase, 7), false, None, None),
                "{phase}"
            );
        }
        // Inny mecz niż ostatnio widziany.
        assert!(is_live_pick(
            &session("ChampSelect", 8),
            false,
            Some(7),
            None
        ));

        // Poprzedni, skończony mecz: w bazie ze statystykami albo widziany jako miniona gra.
        assert!(!is_live_pick(&session("InProgress", 7), true, None, None));
        assert!(!is_live_pick(
            &session("ChampSelect", 7),
            false,
            Some(7),
            None
        ));
        // Odświeżenie własnego, bieżącego meczu to nadal żywy wybór.
        assert!(is_live_pick(
            &session("ChampSelect", 7),
            false,
            Some(7),
            Some(7)
        ));
        // Koniec gry, spoczynek, powtórka; sesja bez meczu.
        for phase in [
            "WaitingForStats",
            "EndOfGame",
            "PreEndOfGame",
            "Lobby",
            "None",
            "Replay",
        ] {
            assert!(
                !is_live_pick(&session(phase, 7), false, None, None),
                "{phase}"
            );
        }
        assert!(!is_live_pick(&session("ChampSelect", 0), false, None, None));
    }
}
