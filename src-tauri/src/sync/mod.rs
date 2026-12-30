//! Import historii meczów i uzupełnianie braków [D15]: te same kroki, inny zakres.
//! Wszystkie żądania do klienta są tylko do odczytu, a między nimi jest przerwa — klient robi
//! podobne zapytania, gdy użytkownik przewija własną historię meczów.
//!
//! Jak zachowuje się klient (widziane na żywo, 2026-12-22): indeks historii bywa pusty, dopóki
//! klient go nie załaduje; `gameCount` to liczba meczów strony, nie konta; poza końcem załadowanej
//! historii klient oddaje tę samą stronę albo wcześniejszą, niż proszono. Każda z tych sytuacji
//! kończy import — pętla nie może krążyć.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::db::game_data::{WEEK_MS, game_data_async};
use crate::db::matches::get_match;
use crate::error::{AppError, AppResult, LcuError};
use crate::flow::source::Source;
use crate::journal::now_ms;
use crate::lcu::raw::{CurrentSummoner, MatchIndex, QueueInfo};
use crate::matches::{Saved, TFT_MAP_ID, save_full_match};
use crate::model::Account;

/// Mecze na stronie indeksu historii.
pub const PAGE: u32 = 20;
/// Przerwa między zapytaniami do klienta.
pub const PAUSE: Duration = Duration::from_millis(300);
/// Ile najnowszych meczów przegląda uzupełnianie braków.
pub const BACKFILL_MAX: u32 = 40;
/// Ile najnowszych meczów pobiera pierwsze uruchomienie.
pub const FIRST_IMPORT: u32 = 20;
/// Najwięcej stron indeksu w jednym przebiegu — zabezpieczenie przed krążeniem.
const MAX_PAGES: u32 = 1000;
/// Ile razy czekać na pierwszą stronę, gdy klient jeszcze nie załadował historii.
const FIRST_PAGE_RETRIES: u32 = 5;
/// Tryb „samotny trening” w indeksie historii.
const PRACTICE_MODE: &str = "PRACTICETOOL";

/// Wynik importu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    /// Pobrane i zapisane mecze (także dokończone szkielety).
    pub fetched: u32,
    /// Mecze już w bazie ze statystykami.
    pub skipped_existing: u32,
    /// Mecze poza zakresem [D17]: TFT, trening, sami boty.
    pub skipped_filtered: u32,
    /// Gracze, których wcześniej nie było w bazie.
    pub new_players: u32,
    /// Mecze, których klient jeszcze nie ma — dokończy je uzupełnianie braków.
    pub failed: u32,
}

/// Postęp importu: liczba meczów, o które już zapytano klienta, i ile ich zostanie
/// (limit albo tyle, ile stron indeksu pokazało do tej pory).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgress {
    pub done: u32,
    pub total: u32,
}

type Progress<'a> = &'a (dyn Fn(ImportProgress) + Send + Sync);

/// Mecze, o których wiadomo, że nie podlegają zapisowi (np. sami boty): uzupełnianie nie pyta
/// o nie klienta przy każdym połączeniu. Trzymane w pamięci — po restarcie programu każdy taki
/// mecz jest zapytany jeszcze raz.
#[derive(Default)]
pub struct Filtered(Mutex<HashSet<i64>>);

impl Filtered {
    pub fn new() -> Self {
        Self::default()
    }

    fn contains(&self, game_id: i64) -> bool {
        self.0.lock().is_ok_and(|set| set.contains(&game_id))
    }

    fn insert(&self, game_id: i64) {
        if let Ok(mut set) = self.0.lock() {
            set.insert(game_id);
        }
    }
}

/// Konto zalogowane w kliencie, w formie modelu aplikacji.
pub fn account_of(summoner: &CurrentSummoner) -> Account {
    Account {
        puuid: summoner.puuid.clone(),
        game_name: summoner.game_name.clone(),
        tag_line: summoner.tag_line.clone(),
        last_seen_ms: now_ms(),
    }
}

/// Import najnowszych meczów konta, których nie ma w bazie albo są w niej bez statystyk.
/// `max` ogranicza liczbę meczów, o które zapytano klienta; `Some(0)` nie wysyła żadnego żądania.
pub async fn import_history<S: Source>(
    lcu: &S,
    db: &Db,
    account: &Account,
    max: Option<u32>,
    progress: Progress<'_>,
) -> AppResult<ImportReport> {
    import_history_with(lcu, db, account, max, PAUSE, progress).await
}

