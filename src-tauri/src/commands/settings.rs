//! Komendy ustawień: odczyt, zapis i wspólne efekty ustawień w działającym programie.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

use tauri::{AppHandle, Emitter as _, Manager as _};

use super::ToMachine;
use crate::config::{self, Config};
use crate::error::{AppError, AppResult};
use crate::events::event;
use crate::flow::state::Input;
use crate::model::SettingsView;
use crate::texts::Lang;
use crate::tray;
use crate::window_size::WindowSize;

/// Czy przy znalezieniu gry okno ma się pokazać i dostać fokus (ustawienie „Pokaż okno aplikacji
/// po wykryciu gry”); wspólne dla polecenia ustawień i automatu, bo zmienia się w trakcie.
pub struct WakeOnGame(pub Arc<AtomicBool>);

/// Czy aplikacja gra krótki dźwięk, gdy w wyborze bohaterów (sojusznicy) albo w grze (wrogowie)
/// jest ktoś z zapisanej historii spoza lobby (ustawienie „Dźwięk przy znanym graczu”); wspólne
/// dla polecenia ustawień i supervisora, bo zmienia się w trakcie.
pub struct SoundOnKnownPlayer(pub Arc<AtomicBool>);

/// Ustawienia aplikacji i stan pierwszego uruchomienia.
#[tauri::command]
pub fn get_settings(app: AppHandle) -> AppResult<SettingsView> {
    settings_view(&app)
}

/// Zmienia ustawienia; `None` zostawia wartość bez zmian. Autostart jest od razu dopasowany
/// do nowego ustawienia, a zmiana języka od razu zastosowana (także w menu zasobnika). Rozmiar
/// okna [zgłoszenie 15, pkt 2]: pusty napis znaczy „największy mieszczący się na monitorze”, a wybrany
/// rozmiar jest od razu zastosowany do okna.
#[tauri::command]
pub fn set_settings(
    app: AppHandle,
    autostart: Option<bool>,
    check_updates: Option<bool>,
    language: Option<String>,
    wake_on_game: Option<bool>,
    sound_on_known_player: Option<bool>,
    window_size: Option<String>,
) -> AppResult<SettingsView> {
    let data_dir = config::active_data_dir()?;
    let mut cfg = Config::load(&data_dir)?;
    let previous = cfg.clone();
    let window_size_changed = window_size.is_some();
    if let Some(value) = autostart {
        cfg.autostart = value;
    }
    if let Some(value) = check_updates {
        cfg.check_updates = value;
    }
    if let Some(value) = &language {
        cfg.language = Some(parse_lang(value)?);
    }
    if let Some(value) = &window_size {
        cfg.window_size = parse_window_size(value)?.map(|size| size.key());
    }
    if let Some(value) = wake_on_game {
        cfg.wake_on_game = value;
    }
    if let Some(value) = sound_on_known_player {
        cfg.sound_on_known_player = value;
    }
    cfg.save(&data_dir)?;
    let effects = settings_effects(&previous, &cfg);
    apply_settings_effects(&app, &cfg, effects, window_size_changed, false)?;
    if effects.language_changed {
        notify_language_changed(&app);
    }
    settings_view(&app)
}

/// Efekty ustawień, które program ma od razu zastosować.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SettingsEffects {
    language_changed: bool,
    autostart_changed: bool,
}

/// Co trzeba zrobić po zapisaniu nowej konfiguracji — porównuje stan sprzed zmiany z nowym.
fn settings_effects(previous: &Config, next: &Config) -> SettingsEffects {
    SettingsEffects {
        language_changed: previous.lang() != next.lang(),
        autostart_changed: previous.autostart != next.autostart,
    }
}

/// Efekty, gdy cała konfiguracja się zmienia (kopia, reset, start): wszystko stosowane od razu,
/// bez porównywania z poprzednią wartością.
fn all_effects() -> SettingsEffects {
    SettingsEffects {
        language_changed: true,
        autostart_changed: true,
    }
}

