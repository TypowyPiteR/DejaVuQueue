//! Ikona w zasobniku: menu, pokazywanie okna i autostart.

use tauri::{
    AppHandle, Emitter as _, Manager, Runtime,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::commands::ToMachine;
use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::flow::state::Input;
use crate::texts::text;
/// Polecenie z menu zasobnika [D10].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    History,
    Settings,
    Quit,
}

const OPEN: &str = "open";
const HISTORY: &str = "history";
const SETTINGS: &str = "settings";
const QUIT: &str = "quit";

/// Polecenie identyfikatora pozycji menu; `None` dla nieznanego.
pub fn tray_action(id: &str) -> Option<TrayAction> {
    match id {
        OPEN => Some(TrayAction::Open),
        HISTORY => Some(TrayAction::History),
        SETTINGS => Some(TrayAction::Settings),
        QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}

/// Autostart Windows — klucz `Run` bieżącego użytkownika [D9]. Wersję produkcyjną daje
/// wtyczka Tauri, wersję w pamięci testy.
pub trait Autostart {
    fn enable(&self) -> AppResult<()>;
    fn disable(&self) -> AppResult<()>;
    fn is_enabled(&self) -> AppResult<bool>;
}

/// Ustawia autostart zgodnie z konfiguracją.
///
/// Włączony jest zapisywany przy każdym starcie: program jest przenośny, a sprawdzenie widzi
/// tylko, czy wpis istnieje — nie, na który plik wskazuje. Wyłączony usuwa istniejący wpis.
pub fn sync_autostart(cfg: &Config, autostart: &dyn Autostart) -> AppResult<()> {
    if cfg.autostart {
        autostart.enable()
    } else if autostart.is_enabled()? {
        autostart.disable()
    } else {
        Ok(())
    }
}

/// Autostart przez wtyczkę Tauri.
pub struct PluginAutostart<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> Autostart for PluginAutostart<R> {
    fn enable(&self) -> AppResult<()> {
        self.autolaunch().enable().map_err(system_error)
    }

    fn disable(&self) -> AppResult<()> {
        self.autolaunch().disable().map_err(system_error)
    }

    fn is_enabled(&self) -> AppResult<bool> {
        self.autolaunch().is_enabled().map_err(system_error)
    }
}

impl<R: Runtime> PluginAutostart<R> {
    fn autolaunch(&self) -> tauri::State<'_, tauri_plugin_autostart::AutoLaunchManager> {
        use tauri_plugin_autostart::ManagerExt as _;
        self.0.autolaunch()
    }
}

fn system_error(error: tauri_plugin_autostart::Error) -> AppError {
    AppError::core_system_args("core.error.autostartFailed", &[&error.to_string()])
}

