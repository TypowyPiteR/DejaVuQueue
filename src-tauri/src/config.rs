//! Konfiguracja aplikacji i lokalizacja katalogu z danymi.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::texts::{Lang, system_lang};

const CONFIG_FILE: &str = "config.json";
const REG_PATH: &str = r"Software\DejaVuQueue";
const REG_VALUE: &str = "DataDir";

/// Dostęp do wartości rejestru; implementacja w pamięci służy testom.
trait RegKey {
    fn get(&self, value: &str) -> Option<String>;
    fn set(&self, value: &str, data: &str) -> io::Result<()>;
}

/// Katalog z danymi wybrany przez użytkownika, a przy braku wyboru — `dane` obok programu.
pub fn data_dir() -> AppResult<PathBuf> {
    let root = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    match root.open_subkey(REG_PATH) {
        Ok(key) => data_dir_from(&WinReg(key)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => default_data_dir(),
        Err(e) => Err(e.into()),
    }
}

/// Zapamiętuje katalog z danymi w `HKCU\Software\DejaVuQueue`.
pub fn set_data_dir(path: &Path) -> AppResult<()> {
    let (key, _) =
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(REG_PATH)?;
    set_data_dir_in(&WinReg(key), path)
}

fn data_dir_from<K: RegKey>(reg: &K) -> AppResult<PathBuf> {
    match reg.get(REG_VALUE) {
        // Tylko pełna ścieżka: względna oznaczałaby inny folder w zależności od katalogu roboczego.
        Some(dir) if !dir.trim().is_empty() && Path::new(dir.as_str()).is_absolute() => {
            Ok(PathBuf::from(dir))
        }
        _ => default_data_dir(),
    }
}

fn set_data_dir_in<K: RegKey>(reg: &K, path: &Path) -> AppResult<()> {
    reg.set(REG_VALUE, &path.to_string_lossy())?;
    Ok(())
}

fn default_data_dir() -> AppResult<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.parent().unwrap_or(Path::new(".")).join("dane"))
}

/// Katalog danych tej sesji: w trybie demo zawsze `dane-demo` obok programu, poza nim —
/// katalog z rejestru, a przy braku wyboru ten obok programu.
pub fn active_data_dir() -> AppResult<PathBuf> {
    if crate::demo::enabled() {
        let exe = std::env::current_exe()?;
        return Ok(crate::demo::data_dir(
            exe.parent().unwrap_or(Path::new(".")),
        ));
    }
    data_dir()
}

/// Odmawia ścieżki względnej: oznaczałaby inny folder w zależności od katalogu roboczego procesu.
pub fn require_absolute(path: &Path) -> AppResult<()> {
    if path.is_absolute() {
        Ok(())
    } else {
        Err(AppError::core_invalid("core.error.dataDirAbsolute"))
    }
}

/// Katalog z ikonami w katalogu danych.
const ICONS_DIR: &str = "ikony";

/// Kopiuje dane aplikacji z `from` do `to`: bazę, konfigurację i katalog ikon (folder docelowy
/// powstaje, jeśli trzeba). Przy błędzie usuwa to, co zdążyła skopiować, i zostawia źródło
/// nietknięte. Odmawia, gdy cel jest plikiem albo zawiera już bazę aplikacji — istniejących danych
/// nie nadpisujemy.
pub fn move_data_dir(from: &Path, to: &Path) -> AppResult<()> {
    require_absolute(to)?;
    if to.is_file() {
        return Err(AppError::core_invalid("core.error.dataDirIsFile"));
    }
    let database = Path::new(crate::db::DB_FILE);
    if to.join(database).exists() {
        return Err(AppError::core_invalid("core.error.dataDirHasDatabase"));
    }
    let created = !to.exists();
    std::fs::create_dir_all(to)?;
    let mut copied: Vec<PathBuf> = Vec::new();
    for name in [database, Path::new(CONFIG_FILE), Path::new(ICONS_DIR)] {
        let source = from.join(name);
        if !source.exists() {
            continue;
        }
        let target = to.join(name);
        if let Err(error) = copy_item(&source, &target) {
            for path in &copied {
                let _ = remove(path);
            }
            if created {
                let _ = std::fs::remove_dir(to);
            }
            return Err(error);
        }
        copied.push(target);
    }
    Ok(())
}

