//! Import historii meczów i uzupełnianie braków [D15]: te same kroki, inny zakres.
//! Wszystkie żądania do klienta są tylko do odczytu, a między nimi jest przerwa — klient robi
//! podobne zapytania, gdy użytkownik przewija własną historię meczów.
//!
//! Jak zachowuje się klient (widziane na żywo, 2026-12-22): indeks historii bywa pusty, dopóki
//! klient go nie załaduje; `gameCount` to liczba meczów strony, nie konta; poza końcem załadowanej
//! historii klient oddaje tę samą stronę albo wcześniejszą, niż proszono. Każda z tych sytuacji
//! kończy import — pętla nie może krążyć.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::db::game_data::{WEEK_MS, game_data_async};
use crate::db::matches::get_match;
use crate::error::{AppError, AppResult, LcuError};
use crate::flow::source::Source;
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
/// co najwyżej [`BACKFILL_MAX`]. Brak indeksu w kliencie nie jest błędem — nic do zrobienia.
pub async fn backfill_missing<S: Source>(
    lcu: &S,
    db: &Db,
    account: &Account,
    progress: Progress<'_>,
) -> AppResult<ImportReport> {
    match backfill_missing_with(lcu, db, account, PAUSE, progress).await {
        Err(AppError::Lcu(LcuError::NotFound)) => Ok(ImportReport::default()),
        result => result,
    }
}

/// Jak [`backfill_missing`], z własną przerwą między zapytaniami (testy podają zero).
pub async fn backfill_missing_with<S: Source>(
    lcu: &S,
    db: &Db,
    account: &Account,
    pause: Duration,
    progress: Progress<'_>,
) -> AppResult<ImportReport> {
    import_pages(lcu, db, account, Some(BACKFILL_MAX), pause, progress, None).await
}

/// Jak [`backfill_missing`], ale mecze z `filtered` (raz uznane za niepodlegające zapisowi)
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
    let queues = queue_names(lcu, db).await;
    let mut beg = 0;
    let mut requested = 0;
    let mut seen = 0;
    let mut previous_first: Option<i64> = None;
    for _ in 0..MAX_PAGES {
        let page = first_page(lcu, beg, pause).await?;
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
            match lcu.full_match(game.game_id).await {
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
            tokio::time::sleep(pause).await;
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
        tokio::time::sleep(pause).await;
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
    let list: Vec<QueueInfo> = game_data_async(db, "queues", WEEK_MS, lcu.queues())
        .await
        .unwrap_or_default();
    list.into_iter()
        .map(|queue| (queue.id, queue.description))
        .collect()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}