/// Wspólne efekty zmiany ustawień: język rdzenia i zasobnika, flaga „Pokaż okno aplikacji po
/// wykryciu gry”, flaga „Dźwięk przy znanym graczu”, autostart (poza trybem demo, który nie
/// dotyka wpisu użytkownika) oraz rozmiar okna, gdy `resize` — tak przy zmianie ustawień
/// w oknie, po wczytaniu kopii, po resecie danych i przy starcie programu. Błąd autostartu wraca zwykle do wywołującego; przy starcie
/// (`log_autostart_error`) idzie tylko do wyjścia błędów i dziennika, żeby start nie padł.
fn apply_settings_effects(
    app: &AppHandle,
    cfg: &Config,
    effects: SettingsEffects,
    resize: bool,
    log_autostart_error: bool,
) -> AppResult<()> {
    crate::texts::set_lang(cfg.lang());
    tray::set_language(app);
    if let Some(flag) = app.try_state::<WakeOnGame>() {
        flag.0.store(cfg.wake_on_game, AtomicOrdering::Relaxed);
    }
    if let Some(flag) = app.try_state::<SoundOnKnownPlayer>() {
        flag.0
            .store(cfg.sound_on_known_player, AtomicOrdering::Relaxed);
    }
    if effects.autostart_changed
        && !crate::demo::enabled()
        && let Err(error) = tray::sync_autostart(cfg, &tray::PluginAutostart(app.clone()))
    {
        if log_autostart_error {
            eprintln!("Autostart: {error}");
            crate::journal::log("autostart", format!("failed kind={}", error.kind()));
        } else {
            return Err(error);
        }
    }
    // Przykładowe notatki demo idą za językiem interfejsu, żeby ekrany demo były w jednym języku.
    if effects.language_changed
        && crate::demo::enabled()
        && let Some(db) = app.try_state::<Arc<crate::db::Db>>()
    {
        let _ = crate::demo::relabel_notes(&db, cfg.lang());
    }
    if resize {
        apply_window_size(app, cfg)?;
    }
    Ok(())
}

/// Ekrany idą od nowa: krótkie nazwy trybów i przykładowe notatki demo są w nowym języku.
fn notify_language_changed(app: &AppHandle) {
    if let Some(input) = app.try_state::<ToMachine>() {
        let _ = input.0.send(Input::LanguageChanged);
    }
}

/// Stosuje rozmiar okna z konfiguracji do okna głównego i mówi o nim interfejsowi zdarzeniem
/// `window-size` — wspólne dla ustawień, wczytania kopii, resetu danych i startu programu.
pub(crate) fn apply_window_size(app: &AppHandle, cfg: &Config) -> AppResult<()> {
    let (chosen, _) = window_choices(app, cfg)?;
    if let Some(window) = app.get_webview_window("main") {
        let size = chosen.as_deref().and_then(WindowSize::from_key);
        crate::window_size::apply(&window, size).map_err(window_size_error)?;
    }
    let _ = app.emit(event::WINDOW_SIZE, chosen);
    Ok(())
}

/// Błąd ustawiania rozmiaru okna jako komunikat rdzenia z kluczem `core.error.windowSize`.
fn window_size_error(error: impl std::fmt::Display) -> AppError {
    AppError::core_system_args("core.error.windowSize", &[&error.to_string()])
}

/// Rozmiar okna z ustawień [zgłoszenie 15, pkt 2] — nazwa jednego z trzech stałych rozmiarów albo
/// pusty napis (największy mieszczący się na monitorze); każda inna jest błędem.
fn parse_window_size(value: &str) -> AppResult<Option<WindowSize>> {
    match value {
        "" => Ok(None),
        other => WindowSize::from_key(other)
            .map(Some)
            .ok_or_else(|| AppError::core_args("core.error.unknownWindowSize", &[other])),
    }
}

/// Rozmiar okna zastosowany teraz (nazwa; `None` — okno swobodne) i rozmiary do wyboru w
/// ustawieniach — według monitora, na którym stoi okno główne.
fn window_choices(app: &AppHandle, cfg: &Config) -> AppResult<(Option<String>, Vec<String>)> {
    let monitor = app
        .get_webview_window("main")
        .and_then(|window| window.current_monitor().ok().flatten())
        .map(|monitor| *monitor.size());
    let chosen = crate::window_size::from_config(cfg, monitor).map(|size| size.key());
    let offered = crate::window_size::offered(monitor)
        .into_iter()
        .map(|size| size.key())
        .collect();
    Ok((chosen, offered))
}

