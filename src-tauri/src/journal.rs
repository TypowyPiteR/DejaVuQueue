//! Dziennik zdarzeń: krótkie techniczne wpisy do pliku w folderze danych — żeby zgłoszenia
//! (np. „nie wyłapało końca gry”) dało się odtworzyć po fakcie. Wpisy mają czas UTC i kształt
//! `zdarzenie klucz=wartość`; nigdy nie zawierają nazw graczy, identyfikatorów konta ani meczów
//! ani poświadczeń klienta League.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;

/// Nazwa pliku dziennika w folderze danych.
pub const LOG_FILE: &str = "dejavu-queue.log";

/// Plik dziennika zastąpiony przy limicie rozmiaru.
const PREVIOUS_FILE: &str = "dejavu-queue.1.log";

/// Limit rozmiaru bieżącego pliku; starszy plik zajmuje najwyżej tyle samo.
const LIMIT: u64 = 1024 * 1024;

/// Najdłuższy wpis — dłuższe szczegóły są ucinane, żeby pojedynczy komunikat nie zapełnił pliku.
const LINE_LIMIT: usize = 400;

enum Entry {
    Line(String, String),
    Switch(PathBuf),
    Settled(std::sync::mpsc::SyncSender<()>),
}

static QUEUE: OnceLock<Sender<Entry>> = OnceLock::new();

/// Uruchamia zapis dziennika w katalogu danych (osobny wątek). Ponowne wywołanie — np. po zmianie
/// folderu danych — przestawia dziennik na nowy katalog. Gdy pliku nie da się otworzyć, wpisy
/// są pomijane: dziennik nie może zatrzymać programu.
pub fn start(data_dir: &Path) {
    if let Some(queue) = QUEUE.get() {
        // Wątek już działa: tylko zmiana katalogu.
        let _ = queue.send(Entry::Switch(data_dir.to_path_buf()));
        return;
    }
    let (send, receive) = std::sync::mpsc::channel();
    if QUEUE.set(send).is_err() {
        // Inny wątek nas ubiegł: jego kolejka już przyjmuje wpisy.
        return;
    }
    let dir = data_dir.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("journal".into())
        .spawn(move || {
            let mut journal = open_journal(&dir);
            let mut complained = false;
            for entry in receive {
                match entry {
                    Entry::Line(event, detail) => {
                        let Some(open) = journal.as_mut() else {
                            continue;
                        };
                        match open.write(&event, detail) {
                            Ok(()) => complained = false,
                            Err(error) if !complained => {
                                complained = true;
                                eprintln!("Dziennik: {error}");
                            }
                            Err(_) => {}
                        }
                    }
                    Entry::Switch(dir) => journal = open_journal(&dir),
                    Entry::Settled(ack) => {
                        let _ = ack.send(());
                    }
                }
            }
        });
    if let Err(error) = spawned {
        // Bez wątku nikt nie czyta kolejki: `log` pomija wtedy wpisy, a program działa dalej.
        eprintln!("Dziennik: {error}");
    }
}

/// Dopisuje wpis. Bez skutku, gdy dziennik nie został uruchomiony albo jego plik jest niedostępny.
pub fn log(event: &str, detail: impl fmt::Display) {
    if let Some(queue) = QUEUE.get() {
        let _ = queue.send(Entry::Line(event.to_string(), detail.to_string()));
    }
}

/// Czeka, aż dotychczasowe wpisy znajdą się w pliku (testy).
#[doc(hidden)]
pub fn settle() {
    if let Some(queue) = QUEUE.get() {
        let (ack, done) = std::sync::mpsc::sync_channel(1);
        if queue.send(Entry::Settled(ack)).is_ok() {
            let _ = done.recv();
        }
    }
}