/// Usuwa plik albo katalog z zawartością.
pub fn remove(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else if path.exists() {
        std::fs::remove_file(path)
    } else {
        Ok(())
    }
}

fn copy_item(from: &Path, to: &Path) -> AppResult<()> {
    if from.is_dir() {
        std::fs::create_dir(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_item(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ()).map_err(Into::into)
    }
}

struct WinReg(winreg::RegKey);

impl RegKey for WinReg {
    fn get(&self, value: &str) -> Option<String> {
        self.0.get_value(value).ok()
    }

    fn set(&self, value: &str, data: &str) -> io::Result<()> {
        self.0.set_value(value, &data)
    }
}

/// Ustawienia aplikacji zapisywane w katalogu z danymi jako `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub autostart: bool,
    pub check_updates: bool,
    pub setup_done: bool,
    /// Język interfejsu wybrany w ustawieniach; `None` — język systemu Windows.
    #[serde(deserialize_with = "optional_lang")]
    pub language: Option<Lang>,
    /// „Pokaż okno aplikacji po wykryciu gry”: okno samo się pokazuje i dostaje fokus.
    pub wake_on_game: bool,
    /// Rozmiar okna wybrany w ustawieniach — nazwa jednego z trzech stałych rozmiarów
    /// (`2560x1440`); `None` — największy mieszczący się na monitorze.
    pub window_size: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            autostart: true,
            check_updates: true,
            setup_done: false,
            language: None,
            wake_on_game: false,
            window_size: None,
        }
    }
}

impl Config {
    /// Język interfejsu: wybrany w ustawieniach, a przy braku wyboru — język systemu Windows.
    pub fn lang(&self) -> Lang {
        self.language.unwrap_or_else(system_lang)
    }

