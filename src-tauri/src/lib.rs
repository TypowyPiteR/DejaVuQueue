//! Déjà Queue — rdzeń aplikacji i jej start.

pub mod commands;
pub mod config;
pub mod db;
pub mod error;
pub mod events;
pub mod flow;
pub mod lcu;
pub mod matches;
pub mod model;

use std::sync::Arc;

use tauri::{Listener, Manager};

use commands::{Latest, ToMachine};
use config::Config;
use events::AppEmitter;
use flow::supervisor::Supervisor;
use lcu::finder::find_client;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();

            let data_dir = config::data_dir()?;
            // Ekran pierwszego uruchomienia powstaje w zadaniu 17; do tego czasu
            // aplikacja zachowuje się, jakby konfiguracja była już dokonana.
            let setup_done = true;
            let _ = Config::load(&data_dir)?.setup_done;
            let db = Arc::new(db::open(&data_dir)?);
            let latest = Arc::new(Latest::default());
            app.manage(latest.clone());
            app.manage(db.clone());

            let emitter = Arc::new(AppEmitter {
                app: handle.clone(),
                latest,
            });
            let supervisor = Supervisor::new(db, emitter).with_setup_done(setup_done);
            app.manage(ToMachine(supervisor.input()));

            // Okno pokazuje się samo przy meczu, który będzie zapisany [D10] [D21].
            let show = handle.clone();
            handle.listen("show-window", move |_| {
                if let Some(window) = show.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            });

            tauri::async_runtime::spawn(async move {
                supervisor.run(Arc::new(find_client)).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::get_now,
            commands::hide_window,
            commands::quit,
            commands::open_history,
            commands::close_history,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
