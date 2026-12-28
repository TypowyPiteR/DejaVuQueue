//! Déjà Queue — rdzeń aplikacji i jej start.

/// Wersja programu (z `Cargo.toml`, ta sama co w `tauri.conf.json`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod backup;
pub mod commands;
pub mod config;
pub mod db;
pub mod demo;
pub mod error;
pub mod events;
pub mod flow;
pub mod journal;
pub mod lcu;
pub mod matches;
pub mod model;
pub mod queues;
pub mod runes;
pub mod sync;
pub mod texts;
pub mod tray;
pub mod update;
pub mod window_size;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{Listener, Manager};

use commands::{Latest, ToMachine};
use demo::{Demo, DemoSource};
use events::AppEmitter;
use flow::source::{LiveSource, Source};
use flow::supervisor::Supervisor;
use lcu::finder::{Credentials, find_client};

/// Port debugowania przeglądarki okna z argumentu `--demo-debug-port=<liczba>` (1024–65535).
/// Działa tylko w trybie demo: tam są same dane przykładowe, więc sterowanie oknem nic nie
/// ujawnia; poza demo argument jest ignorowany.
fn debug_port(demo: bool, args: impl IntoIterator<Item = String>) -> Option<u16> {
    if !demo {
        return None;
    }
    args.into_iter()
        .find_map(|argument| argument.strip_prefix("--demo-debug-port=")?.parse().ok())
        .filter(|port: &u16| *port >= 1024)
}

/// Demo sterowane skryptem, które nie może przejąć aktywności od tego, co użytkownik ma na ekranie
/// (np. trwającej gry): argument `--demo-unattended`. Okno dema pokazuje się wtedy poza ekranem i
/// nigdy nie dostaje fokusu. Jak port debugowania działa tylko w trybie demo.
fn unattended(demo: bool, args: impl IntoIterator<Item = String>) -> bool {
    demo && args
        .into_iter()
        .any(|argument| argument == "--demo-unattended")
}

/// Scena trybu demo z argumentu `--demo-scene=<nazwa>`: stan źródła demo ustawiany tuż po
/// starcie dema i trzymany zamiast zwykłego cyklu. Jak port debugowania działa tylko w trybie
/// demo; pusta nazwa nie liczy się jako scena, a nieznana — to dopiero sprawa polecenia sceny
/// (przy starcie trafia do dziennika i cykl biegnie dalej).
fn demo_scene_arg(demo: bool, args: impl IntoIterator<Item = String>) -> Option<String> {
    if !demo {
        return None;
    }
    args.into_iter()
        .find_map(|argument| argument.strip_prefix("--demo-scene=").map(str::to_string))
        .filter(|name| !name.is_empty())
}

/// Flaga przeglądarki wyłączająca uznanawanie zasłoniętych okien za niewidoczne.
const OCCLUSION_FEATURE: &str = "CalculateNativeWinOcclusion";

/// Demo sterowane skryptem przez port debugowania: oknem rządzi wtedy skrypt (zrzuty wydania,
/// pomiary), więc program nie zmienia mu rozmiaru ani skali.
pub fn window_steered_by_script(demo: bool, args: impl IntoIterator<Item = String>) -> bool {
    debug_port(demo, args).is_some()
}

/// Argumenty przeglądarki okna dema bez aktywności: okno stoi poza ekranem, a mimo to ma rysować —
/// bez wyłączenia tej funkcji przeglądarka uzna je za zasłonięte i przestanie. Funkcja jest dopisywana
/// do istniejącej listy `--disable-features`, bo przy dwóch takich listach zostaje tylko ostatnia.
fn unattended_browser_args(base: &str) -> String {
    let flag = format!("--disable-features={OCCLUSION_FEATURE}");
    if base.contains(OCCLUSION_FEATURE) {
        return base.to_string();
    }
    let Some((before, rest)) = base.split_once("--disable-features=") else {
        return if base.trim().is_empty() {
            flag
        } else {
            format!("{base} {flag}")
        };
    };
    let list = rest.split_whitespace().next().unwrap_or("");
    let tail = &rest[list.len()..];
    format!("{before}--disable-features={list},{OCCLUSION_FEATURE}{tail}")
}

