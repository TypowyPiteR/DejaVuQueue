//! Komendy aktualizacji i restartu programu.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter as _, Manager as _, State};

use super::ToMachine;
use crate::error::{AppError, AppResult};
use crate::events::event;
use crate::flow::state::Input;
use crate::texts::{fill, text};
use crate::update::{self, PendingUpdate, Progress, ReleaseSource, Stage, Update};

/// Sprawdza teraz, czy jest nowa wersja; wynikiem jest jej numer.
#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    source: State<'_, Arc<ReleaseSource>>,
) -> AppResult<Option<String>> {
    let _ = app.emit(
        event::UPDATE_PROGRESS,
        Progress {
            stage: Stage::Checking,
            detail: None,
        },
    );
    let found = update::check(&source, crate::VERSION).await?;
    let version = found.as_ref().map(|update| update.version.clone());
    update::remember(&app, found);
    let _ = app.emit(
        event::UPDATE_PROGRESS,
        Progress {
            stage: Stage::None,
            detail: None,
        },
    );
    Ok(version)
}

/// Wersja znaleziona przez ostatnie sprawdzenie, jeśli jest nowsza od tej; strona pyta o nią
/// po zapisaniu się na zdarzenia, bo sprawdzenie przy starcie bywa szybsze niż strona.
#[tauri::command]
pub fn pending_update(pending: State<'_, PendingUpdate>) -> Option<String> {
    pending
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|update| update.version.clone()))
}

/// Pobiera nową wersję, weryfikuje podpis, podmienia program i restartuje aplikację. Komenda
/// wraca od razu; postęp idzie zdarzeniami `update-progress` i `update-failed`.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    source: State<'_, Arc<ReleaseSource>>,
    pending: State<'_, PendingUpdate>,
) -> AppResult<()> {
    let update = pending
        .lock()?
        .take()
        .ok_or_else(|| AppError::core("core.error.checkUpdateFirst"))?;
    let source = source.inner().clone();
    tokio::spawn(async move {
        match install_checked(&app, &source, &update).await {
            Ok(()) => restart(&app),
            Err(error) => {
                // Nieudane pobranie/weryfikacja: znaleziona wersja wraca do slotu, żeby ponowne
                // „Pobierz i zainstaluj” działało bez nowego sprawdzania [recenzja pełna].
                if let Some(slot) = app.try_state::<PendingUpdate>()
                    && let Ok(mut slot) = slot.lock()
                {
                    *slot = Some(update);
                }
                let _ = app.emit(event::UPDATE_FAILED, error.to_string());
            }
        }
    });
    Ok(())
}

async fn install_checked(
    app: &AppHandle,
    source: &ReleaseSource,
    update: &Update,
) -> AppResult<()> {
    let progress = |stage: Stage, detail: Option<u32>| {
        let _ = app.emit(event::UPDATE_PROGRESS, Progress { stage, detail });
    };
    progress(Stage::Downloading, Some(0));
    let reporting = app.clone();
    let bytes = update::download(update, &move |percent| {
        let _ = reporting.emit(
            event::UPDATE_PROGRESS,
            Progress {
                stage: Stage::Downloading,
                detail: Some(percent),
            },
        );
    })
    .await?;
    progress(Stage::Installing, None);
    update::verify(&source.public_key, &bytes, &update.signature)?;
    let name = std::env::current_exe()?
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::core("core.error.unknownProgramName"))?;
    update::install(&update::extract_executable(&bytes, &name)?).map(|_| ())
}

/// Argumenty startowe programu po restarcie: te, którymi uruchomiono bieżący proces, bez
/// `--after-pid` i jego wartości — demo zostaje demem, autostart autostartem.
fn restart_args(args: impl IntoIterator<Item = String>, autostart: bool) -> Vec<String> {
    let mut kept = Vec::new();
    let mut skip_value = false;
    for argument in args {
        if skip_value {
            skip_value = false;
        } else if argument == "--after-pid" {
            skip_value = true;
        } else if !autostart && argument == "--autostart" {
            // „Restartuj” z okna: użytkownik siedzi przy oknie, więc nowy program ma je pokazać.
        } else {
            kept.push(argument);
        }
    }
    kept
}