/// Jak [`import_history`], z własną przerwą między zapytaniami (testy podają zero).
pub async fn import_history_with<S: Source>(
    lcu: &S,
    db: &Db,
    account: &Account,
    max: Option<u32>,
    pause: Duration,
    progress: Progress<'_>,
) -> AppResult<ImportReport> {
    import_pages(lcu, db, account, max, pause, progress, None).await
}

/// Uzupełnianie braków [D15]: najnowsze mecze do pierwszej strony indeksu znanej w całości,
/// co najwyżej [`BACKFILL_MAX`], z własną przerwą między zapytaniami (testy podają zero).
pub async fn backfill_missing_with<S: Source>(
    lcu: &S,
    db: &Db,
    account: &Account,
    pause: Duration,
    progress: Progress<'_>,
) -> AppResult<ImportReport> {
    import_pages(lcu, db, account, Some(BACKFILL_MAX), pause, progress, None).await
}

/// Jak [`backfill_missing_with`], ale mecze z `filtered` (raz uznane za niepodlegające zapisowi)
/// są pomijane bez pytania, a nowo odrzucone są do niego dopisywane.
pub async fn backfill_missing_filtered<S: Source>(
    lcu: &S,
    db: &Db,
    account: &Account,
    filtered: &Filtered,
) -> AppResult<ImportReport> {
    match import_pages(
        lcu,
        db,
        account,
        Some(BACKFILL_MAX),
        PAUSE,
        &|_| {},
        Some(filtered),
    )
    .await
    {
        Err(AppError::Lcu(LcuError::NotFound)) => Ok(ImportReport::default()),
        result => result,
    }
}

/// Mecze od najnowszego: dla każdego, którego baza nie ma albo ma bez statystyk, pełny mecz
/// i zapis. Koniec: limit, strona w całości znana albo sygnał, że klient nie ma dalszych meczów.
async fn import_pages<S: Source>(
    lcu: &S,
    db: &Db,
    account: &Account,
    max: Option<u32>,
    pause: Duration,
    progress: Progress<'_>,
    filtered: Option<&Filtered>,
) -> AppResult<ImportReport> {
    let mut report = ImportReport::default();
    let limit = max.unwrap_or(u32::MAX);
    // Wybór 0 nie wysyła żadnego zapytania — także o kolejki.
    if limit == 0 {
        return Ok(report);
    }
    let (queues, queues_requested) = queue_names_tracked(lcu, db).await;
    // Przerwa należy się tylko przed kolejnym żądaniem, po takim, które naprawdę poszło:
    // lista kolejek z pamięci podręcznej i pominięte mecze nie każą czekać.
    let mut pause_before_next = queues_requested;
    let mut beg = 0;
    let mut requested = 0;
    let mut seen = 0;
    let mut previous_first: Option<i64> = None;
    for _ in 0..MAX_PAGES {
        if pause_before_next {
            tokio::time::sleep(pause).await;
        }
        let page = first_page(lcu, beg, pause).await?;
        // Strona indeksu to zawsze żądanie do klienta.
        pause_before_next = true;
        seen += page.games.len() as u32;
        let first = page.games.first().map(|game| game.game_id);
        let earlier = page.index_begin.is_some_and(|start| start < beg);
        if first.is_none() || first == previous_first || earlier {
            break;
        }
        previous_first = first;

        let mut known_page = true;
        for game in &page.games {
            if requested >= limit {
                break;
            }
            // TFT i samotny trening widać już w indeksie — bez pytania o pełny mecz.
            if game.map_id == TFT_MAP_ID || game.game_mode == PRACTICE_MODE {
                report.skipped_filtered += 1;
                continue;
            }
            // Mecz raz uznany za niepodlegający zapisowi: bez pytania do klienta.
            if filtered.is_some_and(|known| known.contains(game.game_id)) {
                report.skipped_filtered += 1;
                continue;
            }
            let existing = db.lock().and_then(|conn| get_match(&conn, game.game_id))?;
            if existing.as_ref().is_some_and(|record| record.stats_fetched) {
                report.skipped_existing += 1;
                continue;
            }
            known_page = false;
            if pause_before_next {
                tokio::time::sleep(pause).await;
            }
            let outcome = lcu.full_match(game.game_id).await;
            pause_before_next = true;
            match outcome {
                // Pusta odpowiedź (bez listy graczy) to mecz jeszcze niedostępny.
                Ok(full) if full.participants.is_empty() => report.failed += 1,
                Ok(full) => {
                    let queue_name = queues.get(&game.queue_id).map(String::as_str).unwrap_or("");
                    match save_full_match(db, game.game_id, &full, &account.puuid, queue_name) {
                        Ok(Saved::Match { new_players }) => {
                            report.fetched += 1;
                            report.new_players += new_players;
                        }
                        Ok(Saved::Filtered) => {
                            report.skipped_filtered += 1;
                            if let Some(known) = filtered {
                                known.insert(game.game_id);
                            }
                        }
                        Err(error) => return Err(error),
                    }
                }
                // Klient uruchomiony ponownie albo przestał odpowiadać — dokończy następne połączenie.
                Err(error @ AppError::Lcu(LcuError::Unauthorized | LcuError::Transport(_))) => {
                    return Err(error);
                }
                // Mecz jeszcze nie jest dostępny; wróci do niego uzupełnianie braków.
                Err(_) => report.failed += 1,
            }
            requested += 1;
            progress(ImportProgress {
                done: requested,
                total: limit.min(seen),
            });
        }
        // Strona w całości znana: w historii nie ma dalszych braków do tego momentu.
        if known_page || requested >= limit {
            break;
        }
        let last = page.index_end.unwrap_or_else(|| {
            beg.saturating_add(page.games.len() as u32)
                .saturating_sub(1)
        });
        if last == u32::MAX {
            break;
        }
        beg = last + 1;
    }
    Ok(report)
}

