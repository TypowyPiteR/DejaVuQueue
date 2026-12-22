//! Nazwy run z wbudowanej tabeli — zapas, gdy klient League nie poda nazw (tryb demo, klient
//! wyłączony, pusta pamięć podręczna), a przy znanych runach także nazwy w języku interfejsu:
//! klient nazywa runy w swoim języku. Tabela to dane gry (CommunityDragon, 2026-12-22):
//! 103 runy, nazwy polskie i angielskie.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::texts::Lang;

#[derive(Deserialize)]
struct Names {
    pl: String,
    en: String,
}

const TABLE: &str = include_str!("runes.json");

fn table() -> &'static BTreeMap<String, Names> {
    static TABLE_ONCE: OnceLock<BTreeMap<String, Names>> = OnceLock::new();
    TABLE_ONCE.get_or_init(|| serde_json::from_str(TABLE).expect("runes.json is valid"))
}

/// Wbudowana nazwa runy w podanym języku.
pub fn bundled_name(lang: Lang, id: i64) -> Option<String> {
    let names = table().get(&id.to_string())?;
    Some(match lang {
        Lang::Pl => names.pl.clone(),
        Lang::En => names.en.clone(),
    })
}

/// Nazwy run dla interfejsu: nazwy z klienta uzupełnione lub zastąpione wbudowanymi w języku
/// interfejsu; nazwa z klienta zostaje tylko dla runy, której tabela nie zna.
pub fn merged(lang: Lang, client: BTreeMap<i64, String>) -> BTreeMap<i64, String> {
    let mut names = client;
    for id in table().keys().filter_map(|id| id.parse::<i64>().ok()) {
        if let Some(name) = bundled_name(lang, id) {
            names.insert(id, name);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_the_runes_in_both_languages() {
        assert_eq!(table().len(), 103);
        assert_eq!(
            bundled_name(Lang::Pl, 8112).as_deref(),
            Some("Elektryzacja")
        );
        assert_eq!(bundled_name(Lang::En, 8112).as_deref(), Some("Electrocute"));
        assert_eq!(
            bundled_name(Lang::Pl, 8014).as_deref(),
            Some("Ostateczny Cios")
        );
        assert_eq!(
            bundled_name(Lang::En, 8014).as_deref(),
            Some("Coup de Grace")
        );
        assert_eq!(bundled_name(Lang::Pl, 1), None);
        for names in table().values() {
            assert!(!names.pl.is_empty() && !names.en.is_empty());
        }
    }

    #[test]
    fn names_follow_the_interface_language_and_unknown_runes_keep_the_client_name() {
        let client = BTreeMap::from([
            (8112, "Elektryzacja".to_string()),
            (9999, "Nowa runa".to_string()),
        ]);

        let names = merged(Lang::En, client.clone());

        assert_eq!(names[&8112], "Electrocute");
        assert_eq!(names[&9999], "Nowa runa");
        assert_eq!(names[&8014], "Coup de Grace");
        assert_eq!(names.len(), 104);
        assert_eq!(merged(Lang::Pl, BTreeMap::new())[&8112], "Elektryzacja");
    }
}