/// Wspólny przepływ restartu programu: nowy proces z argumentami bieżącego i wyjście tego
/// procesu; błąd startu idzie do kanału podanego przez wywołującego (ekran aktualizacji albo
/// ekran „Coś poszło nie tak”).
fn replace_process(app: &AppHandle, autostart: bool, failed: &dyn Fn(String)) {
    let Ok(exe) = std::env::current_exe() else {
        return failed(text("core.error.unknownProgramFile"));
    };
    match spawn_replacement(exe, autostart) {
        Ok(_) => app.exit(0),
        Err(error) => failed(fill(
            &text("core.error.restartFailed"),
            &[&error.to_string()],
        )),
    }
}

/// Startuje nowy program i kończy ten; nowy czeka na zakończenie starego (`--after-pid`).
/// Po aktualizacji program startuje tak jak przed nią — także z `--autostart`, jeśli tak działał.
fn restart(app: &AppHandle) {
    replace_process(app, true, &|message| {
        let _ = app.emit(event::UPDATE_FAILED, message);
    });
}

/// Nowy proces tego programu: dostał argumenty startowe bieżącego i czeka na jego zamknięcie.
fn spawn_replacement(exe: PathBuf, autostart: bool) -> std::io::Result<std::process::Child> {
    let mut command = std::process::Command::new(exe);
    command.args(restart_args(std::env::args().skip(1), autostart));
    command
        .arg("--after-pid")
        .arg(std::process::id().to_string());
    command.spawn()
}

/// „Restartuj” z paska okna [zgłoszenie 9, pkt 1]: restart całego programu. Nieudany start
/// zgłasza ekran „Coś poszło nie tak” z przyczyną. W budowaniu deweloperskim zakończenie procesu
/// kończyłoby sesję deweloperską (`tauri dev` gasi wtedy serwer, z którego ładuje się interfejs),
/// więc tam przeładowywany jest sam interfejs.
#[tauri::command]
pub fn restart_app(app: AppHandle, to_machine: State<'_, ToMachine>) {
    // Stała, nie `cfg`: obie gałęzie mają być zawsze kompilowane i sprawdzane.
    const DEV_BUILD: bool = cfg!(dev);
    if DEV_BUILD {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.eval("window.location.reload()");
        }
        return;
    }
    // Bez `--autostart`: ktoś kliknął „Restartuj” w oknie i chce je zobaczyć po restarcie.
    replace_process(&app, false, &|message| {
        let _ = to_machine.0.send(Input::Problem(message));
    });
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn a_restart_hands_the_new_program_the_arguments_this_one_was_started_with() {
        // Demo ma zostać demem; `--after-pid` z wartością odpada.
        let args = || {
            [
                "--demo",
                "--after-pid",
                "4242",
                "--demo-debug-port=9222",
                "--autostart",
            ]
            .map(String::from)
        };

        // Po aktualizacji program startuje tak jak przed nią: autostart zostaje.
        assert_eq!(
            restart_args(args(), true),
            ["--demo", "--demo-debug-port=9222", "--autostart"]
        );
        // „Restartuj” z okna: użytkownik siedzi przy oknie, więc nowy program ma je pokazać —
        // `--autostart` odpada, bo inaczej okno zniknęłoby do zasobnika zaraz po restarcie
        // (uwaga recenzenta).
        assert_eq!(
            restart_args(args(), false),
            ["--demo", "--demo-debug-port=9222"]
        );
        // `--after-pid` na końcu bez wartości też nic nie psuje.
        assert_eq!(
            restart_args(["--demo".into(), "--after-pid".into()], true),
            ["--demo"]
        );
    }
}