/// Strona indeksu. Pierwsza bywa pusta, dopóki klient nie załaduje historii — wtedy kilka prób
/// z dłuższą przerwą; konto bez meczów kosztuje tyle samo prób i nic więcej.
async fn first_page<S: Source>(lcu: &S, beg: u32, pause: Duration) -> AppResult<MatchIndex> {
    let mut page = lcu.match_index(beg, beg + PAGE - 1).await?;
    let mut retries = 0;
    while page.games.is_empty() && beg == 0 && retries < FIRST_PAGE_RETRIES {
        retries += 1;
        tokio::time::sleep(pause * 3).await;
        page = lcu.match_index(beg, beg + PAGE - 1).await?;
    }
    Ok(page)
}

/// Identyfikator kolejki → opis; lista od klienta, trzymana w pamięci podręcznej tydzień.
/// Bez klienta jest pusta — mecze dostają wtedy nazwę trybu tylko z sesji.
pub(crate) async fn queue_names<S: Source>(lcu: &S, db: &Db) -> HashMap<i64, String> {
    queue_names_tracked(lcu, db).await.0
}

/// Jak [`queue_names`], a druga wartość mówi, czy naprawdę wysłano żądanie do klienta (wpis
/// w pamięci podręcznej był nieaktualny albo go nie było) — wtedy przed następnym żądaniem
/// należy się przerwa.
async fn queue_names_tracked<S: Source>(lcu: &S, db: &Db) -> (HashMap<i64, String>, bool) {
    let requested = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&requested);
    let loader = async move {
        seen.store(true, Ordering::Relaxed);
        lcu.queues().await
    };
    let list: Vec<QueueInfo> = game_data_async(db, "queues", WEEK_MS, loader)
        .await
        .unwrap_or_default();
    let names = list
        .into_iter()
        .map(|queue| (queue.id, queue.description))
        .collect();
    (names, requested.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    use crate::flow::source::EventFeed;
    use crate::lcu::finder::Credentials;
    use crate::lcu::raw::{
        ChampSelectSession, FullMatch, GameflowSession, IndexGame, Lobby, Summoner,
    };
    use crate::lcu::ws::ReconnectPolicy;

    type Log = Arc<Mutex<Vec<(&'static str, Instant)>>>;

    /// Źródło bez sieci, które notuje każde żądanie i jego czas.
    #[derive(Clone)]
    struct FakeSource {
        log: Log,
        queues_calls: Arc<AtomicUsize>,
        games: Vec<i64>,
    }

    impl FakeSource {
        fn new(games: Vec<i64>) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                queues_calls: Arc::new(AtomicUsize::new(0)),
                games,
            }
        }

        fn record(&self, kind: &'static str) {
            self.log.lock().unwrap().push((kind, Instant::now()));
        }

        fn requests(&self) -> Vec<(&'static str, Instant)> {
            self.log.lock().unwrap().clone()
        }
    }

    fn unused() -> AppError {
        AppError::Message("niepotrzebne w teście".into())
    }

    impl Source for FakeSource {
        async fn open(
            _creds: &Credentials,
            _reconnect: ReconnectPolicy,
            _want_events: bool,
        ) -> AppResult<(Self, Option<Box<dyn EventFeed>>)> {
            Err(unused())
        }

        async fn open_events(&self, _reconnect: ReconnectPolicy) -> AppResult<Box<dyn EventFeed>> {
            Err(unused())
        }

        fn for_background(&self) -> AppResult<Self> {
            Ok(self.clone())
        }

        async fn phase(&self) -> AppResult<String> {
            Err(unused())
        }

        async fn session(&self) -> AppResult<GameflowSession> {
            Err(unused())
        }

        async fn champ_select(&self) -> AppResult<Option<ChampSelectSession>> {
            Err(unused())
        }

        async fn lobby(&self) -> AppResult<Lobby> {
            Err(unused())
        }

        async fn current_summoner(&self) -> AppResult<CurrentSummoner> {
            Err(unused())
        }

        async fn summoner(&self, _summoner_id: u64) -> AppResult<Summoner> {
            Err(unused())
        }

        async fn full_match(&self, game_id: i64) -> AppResult<FullMatch> {
            self.record("full");
            // Pusta odpowiedź (bez graczy) to mecz jeszcze niedostępny — dość na wywołanie.
            Ok(FullMatch {
                game_id,
                ..FullMatch::default()
            })
        }

        async fn match_index(&self, beg: u32, _end: u32) -> AppResult<MatchIndex> {
            self.record("index");
            let games = if beg == 0 {
                self.games
                    .iter()
                    .map(|id| IndexGame {
                        game_id: *id,
                        created_at_ms: 1_700_000_000_000 + id,
                        duration_s: 1200,
                        queue_id: 450,
                        map_id: 12,
                        game_mode: "ARAM".into(),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let last = self.games.len().checked_sub(1).map(|last| last as u32);
            Ok(MatchIndex {
                game_count: self.games.len() as u32,
                games,
                index_begin: Some(beg),
                index_end: last,
            })
        }

        async fn queues(&self) -> AppResult<Vec<QueueInfo>> {
            self.queues_calls.fetch_add(1, Ordering::Relaxed);
            self.record("queues");
            Ok(Vec::new())
        }
    }

    fn account() -> Account {
        Account {
            puuid: "ja".into(),
            game_name: "Ja".into(),
            tag_line: "T".into(),
            last_seen_ms: 0,
        }
    }

    #[tokio::test]
    async fn queue_names_reports_whether_the_client_was_asked_and_then_uses_the_cache() {
        let lcu = FakeSource::new(vec![]);
        let db = crate::db::open_in_memory().unwrap();

        let (_, first) = queue_names_tracked(&lcu, &db).await;
        let (_, second) = queue_names_tracked(&lcu, &db).await;

        assert!(first, "pierwszy odczyt pyta klienta");
        assert!(!second, "drugi odczyt jest z pamięci podręcznej");
        assert_eq!(lcu.queues_calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn pauses_are_between_queues_index_and_first_full_match() {
        let lcu = FakeSource::new(vec![1]);
        let db = crate::db::open_in_memory().unwrap();
        let pause = Duration::from_millis(60);

        import_history_with(&lcu, &db, &account(), Some(1), pause, &|_| {})
            .await
            .unwrap();

        let requests = lcu.requests();
        let kinds: Vec<&str> = requests.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, ["queues", "index", "full"]);
        let queues_to_index = requests[1].1.duration_since(requests[0].1);
        let index_to_full = requests[2].1.duration_since(requests[1].1);
        assert!(
            queues_to_index >= pause / 2,
            "przerwa kolejki→indeks: {queues_to_index:?}"
        );
        assert!(
            index_to_full >= pause / 2,
            "przerwa indeks→pełny mecz: {index_to_full:?}"
        );
    }

    #[tokio::test]
    async fn cached_queues_do_not_add_a_pause_before_the_first_page() {
        let lcu = FakeSource::new(vec![1]);
        let db = crate::db::open_in_memory().unwrap();
        // Rozgrzewamy pamięć podręczną kolejek — import nie zapyta o nie klienta.
        let _ = queue_names(&lcu, &db).await;
        let pause = Duration::from_millis(250);

        let started = Instant::now();
        import_history_with(&lcu, &db, &account(), Some(1), pause, &|_| {})
            .await
            .unwrap();

        let requests = lcu.requests();
        let kinds: Vec<&str> = requests.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, ["queues", "index", "full"]);
        let index_at = requests[1].1.duration_since(started);
        assert!(
            index_at < pause / 2,
            "pierwsza strona bez przerwy po kolejkach z pamięci: {index_at:?}"
        );
        let index_to_full = requests[2].1.duration_since(requests[1].1);
        assert!(
            index_to_full >= pause / 2,
            "przerwa indeks→pełny mecz: {index_to_full:?}"
        );
        assert!(
            started.elapsed() < pause * 2,
            "jedna przerwa, nie więcej: {:?}",
            started.elapsed()
        );
    }
}
