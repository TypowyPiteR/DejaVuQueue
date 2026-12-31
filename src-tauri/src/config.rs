//! Konfiguracja aplikacji i lokalizacja katalogu z danymi.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::texts::{Lang, system_lang};

/// Nazwa pliku konfiguracji w katalogu danych.
pub const CONFIG_FILE: &str = "config.json";
/// Nazwa katalogu z ikonami w katalogu danych.
pub const ICONS_DIR: &str = "ikony";
/// Wszystko, co składa się na dane aplikacji: baza, konfiguracja i ikony.
pub const DATA_ITEMS: [&str; 3] = [crate::db::DB_FILE, CONFIG_FILE, ICONS_DIR];
const REG_PATH: &str = r"Software\DejaVuQueue";
const REG_VALUE: &str = "DataDir";

/// Dostęp do wartości rejestru; implementacja w pamięci służy testom.
trait RegKey {
    fn get(&self, value: &str) -> Option<String>;
    fn set(&self, value: &str, data: &str) -> io::Result<()>;
}

/// Katalog z danymi: `dane` obok programu, jeśli zawiera dane aplikacji (tryb przenośny),
/// inaczej folder wybrany przez użytkownika, a przy braku wyboru — `dane` obok programu.
pub fn data_dir() -> AppResult<PathBuf> {
    let exe = std::env::current_exe()?;
    let exe_dir = exe.parent().unwrap_or(Path::new("."));
    // Przenośny folder z danymi wygrywa z rejestrem — nie trzeba wtedy w ogóle go czytać.
    if let Some(dir) = portable_data_dir(exe_dir) {
        return Ok(dir);
    }
    let root = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    match root.open_subkey(REG_PATH) {
        Ok(key) => data_dir_in(exe_dir, &WinReg(key)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(default_data_dir_in(exe_dir)),
        Err(e) => Err(e.into()),
    }
}

/// Folder `dane` obok programu liczy się jako przenośny tylko wtedy, gdy wprost w nim jest
/// zwykły plik z danymi aplikacji: baza albo konfiguracja. Pusty `dane` (np. pozostały po
/// przeniesieniu danych) albo z samym logiem/ikonami nie przejmuje sterowania od rejestru.
fn portable_data_dir(exe_dir: &Path) -> Option<PathBuf> {
    let dir = exe_dir.join("dane");
    [crate::db::DB_FILE, CONFIG_FILE]
        .iter()
        .any(|name| dir.join(name).is_file())
        .then_some(dir)
}

/// Zapamiętuje katalog z danymi w `HKCU\Software\DejaVuQueue`.
pub fn set_data_dir(path: &Path) -> AppResult<()> {
    let (key, _) =
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(REG_PATH)?;
    set_data_dir_in(&WinReg(key), path)
}

fn data_dir_in<K: RegKey>(exe_dir: &Path, reg: &K) -> AppResult<PathBuf> {
    if let Some(dir) = portable_data_dir(exe_dir) {
        return Ok(dir);
    }
    match reg.get(REG_VALUE) {
        // Tylko pełna ścieżka: względna oznaczałaby inny folder w zależności od katalogu roboczego.
        Some(dir) if !dir.trim().is_empty() && Path::new(dir.as_str()).is_absolute() => {
            Ok(PathBuf::from(dir))
        }
        _ => Ok(default_data_dir_in(exe_dir)),
    }
}

fn set_data_dir_in<K: RegKey>(reg: &K, path: &Path) -> AppResult<()> {
    reg.set(REG_VALUE, &path.to_string_lossy())?;
    Ok(())
}

fn default_data_dir_in(exe_dir: &Path) -> PathBuf {
    exe_dir.join("dane")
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

/// Kopiuje dane aplikacji z `from` do `to`: bazę, konfigurację i katalog ikon (folder docelowy
/// powstaje, jeśli trzeba). Przy błędzie usuwa to, co zdążyła skopiować, i zostawia źródło
/// nietknięte. Odmawia, gdy cel jest plikiem albo zawiera już jakieś dane aplikacji (bazę,
/// konfigurację albo ikony) — istniejących danych nie nadpisujemy.
pub fn move_data_dir(from: &Path, to: &Path) -> AppResult<()> {
    move_data_dir_with(from, to, &copy_item)
}

/// Wewnętrzne [`move_data_dir`] z podstawialnym kopiowaniem — testy podają kopiowanie, które
/// zawodzi w środku katalogu ikon.
fn move_data_dir_with(
    from: &Path,
    to: &Path,
    copy: &dyn Fn(&Path, &Path) -> AppResult<()>,
) -> AppResult<()> {
    require_absolute(to)?;
    if to.is_file() {
        return Err(AppError::core_invalid("core.error.dataDirIsFile"));
    }
    if DATA_ITEMS.iter().any(|name| to.join(name).exists()) {
        return Err(AppError::core_invalid("core.error.dataDirHasDatabase"));
    }
    let created = !to.exists();
    std::fs::create_dir_all(to)?;
    let mut copied: Vec<PathBuf> = Vec::new();
    for name in DATA_ITEMS {
        let source = from.join(name);
        if !source.exists() {
            continue;
        }
        let target = to.join(name);
        // Cel trafia na listę przed kopiowaniem: nieudane kopiowanie katalogu też po sobie
        // posprząta (katalog mógł już powstać z częścią plików).
        copied.push(target.clone());
        if let Err(error) = copy(&source, &target) {
            for path in &copied {
                let _ = remove(path);
            }
            if created {
                let _ = std::fs::remove_dir_all(to);
            }
            return Err(error);
        }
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
    /// „Dźwięk przy znanym graczu”: krótki dźwięk w wyborze bohaterów (sojusznicy) i w grze
    /// (wrogowie); domyślnie wyłączony.
    pub sound_on_known_player: bool,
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
            sound_on_known_player: false,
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

/// Język z kodu w konfiguracji i ustawieniach: „pl” albo „en” (spójnie z serde `Lang`);
/// `None` dla każdej innej wartości.
pub fn known_lang(code: &str) -> Option<Lang> {
    match code {
        "pl" => Some(Lang::Pl),
        "en" => Some(Lang::En),
        _ => None,
    }
}

/// Konfiguracja z pliku kopii zapasowej: obiekt z co najmniej jednym znanym polem i bez pól
/// nieznanych. Pusty `{}` albo plik z nowszej wersji nie może nadpisać bieżących ustawień
/// samymi domyślnymi ani zgubić pól, których ta wersja nie zna.
pub fn valid_backup_config(bytes: &[u8]) -> bool {
    const KNOWN_FIELDS: [&str; 7] = [
        "autostart",
        "checkUpdates",
        "setupDone",
        "language",
        "wakeOnGame",
        "soundOnKnownPlayer",
        "windowSize",
    ];
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(_) => return false,
    };
    let Some(fields) = value.as_object() else {
        return false;
    };
    if fields.is_empty() {
        return false;
    }
    for name in fields.keys() {
        if !KNOWN_FIELDS.contains(&name.as_str()) {
            return false;
        }
    }
    serde_json::from_slice::<Config>(bytes).is_ok()
}

/// Język z pliku konfiguracji: „pl” albo „en”; nieznana wartość znaczy wybór automatyczny,
/// żeby ręcznie zmieniony plik nie uniemożliwił uruchomienia.
fn optional_lang<'de, D>(deserializer: D) -> Result<Option<Lang>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value: Option<String> = Option::deserialize(deserializer)?;
    Ok(value.and_then(|value| known_lang(&value)))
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
        let exe_dir = tempfile::TempDir::new().unwrap();
        let expected = exe_dir.path().join("dane");

        assert_eq!(
            data_dir_in(exe_dir.path(), &MemReg::default()).unwrap(),
            expected
        );

        let blank = MemReg(RefCell::new(HashMap::from([(
            "DataDir".to_string(),
            "   ".to_string(),
        )])));
        assert_eq!(data_dir_in(exe_dir.path(), &blank).unwrap(), expected);
    }

    fn reg_pointing_to(dir: &Path) -> MemReg {
        let reg = MemReg::default();
        set_data_dir_in(&reg, dir).unwrap();
        reg
    }

    #[test]
    fn portable_dane_with_database_wins_over_registry() {
        let exe_dir = tempfile::TempDir::new().unwrap();
        let dane = exe_dir.path().join("dane");
        std::fs::create_dir(&dane).unwrap();
        std::fs::write(dane.join(crate::db::DB_FILE), b"baza").unwrap();
        let registry_dir = tempfile::TempDir::new().unwrap();

        let chosen = data_dir_in(exe_dir.path(), &reg_pointing_to(registry_dir.path())).unwrap();

        assert_eq!(chosen, dane);
    }

    #[test]
    fn portable_dane_with_config_wins_over_registry() {
        let exe_dir = tempfile::TempDir::new().unwrap();
        let dane = exe_dir.path().join("dane");
        std::fs::create_dir(&dane).unwrap();
        std::fs::write(dane.join(CONFIG_FILE), b"{}").unwrap();
        let registry_dir = tempfile::TempDir::new().unwrap();

        let chosen = data_dir_in(exe_dir.path(), &reg_pointing_to(registry_dir.path())).unwrap();

        assert_eq!(chosen, dane);
    }

    #[test]
    fn portable_dane_without_app_data_does_not_win_over_registry() {
        let registry_dir = tempfile::TempDir::new().unwrap();
        let reg = reg_pointing_to(registry_dir.path());

        // Pusty folder `dane`.
        let empty = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(empty.path().join("dane")).unwrap();
        assert_eq!(
            data_dir_in(empty.path(), &reg).unwrap(),
            registry_dir.path()
        );

        // Sam log diagnostyczny.
        let log_only = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(log_only.path().join("dane")).unwrap();
        std::fs::write(
            log_only.path().join("dane").join("dejavu-queue.log"),
            b"log",
        )
        .unwrap();
        assert_eq!(
            data_dir_in(log_only.path(), &reg).unwrap(),
            registry_dir.path()
        );

        // Tylko katalog ikon.
        let icons_only = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(icons_only.path().join("dane").join(ICONS_DIR)).unwrap();
        assert_eq!(
            data_dir_in(icons_only.path(), &reg).unwrap(),
            registry_dir.path()
        );

        // Folder o nazwie bazy zamiast pliku nie jest danymi aplikacji.
        let dir_named_db = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(dir_named_db.path().join("dane").join(crate::db::DB_FILE)).unwrap();
        assert_eq!(
            data_dir_in(dir_named_db.path(), &reg).unwrap(),
            registry_dir.path()
        );
    }

    #[test]
    fn portable_dane_without_app_data_falls_back_to_exe_dir_dane() {
        let exe_dir = tempfile::TempDir::new().unwrap();
        let dane = exe_dir.path().join("dane");
        std::fs::create_dir(&dane).unwrap();
        std::fs::write(dane.join("dejavu-queue.log"), b"log").unwrap();

        assert_eq!(
            data_dir_in(exe_dir.path(), &MemReg::default()).unwrap(),
            dane
        );

        let relative = MemReg(RefCell::new(HashMap::from([(
            REG_VALUE.to_string(),
            "C:dane".to_string(),
        )])));
        assert_eq!(data_dir_in(exe_dir.path(), &relative).unwrap(), dane);

        // Brak samego folderu `dane` też daje domyślny `dane` obok programu.
        let no_dane = tempfile::TempDir::new().unwrap();
        assert_eq!(
            data_dir_in(no_dane.path(), &MemReg::default()).unwrap(),
            no_dane.path().join("dane")
        );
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
    fn beep_setting_is_off_by_default_and_survives_saving() {
        assert!(!Config::default().sound_on_known_player);
        let saved = serde_json::to_string(&Config {
            sound_on_known_player: true,
            ..Config::default()
        })
        .unwrap();
        assert!(saved.contains("\"soundOnKnownPlayer\":true"), "{saved}");
        let loaded: Config = serde_json::from_str(&saved).unwrap();
        assert!(loaded.sound_on_known_player);
        let old: Config = serde_json::from_str("{}").unwrap();
        assert!(!old.sound_on_known_player);
    }

    #[test]
    fn set_then_get_data_dir_roundtrips() {
        let reg = MemReg::default();
        let exe_dir = tempfile::TempDir::new().unwrap();

        set_data_dir_in(&reg, Path::new(r"D:\Dane DejaVuQueue")).unwrap();

        assert_eq!(
            data_dir_in(exe_dir.path(), &reg).unwrap(),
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
        let exe_dir = tempfile::TempDir::new().unwrap();

        assert_eq!(
            data_dir_in(exe_dir.path(), &relative).unwrap(),
            exe_dir.path().join("dane")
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
                sound_on_known_player: false,
                window_size: None,
            }
        );

        let changed = Config {
            autostart: false,
            check_updates: true,
            setup_done: true,
            language: Some(Lang::En),
            wake_on_game: true,
            sound_on_known_player: true,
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
    fn known_lang_matches_the_serde_language_codes() {
        for (code, lang) in [("pl", Lang::Pl), ("en", Lang::En)] {
            assert_eq!(known_lang(code), Some(lang));
            assert_eq!(
                serde_json::from_str::<Lang>(&format!("\"{code}\"")).unwrap(),
                lang
            );
        }
        assert_eq!(known_lang("xx"), None);
        assert_eq!(known_lang("PL"), None);
        assert_eq!(known_lang(""), None);
    }

    #[test]
    fn backup_config_is_valid_only_with_known_fields_and_no_unknown_ones() {
        assert!(!valid_backup_config(b"{}"));
        assert!(!valid_backup_config(br#"{"nowePole":true}"#));
        assert!(!valid_backup_config(br#"{"setupDone":true,"nowePole":1}"#));
        assert!(!valid_backup_config(br#"{"setupDone":"tak"}"#));
        assert!(!valid_backup_config(b"[]"));
        assert!(!valid_backup_config(b"to nie JSON"));
        assert!(valid_backup_config(br#"{"setupDone":true}"#));
        assert!(valid_backup_config(
            br#"{"setupDone":true,"language":"en"}"#
        ));
        assert!(valid_backup_config(br#"{"soundOnKnownPlayer":true}"#));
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

    #[test]
    fn move_refuses_to_overwrite_a_config_already_in_the_target() {
        let source = data_folder();
        let target = tempfile::TempDir::new().unwrap();
        std::fs::write(target.path().join(CONFIG_FILE), b"stare ustawienia").unwrap();

        let failed = move_data_dir(source.path(), target.path());

        assert!(failed.is_err());
        assert_eq!(
            std::fs::read(target.path().join(CONFIG_FILE)).unwrap(),
            b"stare ustawienia"
        );
        assert!(!target.path().join(crate::db::DB_FILE).exists());
        assert!(!target.path().join(ICONS_DIR).exists());
        assert_eq!(
            std::fs::read(source.path().join(CONFIG_FILE)).unwrap(),
            b"{}"
        );
    }

    #[test]
    fn move_failure_inside_icons_removes_the_partial_target() {
        let source = data_folder();
        let target = tempfile::TempDir::new().unwrap();
        // Kopiowanie padnie po tym, jak katalog ikon zdążył powstać w celu z częścią plików.
        let broken = |from: &Path, to: &Path| -> AppResult<()> {
            if from.ends_with(ICONS_DIR) {
                std::fs::create_dir_all(to)?;
                std::fs::write(to.join("czesciowy.png"), b"png")?;
                return Err(AppError::Io(std::io::Error::other("przerwane kopiowanie")));
            }
            copy_item(from, to)
        };
        let new_dir = target.path().join("nowy");

        let failed = move_data_dir_with(source.path(), &new_dir, &broken);

        assert!(failed.is_err());
        assert!(!new_dir.exists(), "częściowy cel znika razem z katalogiem");
        assert!(
            source
                .path()
                .join(ICONS_DIR)
                .join("champion-1.png")
                .exists()
        );

        // Cel istniał wcześniej: znika tylko częściowo skopiowane, obce pliki zostają.
        let existing = tempfile::TempDir::new().unwrap();
        std::fs::write(existing.path().join("obcy.txt"), b"obcy").unwrap();
        let failed = move_data_dir_with(source.path(), existing.path(), &broken);
        assert!(failed.is_err());
        assert!(!existing.path().join(ICONS_DIR).exists());
        assert!(!existing.path().join(CONFIG_FILE).exists());
        assert!(!existing.path().join(crate::db::DB_FILE).exists());
        assert_eq!(
            std::fs::read(existing.path().join("obcy.txt")).unwrap(),
            b"obcy"
        );
    }
}
