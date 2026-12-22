//! Konfiguracja aplikacji i lokalizacja katalogu z danymi.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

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
        Some(dir) if !dir.trim().is_empty() => Ok(PathBuf::from(dir)),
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
}

impl Default for Config {
    fn default() -> Self {
        Self {
            autostart: true,
            check_updates: true,
            setup_done: false,
        }
    }
}

impl Config {
    /// Brak pliku oznacza ustawienia domyślne; brakujące pola też.
    pub fn load(data_dir: &Path) -> AppResult<Self> {
        let path = data_dir.join(CONFIG_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, data_dir: &Path) -> AppResult<()> {
        std::fs::create_dir_all(data_dir)?;
        std::fs::write(
            data_dir.join(CONFIG_FILE),
            serde_json::to_string_pretty(self)?,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn set_then_get_data_dir_roundtrips() {
        let reg = MemReg::default();

        set_data_dir_in(&reg, Path::new(r"D:\Dane DejaVuQueue")).unwrap();

        assert_eq!(
            data_dir_from(&reg).unwrap(),
            PathBuf::from(r"D:\Dane DejaVuQueue")
        );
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
            }
        );

        let changed = Config {
            autostart: false,
            check_updates: true,
            setup_done: true,
        };
        changed.save(dir.path()).unwrap();

        assert_eq!(Config::load(dir.path()).unwrap(), changed);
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
}
