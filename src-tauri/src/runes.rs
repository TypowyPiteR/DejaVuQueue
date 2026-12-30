//! Nazwy run z wbudowanej tabeli — zapas, gdy klient League nie poda nazw (tryb demo, klient
//! wyłączony, pusta pamięć podręczna), a przy znanych runach także nazwy w języku interfejsu:
//! klient nazywa runy w swoim języku. Tabela to dane gry (CommunityDragon, 2026-12-22):
//! 103 runy, nazwy polskie i angielskie, bez spacji na brzegach (pilnuje tego test).
//!
//! Zgodności nazw z klientem nie sprawdzamy w locie — przy znanej runie tabela zawsze wygrywa,
//! bo tylko ona ma oba języki interfejsu [design §17].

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
///
/// Dla każdej runy z tabeli wygrywa nazwa z tabeli w języku `lang` — klient nazywa runy w swoim
/// języku, a tabela ma oba języki interfejsu. Zgodności tabeli z klientem nie porównujemy
/// w locie (nie ma na to zapytania do klienta) — pilnuje jej test tabeli, a nie `merged`.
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
        // Nazwy trafiają wprost do dymków i etykiet: bez spacji na brzegach (spacje końcowe
        // w 8109 i 8344 przeszły kiedyś do interfejsu [lcu-spec-8]).
        assert_eq!(
            bundled_name(Lang::Pl, 8109).as_deref(),
            Some("Nikczemny Maestro")
        );
        assert_eq!(
            bundled_name(Lang::En, 8109).as_deref(),
            Some("The Wicked Maestro")
        );
        assert_eq!(
            bundled_name(Lang::Pl, 8344).as_deref(),
            Some("Pełen Gracji Pojedynkowicz")
        );
        assert_eq!(
            bundled_name(Lang::En, 8344).as_deref(),
            Some("The Elegant Duelist")
        );
    }

    #[test]
    fn every_table_entry_is_a_rune_id_with_clean_names_in_both_languages() {
        for (id, names) in table() {
            // Klucz to dziesiętny identyfikator runy (bez zer wiodących i śmieci).
            let parsed: i64 = id
                .parse()
                .unwrap_or_else(|_| panic!("klucz {id} nie jest liczbą"));
            assert_eq!(parsed.to_string(), *id, "klucz {id} ma zbędne znaki");
            for (lang, name) in [("pl", &names.pl), ("en", &names.en)] {
                assert!(!name.is_empty(), "runa {id} ({lang}) bez nazwy");
                assert_eq!(
                    name.trim(),
                    name.as_str(),
                    "runa {id} ({lang}) ma spację na brzegu: {name:?}"
                );
            }
            // Nazwa w obu językach nie może być samą białą spacją ani zawierać znaku nowej linii.
            assert!(!names.pl.trim().is_empty() && !names.en.trim().is_empty());
            assert!(!names.pl.contains('\n') && !names.en.contains('\n'));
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

    #[test]
    fn merged_gives_every_known_rune_the_interface_language_name() {
        // Klient nazywa runy w swoim języku (np. po angielsku przy polskim interfejsie):
        // dla każdej runy z tabeli wynik ma nazwę z tabeli w języku interfejsu.
        let client: BTreeMap<i64, String> = table()
            .keys()
            .filter_map(|id| id.parse::<i64>().ok())
            .map(|id| (id, format!("klient {id}")))
            .chain([(9999, "Nowa runa".to_string())])
            .collect();

        for lang in [Lang::Pl, Lang::En] {
            let names = merged(lang, client.clone());
            assert_eq!(names.len(), table().len() + 1);
            for id in table().keys().filter_map(|id| id.parse::<i64>().ok()) {
                assert_eq!(
                    names[&id],
                    bundled_name(lang, id).expect("nazwa z tabeli"),
                    "runa {id}"
                );
            }
            // Runa spoza tabeli zachowuje nazwę klienta.
            assert_eq!(names[&9999], "Nowa runa");
        }
    }
}