/// Gdzie ma stanąć okno dema bez aktywności [zgłoszenie 12]: na lewo od monitora położonego
/// najbardziej po lewo (na jego poziomie) — na żadnym monitorze nie będzie go widać. `monitors`
/// to położenia lewych górnych narożników monitorów; gdy lista jest pusta — na lewo od
/// podstawowego.
fn unattended_position(width: i32, monitors: &[(i32, i32)]) -> (i32, i32) {
    match monitors.iter().copied().min_by_key(|(x, _)| *x) {
        Some((x, y)) => (x - width - 64, y),
        None => (-width - 64, 0),
    }
}

/// Styl okna powiększony o `WS_EX_NOACTIVATE`: system sam nie uaktywnia takiego okna — drugi
/// zabezpieczenie obok `set_focusable(false)`.
fn no_activate_style(
    style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
) -> windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE {
    use windows::Win32::UI::WindowsAndMessaging::WS_EX_NOACTIVATE;

    style | WS_EX_NOACTIVATE
}

/// Okno dema, które nie może przejąć aktywności [zgłoszenie 12]: nie da się go uaktywnić, a stoi
/// poza ekranem — na lewo od wszystkich monitorów — więc niczego nie zasłania.
fn show_unattended(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongW, SetWindowLongW, WINDOW_EX_STYLE,
    };

    window.set_focusable(false)?;
    if let Ok(hwnd) = window.hwnd() {
        let hwnd = windows::Win32::Foundation::HWND(hwnd.0);
        // Bezpieczne: uchwyt istniejącego okna; obie funkcje tylko czytają i zmieniają jego styl.
        unsafe {
            let style = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
            SetWindowLongW(hwnd, GWL_EXSTYLE, no_activate_style(style).0 as i32);
        }
    }
    let width = window.outer_size()?.width as i32;
    let monitors: Vec<(i32, i32)> = window
        .available_monitors()?
        .iter()
        .map(|monitor| {
            let position = monitor.position();
            (position.x, position.y)
        })
        .collect();
    let (x, y) = unattended_position(width, &monitors);
    window.set_position(tauri::PhysicalPosition::new(x, y))?;
    window.show()
}