    /// Brak pliku oznacza ustawienia domyślne; brakujące pola też. Uszkodzony plik (np. po
    /// przerwaniu zapisu) nie może zatrzymać programu: dostaje nazwę `.broken`, a program
    /// startuje z ustawieniami domyślnymi.
    pub fn load(data_dir: &Path) -> AppResult<Self> {
        let path = data_dir.join(CONFIG_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        match serde_json::from_str(&text) {
            Ok(config) => Ok(config),
            Err(error) => {
                let broken = data_dir.join(format!("{CONFIG_FILE}.broken"));
                let _ = std::fs::rename(&path, &broken);
                eprintln!("Konfiguracja: {error}; plik zachowany jako {CONFIG_FILE}.broken");
                Ok(Self::default())
            }
        }
    }

    /// Zapis przez plik tymczasowy w tym samym katalogu: przerwany zapis nie zostawia
    /// uciętego pliku konfiguracji.
    pub fn save(&self, data_dir: &Path) -> AppResult<()> {
        std::fs::create_dir_all(data_dir)?;
        let text = serde_json::to_string_pretty(self)?;
        let temporary = data_dir.join(format!("{CONFIG_FILE}.tmp"));
        std::fs::write(&temporary, &text)?;
        std::fs::rename(&temporary, data_dir.join(CONFIG_FILE))?;
        Ok(())
    }
}

/// Język z pliku konfiguracji: „pl” albo „en”; nieznana wartość znaczy wybór automatyczny,
/// żeby ręcznie zmieniony plik nie uniemożliwił uruchomienia.
fn optional_lang<'de, D>(deserializer: D) -> Result<Option<Lang>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value: Option<String> = Option::deserialize(deserializer)?;
    Ok(value.and_then(|value| match value.as_str() {
        "pl" => Some(Lang::Pl),
        "en" => Some(Lang::En),
        _ => None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts::{Lang, system_lang};
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// Rejestr w pamięci: to samo, co prawdziwy klucz `HKCU\Software\DejaVuQueue`.
    #[derive(Default)]
    struct MemReg(RefCell<HashMap<String, String>>);

    impl RegKey for MemReg {
        fn get(&self, value: &str) -> Option<String> {
            self.0.borrow().get(value).cloned()
        }

        fn set(&self, value: &str, data: &str) -> std::io::Result<()> {
            self.0.borrow_mut().insert(value.into(), data.into());
            Ok(())
        }
    }

    #[test]
    fn default_data_dir_without_registry_is_exe_dir_dane() {
        let expected = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join("dane");

        assert_eq!(data_dir_from(&MemReg::default()).unwrap(), expected);

        let blank = MemReg(RefCell::new(HashMap::from([(
            "DataDir".to_string(),
            "   ".to_string(),
        )])));
        assert_eq!(data_dir_from(&blank).unwrap(), expected);
    }

    #[test]
    fn waking_the_window_is_off_by_default_and_survives_saving() {
        assert!(!Config::default().wake_on_game);
        let saved = serde_json::to_string(&Config {
            wake_on_game: true,
            ..Config::default()
        })
        .unwrap();
        assert!(saved.contains("\"wakeOnGame\":true"), "{saved}");
        let loaded: Config = serde_json::from_str(&saved).unwrap();
        assert!(loaded.wake_on_game);
        let old: Config = serde_json::from_str("{}").unwrap();
        assert!(!old.wake_on_game);
    }

    #[test]
    fn set_then_get_data_dir_roundtrips() {
        let reg = MemReg::default();

        set_data_dir_in(&reg, Path::new(r"D:\Dane DejaVuQueue")).unwrap();

        assert_eq!(
            data_dir_from(&reg).unwrap(),
            PathBuf::from(r"D:\Dane DejaVuQueue")
        );
    }

    #[test]
    fn data_dir_ignores_a_value_that_is_not_a_full_path() {
        // Wpis względny oznaczałby inny folder w zależności od katalogu roboczego procesu.
        let relative = MemReg(RefCell::new(HashMap::from([(
            REG_VALUE.to_string(),
            "C:dane".to_string(),
        )])));

        assert_eq!(
            data_dir_from(&relative).unwrap(),
            default_data_dir().unwrap()
        );
    }

    #[test]
    fn move_refuses_a_relative_target() {
        let source = data_folder();

        assert!(move_data_dir(source.path(), Path::new("dane-test")).is_err());
        assert!(source.path().join("dejavu-queue.sqlite").exists());
    }

    #[test]
    fn a_damaged_config_does_not_stop_the_start() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join(CONFIG_FILE), "{\"autostart\": tru").unwrap();

        let loaded = Config::load(dir.path()).unwrap();

        assert_eq!(loaded, Config::default());
        assert!(dir.path().join(format!("{CONFIG_FILE}.broken")).exists());
        assert!(!dir.path().join(CONFIG_FILE).exists());
    }

    #[test]
    fn config_roundtrip() {
        let dir = tempfile::TempDir::new().unwrap();
        assert_eq!(
            Config::default(),
            Config {
                autostart: true,
                check_updates: true,
                setup_done: false,
                language: None,
                wake_on_game: false,
                window_size: None,
            }
        );

        let changed = Config {
            autostart: false,
            check_updates: true,
            setup_done: true,
            language: Some(Lang::En),
            wake_on_game: true,
            window_size: Some("1344x840".to_string()),
        };
        changed.save(dir.path()).unwrap();

        assert_eq!(Config::load(dir.path()).unwrap(), changed);
    }

    #[test]
    fn unknown_language_in_config_falls_back_to_automatic() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("config.json"), r#"{"language":"xx"}"#).unwrap();

        assert_eq!(Config::load(dir.path()).unwrap().language, None);
        assert_eq!(Config::default().lang(), system_lang());
    }