/// Czeka najwyżej `wait`, aż wpisy nadane przed tym wywołaniem znajdą się w pliku
/// [zgłoszenie 12, pkt 1]. Program woła to przed wyjściem: wątek dziennika ginie razem z procesem,
/// więc wpisy czekające w kolejce nie zdążyłyby trafić do pliku. `true`, gdy nie było czego czekać
/// albo wszystko zostało zapisane; `false`, gdy czas minął.
pub fn drain(wait: Duration) -> bool {
    let Some(queue) = QUEUE.get() else {
        return true;
    };
    let (ack, done) = std::sync::mpsc::sync_channel(1);
    // Nikt nie czyta kolejki: nie ma na co czekać.
    if queue.send(Entry::Settled(ack)).is_err() {
        return true;
    }
    done.recv_timeout(wait).is_ok()
}

/// Czas `ms` od epoki zapisany jak w ISO 8601 w UTC, z milisekundami.
fn stamp(ms: i64) -> String {
    const DAY_MS: i64 = 86_400_000;
    let (days, of_day) = (ms.div_euclid(DAY_MS), ms.rem_euclid(DAY_MS));
    let (year, month, day) = civil_from_days(days);
    let (seconds, millis) = (of_day / 1000, of_day % 1000);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// Data gregoriańska (rok, miesiąc, dzień) dla dnia `days` od 1970-01-01 (algorytm Hinnanta).
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_position = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_position + 2) / 5 + 1;
    let month = if month_position < 10 {
        month_position + 3
    } else {
        month_position - 9
    };
    (
        if month <= 2 { year + 1 } else { year },
        month as u32,
        day as u32,
    )
}

/// Bieżący czas w milisekundach od epoki (0, gdy zegar jest przed nią).
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// Tekst w jednej linijce, ucięty do `LINE_LIMIT` bajtów bez rozdzielania znaków.
fn one_line(text: &str) -> String {
    let mut flat = String::with_capacity(text.len());
    for character in text.chars() {
        let replacement = match character {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        };
        if flat.len() + replacement.len_utf8() > LINE_LIMIT {
            break;
        }
        flat.push(replacement);
    }
    flat
}

/// Dziennik w jednym katalogu: dopisuje linijki do pliku i przy limicie zachowuje stary plik.
struct Journal {
    dir: PathBuf,
    limit: u64,
    file: Option<std::io::BufWriter<std::fs::File>>,
    written: u64,
    /// Czy nieudany obrót pliku był już zgłoszony na wyjście błędów (raz na otwarcie).
    rotation_failed: bool,
}

/// Otwiera dziennik w katalogu danych; nieudane otwarcie zgłasza na wyjście błędów — bez dziennika
/// program działa dalej, ale to nie może zostać bez śladu.
fn open_journal(dir: &Path) -> Option<Journal> {
    match Journal::open(dir, LIMIT) {
        Ok(journal) => Some(journal),
        Err(error) => {
            eprintln!("Dziennik: {error}");
            None
        }
    }
}