/// Komunikat o błędzie startu programu. W release nie ma konsoli (`windows_subsystem`), więc bez
/// okna użytkownik nie wiedziałby, dlaczego program zniknął [recenzja pełna].
fn show_startup_error(message: &str) {
    let text = crate::texts::fill(&crate::texts::text("core.startupError"), &[message]);
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::HSTRING;
        let text = HSTRING::from(text);
        let caption = HSTRING::from("Déjà Queue");
        // SAFETY: zwykłe wywołanie Win32 z poprawnymi, żywymi napisami szerokimi.
        unsafe {
            MessageBoxW(None, &text, &caption, MB_OK | MB_ICONERROR);
        }
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Po aktualizacji: najpierw czekamy, aż stary program się zakończy (trzyma on swój plik
    // `.old`), dopiero potem sprzątamy ślady podmiany.
    if let Some(pid) = update::after_pid(&std::env::args().collect::<Vec<_>>()) {
        update::wait_for_exit(pid);
    }
    update::remove_leftovers();

    // Tryb demo ma własny katalog danych, czyszczony przy każdym starcie.
    let demo = demo::enabled();
    let unattended = unattended(demo, std::env::args());
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());
    // Drugi egzemplarz aplikacji skupia istniejące okno, a autostart pilnuje wpisu w rejestrze [D9].
    // Tryb demo może działać obok prawdziwej aplikacji i nie dotyka autostartu użytkownika.
    if !demo {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                tray::show_window(app);
            }))
            .plugin(tauri_plugin_autostart::init(
                tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                Some(vec!["--autostart"]),
            ));
    }
    builder
        .setup(move |app| {
            // Błąd startu (zły config, baza, brak monitora) w release z `panic=abort` i bez
            // konsoli kończył program po cichu — najpierw pokazujemy komunikat [recenzja pełna].
            let result: Result<(), Box<dyn std::error::Error>> = (|| {
                let handle = app.handle().clone();

                let exe_dir = std::env::current_exe()?
                    .parent()
                    .ok_or("program nie ma katalogu")?
                    .to_path_buf();

                // Okno z konfiguracji (ma `create: false`) tworzy tu ta sama para wywołań, której Tauri
                // używa dla okien tworzonych automatycznie — tylko tutaj, bo w trybie demo dostaje ono
                // port debugowania do sterowania oknem przy zrzutach wydania.
                let window = app
                    .config()
                    .app
                    .windows
                    .iter()
                    .find(|window| window.label == "main" && !window.create)
                    .ok_or("brak okna „main” z create: false w konfiguracji")?;
                let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), window)?;
                let configured = window.additional_browser_args.clone().unwrap_or_default();
                let mut args = configured.clone();
                if let Some(port) = debug_port(demo, std::env::args()) {
                    // Własny profil przeglądarki: z portem demo ma inne argumenty niż prawdziwa
                    // aplikacja, a WebView2 odmawia współdzielenia profilu przy różnych argumentach
                    // — druga z nich nie wstałby, gdyby pierwsza już działała.
                    builder = builder.data_directory(demo::data_dir(&exe_dir).join("webview"));
                    args = format!("{args} --remote-debugging-port={port}");
                }
                // Demo bez aktywności rysuje poza ekranem — także bez portu debugowania.
                if unattended {
                    args = unattended_browser_args(&args);
                }
                if args != configured {
                    builder = builder.additional_browser_args(&args);
                }
                let main = builder.build()?;

                let data_dir = if demo {
                    demo::data_dir(&exe_dir)
                } else {
                    config::data_dir()?
                };
                if demo {
                    demo::reset(&data_dir)?;
                }
                // Dziennik zdarzeń [zgłoszenie 9, pkt 13]: fazy, odczyty i błędy bez nazw graczy
                // i bez poświadczeń — żeby zgłoszenie dało się odtworzyć po fakcie.
                journal::start(&data_dir);
                journal::log("app", format!("demo={demo} unattended={unattended}"));

                // Konfiguracja: czy pierwsze uruchomienie zostało już dokończone (ekran z zadania 17).
                let cfg = config::Config::load(&data_dir)?;
                // Rozmiar okna [zgłoszenie 15, pkt 2]: stały rozmiar jak w kliencie League, z
                // przeskalowanym interfejsem — od razu przy starcie, także w demie (także sterowanym
                // skryptem: użytkownik 2026-12-26 wychwycił, że sztywny rozmiar pojawiał się dopiero
                // po zmianie ustawień; skrypt i tak może potem ruszyć oknem programowo).
                let monitor = main.current_monitor()?.map(|monitor| *monitor.size());
                window_size::apply(&main, window_size::from_config(&cfg, monitor))
                    .map_err(|error| error.to_string())?;
                // Język tekstów rdzenia (zasobnik, okna, komunikaty) — przed pierwszym z nich.
                texts::set_lang(cfg.lang());
                // Ustawienie pokazywania okna po wykryciu gry: wspólne dla ustawień i automatu stanów.
                let wake = Arc::new(AtomicBool::new(cfg.wake_on_game));
                app.manage(commands::WakeOnGame(wake.clone()));
                app.manage(commands::ImportState::default());
                let db = Arc::new(db::open(&data_dir)?);
                let latest = Arc::new(Latest::default());
                app.manage(latest.clone());
                app.manage(db.clone());
                let emitter = Arc::new(AppEmitter {
                    app: handle.clone(),
                    latest,
                });

                // Aktualizacje [D7]: źródło wydań z konfiguracji, a w trybie prawdziwym — sprawdzanie
                // przy starcie i co 6 godzin.
                let releases = Arc::new(update_source(&handle)?);
                app.manage(releases.clone());
                app.manage(update::PendingUpdate::default());
                if !demo {
                    tauri::async_runtime::spawn(update::run_checks(handle.clone(), releases));
                }

                let input = if demo {
                    demo::seed_history(&db, 7)?;
                    let scenario = Demo::launch();
                    let running = scenario.running_flag();
                    let input = start::<DemoSource>(
                        db,
                        emitter,
                        Arc::new(move || {
                            running.load(Ordering::Relaxed).then(|| Credentials {
                                port: 0,
                                token: "demo".into(),
                            })
                        }),
                        true,
                        true,
                        wake.clone(),
                    );
                    // Scenariusz startuje po supervisorze: zgłasza mu błąd zapisu przez jego wejście.
                    let player = scenario.clone();
                    let script_input = input.0.clone();
                    tauri::async_runtime::spawn(async move {
                        demo::play(player, Duration::from_secs(1), 0, 7, Some(script_input)).await;
                    });
                    // Scena startowa `--demo-scene=<nazwa>`: cykl od razu ustępuje scenie, a
                    // nieznana nazwa to tylko wpis w dzienniku — start biegnie dalej ze zwykłym
                    // cyklem.
                    if let Some(name) = demo_scene_arg(demo, std::env::args()) {
                        let scene_input = input.0.clone();
                        tauri::async_runtime::spawn(async move {
                            match demo::run_scene(&name, Some(&scene_input)).await {
                                Ok(()) => journal::log("demo", format!("scene={name}")),
                                Err(error) => journal::log(
                                    "demo",
                                    format!("scene={name} kind={}", error.kind()),
                                ),
                            }
                        });
                    }
                    input
                } else {
                    start::<LiveSource>(
                        db,
                        emitter,
                        Arc::new(find_client),
                        false,
                        cfg.setup_done,
                        wake,
                    )
                };
                app.manage(input);

                // Ikona w zasobniku [D10] — bez niej schowane okno nie miałoby jak wrócić. Demo bez
                // aktywności zasobnika nie dostaje: jego „Pokaż” dałoby oknu fokus.
                if !unattended {
                    tray::create(
                        &handle,
                        if demo {
                            "Déjà Queue — demo"
                        } else {
                            "Déjà Queue"
                        },
                    )?;
                }
                if !demo {
                    let autostart = tray::PluginAutostart(handle.clone());
                    if let Err(error) = tray::sync_autostart(&cfg, &autostart) {
                        eprintln!("Autostart: {error}");
                        journal::log("autostart", format!("failed kind={}", error.kind()));
                    }
                }

                // Okno pokazuje się samo tylko przy włączonej opcji „Pokaż okno aplikacji po wykryciu gry”;
                // w przeciwnym razie mecz tylko mignie przyciskiem okna na pasku zadań [D10] [D21].
                let show = handle.clone();
                handle.listen("show-window", move |_| tray::show_window(&show));
                let signal = handle.clone();
                handle.listen("game-found", move |_| tray::signal_window(&signal));

                // Uruchomiona przy logowaniu Windows aplikacja czeka w zasobniku (poza pierwszym
                // uruchomieniem, które trzeba dokończyć); w pozostałych przypadkach okno widać od razu.
                let at_login = std::env::args().any(|argument| argument == "--autostart");
                if unattended {
                    // Demo sterowane skryptem, gdy użytkownik gra [zgłoszenie 12]: okno poza ekranem i
                    // bez aktywności — nic nie może zgubić gry z pierwszego planu.
                    show_unattended(&main)?;
                } else if !(at_login && cfg.setup_done) {
                    tray::show_window(&handle);
                }
                Ok(())
            })();
            if let Err(error) = result {
                show_startup_error(&error.to_string());
                return Err(error);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Krzyżyk i Alt+F4 chowają okno do zasobnika [D8]; aplikacja działa dalej,
            // a kończy ją „Zakończ” z menu zasobnika.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::get_now,
            commands::get_postgame,
            commands::get_lobby,
            commands::hide_window,
            commands::quit,
            commands::restart_app,
            commands::open_history,
            commands::close_history,
            commands::postgame_activity,
            commands::postgame_editing,
            commands::save_note,
            commands::delete_note,
            commands::asset_url,
            commands::item_meta,
            commands::champion_names,
            commands::search_players,
            commands::player_page,
            commands::match_player_detail,
            commands::spell_names,
            commands::perk_names,
            commands::get_settings,
            commands::set_settings,
            commands::choose_data_dir,
            commands::move_data_dir,
            commands::open_data_dir,
            commands::complete_setup,
            commands::delete_all_data,
            commands::export_zip,
            commands::import_zip,
            commands::demo_scene,
            commands::check_update,
            commands::pending_update,
            commands::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_, event| {
            // Przed wyjściem [zgłoszenie 12, pkt 1]: wpisy dziennika czekają w kolejce osobnego
            // wątku, który ginie razem z procesem — trzeba je odczekać, z limitem czasu. Każde
            // wyjście programu („Zakończ”, „Restartuj”, aktualizacja) przechodzi przez te zdarzenia.
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                journal::drain(Duration::from_secs(2));
            }
        });
}