    #[test]
    fn missing_or_partial_config_file_gives_defaults() {
        let dir = tempfile::TempDir::new().unwrap();
        assert_eq!(Config::load(dir.path()).unwrap(), Config::default());

        std::fs::write(dir.path().join("config.json"), r#"{"setupDone": true}"#).unwrap();
        assert_eq!(
            Config::load(dir.path()).unwrap(),
            Config {
                setup_done: true,
                ..Config::default()
            }
        );
    }

    #[test]
    fn window_size_is_automatic_by_default_and_a_chosen_size_survives_saving() {
        assert_eq!(Config::default().window_size, None);
        let saved = serde_json::to_string(&Config {
            window_size: Some("1792x1120".to_string()),
            ..Config::default()
        })
        .unwrap();
        assert!(saved.contains("\"windowSize\":\"1792x1120\""), "{saved}");
        let loaded: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.window_size.as_deref(), Some("1792x1120"));
        let old: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.window_size, None);
    }

    /// Katalog z danymi z trzema rzeczami, które przenosimy.
    fn data_folder() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("dejavu-queue.sqlite"), b"baza").unwrap();
        std::fs::write(dir.path().join("config.json"), b"{}").unwrap();
        let icons = dir.path().join("ikony");
        std::fs::create_dir(&icons).unwrap();
        std::fs::write(icons.join("champion-1.png"), b"png").unwrap();
        // Plik pomocniczy, którego nie przenosimy.
        std::fs::write(dir.path().join("dejavu-queue.sqlite-wal"), b"wal").unwrap();
        dir
    }

    #[test]
    fn move_copies_database_config_and_icons() {
        let source = data_folder();
        let target = tempfile::TempDir::new().unwrap();
        let new_dir = target.path().join("nowy");

        move_data_dir(source.path(), &new_dir).unwrap();

        assert_eq!(
            std::fs::read(new_dir.join("dejavu-queue.sqlite")).unwrap(),
            b"baza"
        );
        assert_eq!(std::fs::read(new_dir.join("config.json")).unwrap(), b"{}");
        assert_eq!(
            std::fs::read(new_dir.join("ikony").join("champion-1.png")).unwrap(),
            b"png"
        );
        assert!(!new_dir.join("dejavu-queue.sqlite-wal").exists());
        // Źródło zostaje: usuwa je dopiero wywołujący, gdy baza w nowym miejscu się otworzy.
        assert_eq!(
            std::fs::read(source.path().join("dejavu-queue.sqlite")).unwrap(),
            b"baza"
        );
    }

    #[test]
    fn move_failure_leaves_source_and_removes_partial_target() {
        let source = data_folder();
        let target = tempfile::TempDir::new().unwrap();
        // W miejscu konfiguracji w celu jest katalog — zapis pliku się nie powiedzie.
        std::fs::create_dir(target.path().join("config.json")).unwrap();

        let failed = move_data_dir(source.path(), target.path());

        assert!(failed.is_err());
        // Częściowy cel znika, a to, co było w celu wcześniej, zostaje.
        assert!(!target.path().join("dejavu-queue.sqlite").exists());
        assert!(target.path().join("config.json").is_dir());
        assert_eq!(
            std::fs::read(source.path().join("dejavu-queue.sqlite")).unwrap(),
            b"baza"
        );
        assert!(source.path().join("ikony").join("champion-1.png").exists());
    }

    #[test]
    fn move_refuses_a_target_that_is_a_file() {
        let source = data_folder();
        let target = tempfile::TempDir::new().unwrap();
        let file = target.path().join("plik");
        std::fs::write(&file, b"x").unwrap();

        assert!(move_data_dir(source.path(), &file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"x");
        assert!(source.path().join("dejavu-queue.sqlite").exists());
    }

    #[test]
    fn move_refuses_to_overwrite_a_database_already_in_the_target() {
        let source = data_folder();
        let target = tempfile::TempDir::new().unwrap();
        std::fs::write(target.path().join("dejavu-queue.sqlite"), b"stara baza").unwrap();

        let failed = move_data_dir(source.path(), target.path());

        assert!(failed.is_err());
        assert_eq!(
            std::fs::read(target.path().join("dejavu-queue.sqlite")).unwrap(),
            b"stara baza"
        );
        assert!(!target.path().join("config.json").exists());
        assert!(source.path().join("config.json").exists());
    }
}