impl Journal {
    /// Otwiera (albo tworzy) plik dziennika w `dir` i zapisuje w nim wpis o starcie.
    fn open(dir: &Path, limit: u64) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut journal = Self {
            dir: dir.to_path_buf(),
            limit,
            file: None,
            written: 0,
            rotation_failed: false,
        };
        journal.sink()?;
        journal.write(
            "start",
            format!(
                "version={} time=utc note=\"no player names, no client credentials\"",
                crate::VERSION
            ),
        )?;
        Ok(journal)
    }

    /// Dopisuje jeden wpis; zajmuje zawsze dokładnie jedną linijkę.
    fn write(&mut self, event: &str, detail: impl fmt::Display) -> std::io::Result<()> {
        let line = one_line(&format!("{} {} {}", stamp(now_ms()), event, detail));
        // Bez szczegółów po zdarzeniu nie zostaje spacja.
        let line = line.trim_end();
        let bytes = line.len() as u64 + 1;
        // Wpis, który nie mieści się w bieżącym pliku, otwiera następny — chyba że sam jest
        // dłuższy niż limit: wtedy trafia do świeżego pliku, bo żaden wpis nie może przepaść.
        if self.written > 0 && self.written + bytes > self.limit && self.rotate().is_err() {
            // Nieudany obrót (np. poprzedni plik otwarty w innym programie) nie może zatrzymać
            // dziennika: wpisy idą dalej do bieżącego pliku, choć przekracza limit.
            if !self.rotation_failed {
                self.rotation_failed = true;
                eprintln!("Dziennik: nie udało się zachować poprzedniego pliku dziennika");
            }
        }
        let sink = self.sink()?;
        sink.write_all(line.as_bytes())?;
        sink.write_all(b"\n")?;
        sink.flush()?;
        self.written += bytes;
        Ok(())
    }

    /// Ścieżka bieżącego pliku dziennika.
    fn path(&self) -> PathBuf {
        self.dir.join(LOG_FILE)
    }

    /// Otwarty plik do dopisywania; otwiera go, gdy jest zamknięty.
    fn sink(&mut self) -> std::io::Result<&mut std::io::BufWriter<std::fs::File>> {
        if self.file.is_none() {
            let file = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(self.path())?;
            self.written = file.metadata()?.len();
            self.file = Some(std::io::BufWriter::new(file));
        }
        Ok(self.file.as_mut().expect("powyżej plik jest otwarty"))
    }

    /// Zamyka bieżący plik i zostawia go pod nazwą poprzedniego; następny wpis otwiera nowy.
    fn rotate(&mut self) -> std::io::Result<()> {
        if let Some(mut file) = self.file.take() {
            file.flush()?;
        }
        std::fs::rename(self.path(), self.dir.join(PREVIOUS_FILE))?;
        self.written = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    fn lines(dir: &Path, name: &str) -> Vec<String> {
        read(dir, name).lines().map(str::to_string).collect()
    }

    /// Dziennik bez wpisu o starcie: same wpisy z testu.
    fn bare_journal(dir: &Path, limit: u64) -> Journal {
        let mut journal = Journal::open(dir, limit).unwrap();
        journal.written = 0;
        fs::write(journal.path(), "").unwrap();
        journal
    }

    #[test]
    fn stamp_writes_utc_time_with_milliseconds() {
        assert_eq!(stamp(0), "1970-01-01T00:00:00.000Z");
        // Rok przestępny: 29 lutego 2000, 12:34:56.789.
        assert_eq!(stamp(951_827_696_789), "2000-02-29T12:34:56.789Z");
        assert_eq!(stamp(1_734_567_890_123), "2024-12-19T00:24:50.123Z");
        // Koniec doby i koniec roku.
        assert_eq!(stamp(86_399_999), "1970-01-01T23:59:59.999Z");
        assert_eq!(stamp(1_735_689_599_999), "2024-12-31T23:59:59.999Z");
    }

    #[test]
    fn lines_carry_a_stamp_the_event_and_its_detail() {
        let dir = tempfile::tempdir().unwrap();
        let mut journal = bare_journal(dir.path(), 1 << 20);

        journal.write("phase", "InProgress source=event").unwrap();
        journal.write("client-gone", "").unwrap();

        let lines = lines(dir.path(), LOG_FILE);
        assert_eq!(lines.len(), 2);
        let (stamp, rest) = lines[0].split_once(' ').expect("czas i zdarzenie");
        assert_eq!(rest, "phase InProgress source=event");
        assert!(
            stamp.ends_with('Z')
                && stamp.len() == "2024-12-19T01:31:30.123Z".len()
                && stamp.as_bytes()[4] == b'-'
                && stamp.as_bytes()[10] == b'T',
            "{stamp}"
        );
        // Bez szczegółów po zdarzeniu nie ma nic — ani spacji.
        assert!(lines[1].ends_with(" client-gone"), "{}", lines[1]);
    }

    #[test]
    fn the_file_opens_with_a_line_about_the_start() {
        let dir = tempfile::tempdir().unwrap();

        Journal::open(dir.path(), 1 << 20).unwrap();

        let lines = lines(dir.path(), LOG_FILE);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains(" start version="), "{}", lines[0]);
        assert!(!lines[0].contains(crate::db::DB_FILE), "bez ścieżek");
    }

    #[test]
    fn an_entry_is_always_one_line_and_never_too_long() {
        let dir = tempfile::tempdir().unwrap();
        let mut journal = bare_journal(dir.path(), 1 << 20);

        journal
            .write("error", "pierwsza linia\ndruga\rtabela\tkoniec")
            .unwrap();
        journal.write("error", "x".repeat(5_000)).unwrap();

        let lines = lines(dir.path(), LOG_FILE);
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].ends_with("error pierwsza linia druga tabela koniec"),
            "{}",
            lines[0]
        );
        assert!(lines[1].len() <= LINE_LIMIT, "{}", lines[1].len());
        assert!(lines[1].contains(" error xxx"), "{}", lines[1]);
    }

    #[test]
    fn a_unicode_detail_cut_at_the_limit_stays_valid_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut journal = bare_journal(dir.path(), 1 << 20);

        // Znaki dwubajtowe na całej długości: cięcie nie może rozdzielić znaku (plik musiałby
        // przestać być poprawnym tekstem, a `read` by się nie powiodło).
        journal.write("error", "ż".repeat(400)).unwrap();

        let lines = lines(dir.path(), LOG_FILE);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].len() <= LINE_LIMIT, "{}", lines[0].len());
        assert!(lines[0].ends_with('ż'), "{}", lines[0]);
    }

    #[test]
    fn the_log_rotates_at_its_limit_keeping_the_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let limit = 700;
        let mut journal = bare_journal(dir.path(), limit);

        let mut written = Vec::new();
        for index in 0..40 {
            let detail = format!("number={index}");
            journal.write("entry", &detail).unwrap();
            written.push(detail);
        }

        let current = fs::metadata(journal.path()).unwrap().len();
        assert!(current <= limit, "bieżący plik: {current} B");
        let previous = read(dir.path(), PREVIOUS_FILE);
        assert!(!previous.is_empty(), "brak poprzedniego pliku");
        // Zamknięcie nie wyprowadza czasu życia argumentu: to zwykła funkcja.
        fn entries(text: &str) -> Vec<&str> {
            text.lines()
                .filter_map(|line| line.split("entry ").nth(1))
                .collect()
        }
        let in_previous = entries(&previous);
        let current_text = read(dir.path(), LOG_FILE);
        let in_current = entries(&current_text);
        let mut seen = in_previous.clone();
        seen.extend_from_slice(&in_current);
        // Przepada tylko cały plik zastąpiony przy drugim obrocie: to, co zostało, to koniec
        // zapisu, każdy wpis dokładnie raz i w kolejności.
        let expected: Vec<&str> = written.iter().map(String::as_str).collect();
        assert_eq!(seen, expected[expected.len() - seen.len()..]);
        // Oba pliki mają treść: poprzedni to cały zastąpiony plik, bieżący — końcówka zapisu.
        assert!(in_previous.len() >= 5 && in_current.len() >= 5, "{seen:?}");
        assert!(in_previous.len() < 40);
    }

    #[test]
    fn a_line_longer_than_the_limit_is_still_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut journal = bare_journal(dir.path(), 100);

        journal.write("entry", "krótki").unwrap();
        journal.write("entry", "dłuższy niż cały limit").unwrap();
        journal.write("entry", "ostatni").unwrap();

        let all = format!(
            "{}\n{}",
            read(dir.path(), PREVIOUS_FILE),
            read(dir.path(), LOG_FILE)
        );
        for detail in ["krótki", "dłuższy niż cały limit", "ostatni"] {
            assert!(all.contains(detail), "{detail}");
        }
    }

    #[test]
    fn an_existing_log_is_appended_to_and_a_full_one_is_rotated_first() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(LOG_FILE), "stary wpis\n").unwrap();
        let mut journal = Journal::open(dir.path(), 1 << 20).unwrap();

        journal.write("entry", "nowy").unwrap();
        let lines = lines(dir.path(), LOG_FILE);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], "stary wpis");
        assert!(lines[1].contains(" start version="), "{}", lines[1]);
        assert!(lines[2].ends_with(" entry nowy"), "{}", lines[2]);

        // Plik już pełny: pierwszy wpis (tu: o starcie) trafia do nowego pliku, a stary zostaje
        // jako poprzedni.
        let full = tempfile::tempdir().unwrap();
        fs::write(full.path().join(LOG_FILE), "x".repeat(600)).unwrap();
        let mut journal = Journal::open(full.path(), 600).unwrap();
        journal.write("entry", "po limicie").unwrap();
        assert_eq!(read(full.path(), PREVIOUS_FILE), "x".repeat(600));
        assert!(read(full.path(), LOG_FILE).contains("entry po limicie"));
    }

    #[test]
    fn a_folder_that_cannot_hold_the_file_is_an_error_not_a_panic() {
        let file = tempfile::NamedTempFile::new().unwrap();
        // „Katalog” jest zwykłym plikiem: otwarcie dziennika tam musi się nie powieść bez paniki.
        assert!(Journal::open(file.path(), 1 << 20).is_err());
    }

    #[test]
    fn a_failed_rotation_keeps_writing_to_the_current_file() {
        // Poprzedni plik dziennika zajęty przez inny program (tu: w jego miejscu katalog): obrót
        // się nie udaje, ale dziennik nie może stanąć — wpisy idą dalej do bieżącego pliku
        // (uwaga recenzenta: dotąd każdy kolejny wpis przepadał do skutku).
        let dir = tempfile::tempdir().unwrap();
        let mut journal = bare_journal(dir.path(), 300);
        fs::create_dir(dir.path().join(PREVIOUS_FILE)).unwrap();

        for index in 0..20 {
            journal.write("entry", format!("number={index}")).unwrap();
        }

        let text = read(dir.path(), LOG_FILE);
        for index in 0..20 {
            assert!(
                text.contains(&format!("entry number={index}")),
                "{index}\n{text}"
            );
        }
    }

    #[test]
    fn the_shared_journal_writes_what_the_app_logs_and_follows_the_data_folder() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();

        // Przed uruchomieniem wpis nic nie robi.
        log("before-start", "");
        start(first.path());
        log("phase", "Lobby source=connect");
        // Zmiana folderu danych: dalsze wpisy idą do nowego katalogu.
        start(second.path());
        log("phase", "None source=poll");
        // Odczekanie przed wyjściem [zgłoszenie 12, pkt 1]: wpisy nadane przed nim trafiają do
        // pliku, choć nikt nie woła `settle` — tak robi program przed zakończeniem.
        for index in 0..300 {
            log("entry", format!("number={index}"));
        }
        assert!(
            drain(Duration::from_secs(5)),
            "odczekanie dziennika nie zdążyło"
        );

        let in_first = read(first.path(), LOG_FILE);
        let in_second = read(second.path(), LOG_FILE);
        assert!(in_first.contains(" start version="), "{in_first}");
        assert!(
            in_first.contains("phase Lobby source=connect"),
            "{in_first}"
        );
        assert!(in_second.contains("phase None source=poll"), "{in_second}");
        for index in 0..300 {
            assert!(
                in_second.contains(&format!("entry number={index}")),
                "brak wpisu {index}"
            );
        }
        // Drugi katalog dostał własny wpis o starcie, a żaden wpis nie wymienia nazw graczy.
        assert!(in_second.contains(" start version="), "{in_second}");
        assert!(
            !in_first.contains("dejavu-queue.sqlite") && !in_second.contains("dejavu-queue.sqlite")
        );
    }

    #[test]
    fn now_ms_is_a_current_epoch_timestamp_in_milliseconds() {
        let now = now_ms();
        assert!(now > 1_600_000_000_000, "{now}");
    }

    #[test]
    fn drain_without_a_running_journal_is_harmless() {
        // Dziennik działa w procesie wspólnie z innym testem albo wcale — w obu przypadkach
        // odczekanie nie może nic zgubić ani zawiesić.
        assert!(drain(Duration::from_secs(5)));
    }
}