/// Skąd brać wydania: sekcja `plugins.updater` konfiguracji. Zmienna środowiskowa
/// `DEJAVU_QUEUE_UPDATE_MANIFEST` podmienia adres manifestu — do sprawdzania aktualizacji
/// na własnym serwerze.
fn update_source(app: &tauri::AppHandle) -> crate::error::AppResult<update::ReleaseSource> {
    let mut source = update::source_from_plugins(&app.config().plugins.0)?;
    if let Ok(url) = std::env::var("DEJAVU_QUEUE_UPDATE_MANIFEST")
        && !url.trim().is_empty()
    {
        source.manifest_url = url;
    }
    Ok(source)
}

/// Uruchamia supervisor nad danym źródłem danych i zwraca kanał wejść automatu.
fn start<S: Source>(
    db: Arc<db::Db>,
    emitter: Arc<AppEmitter>,
    creds_source: Arc<dyn Fn() -> Option<Credentials> + Send + Sync>,
    demo: bool,
    setup_done: bool,
    wake_on_game: Arc<AtomicBool>,
) -> ToMachine {
    let supervisor = Supervisor::<S>::with_source(db, emitter)
        .with_setup_done(setup_done)
        .with_wake_on_game(wake_on_game)
        .in_demo(demo);
    let input = ToMachine(supervisor.input());
    tauri::async_runtime::spawn(async move {
        supervisor.run(creds_source).await;
    });
    input
}

