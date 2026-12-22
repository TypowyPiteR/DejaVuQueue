//! Teksty rdzenia w języku użytkownika — z tych samych plików tłumaczeń co interfejs
//! (`src/i18n/pl.json` i `en.json`, część `core`): menu zasobnika, tytuły okien dialogowych
//! i komunikaty błędów. Klucz w kodzie (`core.error.dataDirAbsolute`) jest tu zamieniany na tekst
//! w bieżącym języku; wstawianie wartości przez `{}`.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

/// Język interfejsu; domyślny polski, bo w nim są pisane wszystkie teksty rdzenia.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Pl,
    En,
}

/// Bieżący język (0 — polski, 1 — angielski); ustawiany przy starcie i w ustawieniach.
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        _ => Lang::Pl,
    }
}

pub fn set_lang(lang: Lang) {
    CURRENT.store(u8::from(lang == Lang::En), Ordering::Relaxed);
}

/// Płaska mapa „klucz → tekst” części `core` pliku tłumaczeń danego języka.
pub fn keys(lang: Lang) -> &'static BTreeMap<String, String> {
    static PL: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    static EN: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    let cell = match lang {
        Lang::Pl => &PL,
        Lang::En => &EN,
    };
    cell.get_or_init(|| {
        let source = match lang {
            Lang::Pl => include_str!("../../src/i18n/pl.json"),
            Lang::En => include_str!("../../src/i18n/en.json"),
        };
        let json: serde_json::Value =
            serde_json::from_str(source).expect("plik tłumaczeń jest poprawnym JSON");
        let mut flat = BTreeMap::new();
        flatten(&json["core"], "core.", &mut flat);
        flat
    })
}

fn flatten(value: &serde_json::Value, prefix: &str, out: &mut BTreeMap<String, String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (name, inner) in map {
                flatten(inner, &format!("{prefix}{name}."), out);
            }
        }
        serde_json::Value::String(text) => {
            out.insert(prefix.trim_end_matches('.').to_string(), text.clone());
        }
        _ => {}
    }
}

/// Tekst klucza w danym języku; brak w jednym języku oznacza tekst z drugiego, brak w obu —
/// sam klucz (żeby brak było widać, zamiast pustego napisu).
pub fn text_in(lang: Lang, key: &str) -> String {
    if let Some(text) = keys(lang).get(key) {
        return text.clone();
    }
    let other = if lang == Lang::Pl { Lang::En } else { Lang::Pl };
    keys(other)
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// Tekst klucza w bieżącym języku.
pub fn text(key: &str) -> String {
    text_in(lang(), key)
}

/// Wstawia kolejne wartości w miejsce kolejnych `{}` w szablonie.
pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = template.to_string();
    for arg in args {
        if let Some(at) = out.find("{}") {
            out.replace_range(at..at + 2, arg);
        }
    }
    out
}

/// Język według nazwy ustawienia regionalnego Windows: polski — `pl`, każdy inny — `en`.
pub fn lang_from_locale(locale: &str) -> Lang {
    if locale.trim().to_ascii_lowercase().starts_with("pl") {
        Lang::Pl
    } else {
        Lang::En
    }
}

/// Język systemu Windows bieżącego użytkownika; przy braku odczytu — angielski.
pub fn system_lang() -> Lang {
    windows_locale().map_or(Lang::En, |locale| lang_from_locale(&locale))
}

/// Nazwa ustawienia regionalnego użytkownika, np. „pl-PL”.
fn windows_locale() -> Option<String> {
    let root = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let key = root.open_subkey(r"Control Panel\International").ok()?;
    key.get_value("LocaleName").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_core_key_exists_in_both_languages() {
        let pl = keys(Lang::Pl);
        let en = keys(Lang::En);
        assert!(!pl.is_empty());
        assert_eq!(pl.keys().collect::<Vec<_>>(), en.keys().collect::<Vec<_>>());
        for (key, value) in pl.iter().chain(en.iter()) {
            assert!(!value.is_empty() && !value.contains("TODO"), "{key}");
        }
        for key in [
            "core.tray.open",
            "core.tray.quit",
            "core.dialog.pickDataDir",
            "core.error.db",
            "core.error.emptyNote",
        ] {
            assert!(pl.contains_key(key) && en.contains_key(key), "{key}");
        }
    }

    #[test]
    fn text_follows_the_language_and_an_unknown_key_is_returned_verbatim() {
        assert_eq!(text_in(Lang::Pl, "core.tray.quit"), "Zakończ");
        assert_eq!(text_in(Lang::En, "core.tray.quit"), "Quit");
        // Klucz składany w czasie działania, żeby skrypt zgody tłumaczeń nie uznał go za użyty w kodzie.
        let unknown = ["core", "error", "nieMa"].join(".");
        assert_eq!(text_in(Lang::En, &unknown), unknown);
    }

    #[test]
    fn fill_replaces_placeholders_in_order() {
        assert_eq!(fill("Błąd bazy danych: {}", &["x"]), "Błąd bazy danych: x");
        assert_eq!(fill("{} i {}", &["a", "b"]), "a i b");
    }

    #[test]
    fn polish_locale_means_polish_everything_else_english() {
        assert_eq!(lang_from_locale("pl-PL"), Lang::Pl);
        assert_eq!(lang_from_locale("pl"), Lang::Pl);
        assert_eq!(lang_from_locale("PL-pl"), Lang::Pl);
        assert_eq!(lang_from_locale("en-US"), Lang::En);
        assert_eq!(lang_from_locale("de-DE"), Lang::En);
        assert_eq!(lang_from_locale(""), Lang::En);
    }
}