/// Buduje ikonę w zasobniku z menu „Otwórz”, „Historia”, „Ustawienia”, „Zakończ” [D10].
/// Kliknięcie ikony otwiera okno.
pub fn create(app: &AppHandle, tooltip: &str) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN, text("core.tray.open"), true, None::<&str>)?;
    let history = MenuItem::with_id(app, HISTORY, text("core.tray.history"), true, None::<&str>)?;
    let settings = MenuItem::with_id(
        app,
        SETTINGS,
        text("core.tray.settings"),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, QUIT, text("core.tray.quit"), true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &history, &settings, &quit])?;
    // Uchwyty zostają w stanie aplikacji, żeby zmiana języka mogła przemianować pozycje.
    app.manage(TrayMenu {
        open,
        history,
        settings,
        quit,
    });

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            if let Some(action) = tray_action(event.id().as_ref()) {
                run(app, action);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Pozycje menu zasobnika — do zmiany ich nazw przy zmianie języka.
pub struct TrayMenu {
    open: MenuItem<tauri::Wry>,
    history: MenuItem<tauri::Wry>,
    settings: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

/// Zmienia nazwy pozycji menu zasobnika na bieżący język.
pub fn set_language(app: &AppHandle) {
    use tauri::Manager as _;
    if let Some(menu) = app.try_state::<TrayMenu>() {
        let _ = menu.open.set_text(text("core.tray.open"));
        let _ = menu.history.set_text(text("core.tray.history"));
        let _ = menu.settings.set_text(text("core.tray.settings"));
        let _ = menu.quit.set_text(text("core.tray.quit"));
    }
}

/// Wykonuje polecenie z menu zasobnika.
fn run<R: Runtime>(app: &AppHandle<R>, action: TrayAction) {
    match action {
        TrayAction::Open => show_window(app),
        TrayAction::History => {
            show_window(app);
            if let Some(input) = app.try_state::<ToMachine>() {
                let _ = input.0.send(Input::OpenHistory);
            }
        }
        TrayAction::Settings => {
            // Panel ustawień otwiera interfejs po tym zdarzeniu.
            show_window(app);
            let _ = app.emit("open-settings", ());
        }
        TrayAction::Quit => app.exit(0),
    }
}

/// Sygnał bez przejmowania focusa: przycisk okna na pasku zadań miga kilka razy.
/// Schowane okno zostaje w zasobniku — gracz sam je wywoła, jeśli zechce.
pub fn signal_window(app: &AppHandle) {
    use tauri::Manager as _;
    use windows::Win32::UI::WindowsAndMessaging::{FLASHW_TRAY, FLASHWINFO, FlashWindowEx};

    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if !window.is_visible().unwrap_or(false) {
        return;
    }
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let flash = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        // Tauri daje uchwyt z tej samej biblioteki `windows`, tylko jej innej wersji; oba typy
        // to surowy wskaźnik, więc przechodzi sam uchwyt.
        hwnd: windows::Win32::Foundation::HWND(hwnd.0),
        dwFlags: FLASHW_TRAY,
        uCount: 5,
        dwTimeout: 0,
    };
    // Bezpieczne: uchwyt pochodzi od istniejącego okna, struktura ma podany rozmiar,
    // a funkcja nie czyta nic poza nią.
    unsafe {
        let _ = FlashWindowEx(&flash);
    }
}

/// Pokazuje okno: przywraca z minimalizacji i daje mu fokus [D10].
pub fn show_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    use crate::config::Config;

    /// Autostart w pamięci z licznikami wywołań.
    #[derive(Default)]
    struct FakeAutostart {
        enabled: Cell<bool>,
        enables: Cell<u32>,
        disables: Cell<u32>,
    }

    impl Autostart for FakeAutostart {
        fn enable(&self) -> AppResult<()> {
            self.enabled.set(true);
            self.enables.set(self.enables.get() + 1);
            Ok(())
        }

        fn disable(&self) -> AppResult<()> {
            self.enabled.set(false);
            self.disables.set(self.disables.get() + 1);
            Ok(())
        }

        fn is_enabled(&self) -> AppResult<bool> {
            Ok(self.enabled.get())
        }
    }

    fn config(autostart: bool) -> Config {
        Config {
            autostart,
            ..Config::default()
        }
    }

    #[test]
    fn tray_ids_map_to_actions_and_unknown_id_is_none() {
        assert_eq!(tray_action("open"), Some(TrayAction::Open));
        assert_eq!(tray_action("history"), Some(TrayAction::History));
        assert_eq!(tray_action("settings"), Some(TrayAction::Settings));
        assert_eq!(tray_action("quit"), Some(TrayAction::Quit));
        assert_eq!(tray_action("Open"), None);
        assert_eq!(tray_action(""), None);
    }

    #[test]
    fn sync_autostart_enables_when_config_says_so() {
        let autostart = FakeAutostart::default();

        sync_autostart(&config(true), &autostart).unwrap();

        assert!(autostart.enabled.get());
        assert_eq!((autostart.enables.get(), autostart.disables.get()), (1, 0));
    }

    #[test]
    fn sync_autostart_disables_when_config_says_so() {
        let autostart = FakeAutostart {
            enabled: Cell::new(true),
            ..FakeAutostart::default()
        };

        sync_autostart(&config(false), &autostart).unwrap();

        assert!(!autostart.enabled.get());
        assert_eq!((autostart.enables.get(), autostart.disables.get()), (0, 1));
    }

    #[test]
    fn sync_autostart_registers_again_when_already_on_so_a_moved_program_is_found() {
        let autostart = FakeAutostart {
            enabled: Cell::new(true),
            ..FakeAutostart::default()
        };

        sync_autostart(&config(true), &autostart).unwrap();

        assert_eq!(autostart.enables.get(), 1);
    }

    #[test]
    fn sync_autostart_leaves_an_absent_entry_alone_when_off() {
        let autostart = FakeAutostart::default();

        sync_autostart(&config(false), &autostart).unwrap();

        assert_eq!((autostart.enables.get(), autostart.disables.get()), (0, 0));
    }
}