#[cfg(test)]
mod tests {
    use super::{
        debug_port, demo_scene_arg, no_activate_style, unattended, unattended_browser_args,
        unattended_position,
    };

    fn args(values: &[&str]) -> Vec<String> {
        std::iter::once("dejavu-queue.exe".to_string())
            .chain(values.iter().map(|value| value.to_string()))
            .collect()
    }

    #[test]
    fn debug_port_comes_only_from_a_sound_demo_argument() {
        let argument = args(&["--demo", "--demo-debug-port=9333"]);
        assert_eq!(debug_port(true, argument.clone()), Some(9333));
        // Poza trybem demo argument nic nie robi — port zostaje zamknięty.
        assert_eq!(debug_port(false, argument), None);
        assert_eq!(debug_port(true, args(&["--demo"])), None);
        assert_eq!(debug_port(false, args(&["--demo"])), None);
        assert_eq!(debug_port(true, args(&["--demo-debug-port=80"])), None);
        assert_eq!(debug_port(true, args(&["--demo-debug-port=abc"])), None);
        assert_eq!(debug_port(true, args(&["--demo-debug-port=70000"])), None);
        // Granice zakresu: 1024 i 65535 są w porządku, 1023 już nie.
        assert_eq!(
            debug_port(true, args(&["--demo-debug-port=1024"])),
            Some(1024)
        );
        assert_eq!(
            debug_port(true, args(&["--demo-debug-port=65535"])),
            Some(65535)
        );
        assert_eq!(debug_port(true, args(&["--demo-debug-port=1023"])), None);
    }