/// Język z ustawień: „pl” albo „en”; każdy inny jest błędem.
fn parse_lang(value: &str) -> AppResult<Lang> {
    config::known_lang(value)
        .ok_or_else(|| AppError::core_args("core.error.unknownLanguage", &[value]))
}

pub(super) fn settings_view(app: &AppHandle) -> AppResult<SettingsView> {
    let data_dir = config::active_data_dir()?;
    let cfg = Config::load(&data_dir)?;
    let (window_size, window_sizes) = window_choices(app, &cfg)?;
    Ok(SettingsView {
        autostart: cfg.autostart,
        check_updates: cfg.check_updates,
        data_dir: data_dir.to_string_lossy().into_owned(),
        setup_done: cfg.setup_done,
        language: cfg.lang(),
        wake_on_game: cfg.wake_on_game,
        sound_on_known_player: cfg.sound_on_known_player,
        window_size,
        window_sizes,
        version: crate::VERSION.to_string(),
    })
}

/// Stosuje całą konfigurację w działającym programie — język rdzenia i zasobnika, flagę
/// „Pokaż okno aplikacji po wykryciu gry”, flagę „Dźwięk przy znanym graczu”, autostart i rozmiar
/// okna. Wołane po wczytaniu kopii i po „Usuń wszystkie dane”, gdy nowe ustawienia mają
/// obowiązywać od razu.
pub(super) fn apply_config(app: &AppHandle, cfg: &Config) -> AppResult<()> {
    apply_settings_effects(app, cfg, all_effects(), true, false)
}

/// Efekty ustawień przy starcie programu: język rdzenia (bez powiadamiania automatu, który
/// jeszcze nie działa), flaga „Pokaż okno aplikacji po wykryciu gry”, flaga „Dźwięk przy znanym
/// graczu”, autostart (błąd tylko logowany) i rozmiar okna. Wspólne z ustawieniami w oknie, żeby
/// lista efektów się nie rozjechała.
pub(crate) fn apply_startup_effects(app: &AppHandle, cfg: &Config) -> AppResult<()> {
    apply_settings_effects(app, cfg, all_effects(), true, true)
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn a_window_size_setting_is_one_of_the_three_sizes_or_automatic() {
        use crate::window_size::SIZES;

        assert_eq!(parse_window_size("").unwrap(), None);
        assert_eq!(parse_window_size("1344x840").unwrap(), Some(SIZES[0]));
        assert_eq!(parse_window_size("2688x1680").unwrap(), Some(SIZES[2]));
        let error = parse_window_size("1920x1080").unwrap_err();
        assert_eq!(error.to_string(), "nieznany rozmiar okna: 1920x1080");
    }

    #[test]
    fn a_language_setting_is_polish_or_english() {
        assert_eq!(parse_lang("pl").unwrap(), Lang::Pl);
        assert_eq!(parse_lang("en").unwrap(), Lang::En);
        let error = parse_lang("de").unwrap_err();
        assert_eq!(error.to_string(), "nieznany język: de");
    }

    #[test]
    fn settings_effects_compare_the_settings_before_and_after_a_change() {
        let base = Config {
            language: Some(Lang::Pl),
            ..Config::default()
        };
        let changed = Config {
            language: Some(Lang::En),
            autostart: !base.autostart,
            ..base.clone()
        };

        let effects = settings_effects(&base, &changed);
        assert!(effects.language_changed);
        assert!(effects.autostart_changed);
        // Ten sam zapis niczego nie rusza; sam rozmiar okna też nie zmienia języka ani autostartu.
        let same = settings_effects(&base, &base);
        assert!(!same.language_changed);
        assert!(!same.autostart_changed);
        let resized = Config {
            window_size: Some("1344x840".into()),
            ..base.clone()
        };
        let effects = settings_effects(&base, &resized);
        assert!(!effects.language_changed);
        assert!(!effects.autostart_changed);
    }

    #[test]
    fn a_whole_configuration_change_runs_every_effect() {
        let effects = all_effects();
        assert!(effects.language_changed);
        assert!(effects.autostart_changed);
    }

    #[test]
    fn a_window_size_failure_carries_the_core_key() {
        let error = window_size_error(std::io::Error::other("brak okna"));

        assert!(matches!(
            &error,
            AppError::System(crate::error::Text::Core { key, .. }) if *key == "core.error.windowSize"
        ));
        assert_eq!(error.kind(), "system");
    }
}