    #[test]
    fn unattended_comes_only_from_a_demo_that_asked_for_it() {
        assert!(unattended(true, args(&["--demo", "--demo-unattended"])));
        assert!(!unattended(true, args(&["--demo"])));
        // Poza trybem demo argument nic nie robi.
        assert!(!unattended(false, args(&["--demo", "--demo-unattended"])));
    }

    #[test]
    fn demo_scene_arg_comes_only_from_a_sound_demo_argument() {
        let argument = args(&["--demo", "--demo-scene=game5"]);
        assert_eq!(
            demo_scene_arg(true, argument.clone()),
            Some("game5".to_string())
        );
        // Poza trybem demo argument nic nie robi.
        assert_eq!(demo_scene_arg(false, argument), None);
        assert_eq!(demo_scene_arg(true, args(&["--demo"])), None);
        // Pusta nazwa nie liczy się jako scena.
        assert_eq!(
            demo_scene_arg(true, args(&["--demo", "--demo-scene="])),
            None
        );
        // Pierwsza podana nazwa wygrywa.
        assert_eq!(
            demo_scene_arg(
                true,
                args(&["--demo", "--demo-scene=off", "--demo-scene=game5"])
            ),
            Some("off".to_string())
        );
        // Podobny argument z innym prefiksem nic nie robi.
        assert_eq!(
            demo_scene_arg(true, args(&["--demo", "--demo-scenes=game5"])),
            None
        );
    }

    #[test]
    fn the_unattended_window_stands_left_of_the_leftmost_monitor() {
        // Dwa monitory, drugi na lewo od podstawowego: okno ma być na lewo od niego, nie na nim.
        assert_eq!(
            unattended_position(1400, &[(0, 0), (-1920, 120)]),
            (-3384, 120)
        );
        assert_eq!(unattended_position(1400, &[(0, 0)]), (-1464, 0));
        // Lista monitorów nieznana: jak dotąd, na lewo od podstawowego.
        assert_eq!(unattended_position(1400, &[]), (-1464, 0));
    }

    #[test]
    fn the_unattended_window_gets_the_style_windows_do_not_activate() {
        use windows::Win32::UI::WindowsAndMessaging::{WS_EX_APPWINDOW, WS_EX_NOACTIVATE};

        let style = no_activate_style(WS_EX_APPWINDOW);
        assert!(style.contains(WS_EX_NOACTIVATE));
        assert!(style.contains(WS_EX_APPWINDOW));
        // Drugi raz nic nie zmienia.
        assert_eq!(no_activate_style(style), style);
    }

    #[test]
    fn unattended_browser_args_add_the_occlusion_feature_once() {
        let base = "--disable-features=msWebOOUI,msSmartScreenProtection --disable-gpu";
        assert_eq!(
            unattended_browser_args(base),
            "--disable-features=msWebOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-gpu"
        );
        assert_eq!(
            unattended_browser_args("--disable-gpu"),
            "--disable-gpu --disable-features=CalculateNativeWinOcclusion"
        );
        assert_eq!(
            unattended_browser_args(""),
            "--disable-features=CalculateNativeWinOcclusion"
        );
        // Już dopisane — bez zmian.
        let done = "--disable-features=msWebOOUI,CalculateNativeWinOcclusion";
        assert_eq!(unattended_browser_args(done), done);
    }
}
