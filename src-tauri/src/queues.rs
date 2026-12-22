//! Krótkie nazwy trybów gry w języku użytkownika.
//!
//! Baza zapisuje nazwę trybu tak, jak ją podał klient (w języku klienta). Do pokazania bierze
//! się krótką nazwę z tłumaczeń, gdy tryb jest znany — inaczej nazwę zapisaną.

use crate::texts::{Lang, lang, text_in};

/// Nazwa trybu do pokazania w bieżącym języku.
pub fn display_name(queue_id: i64, client_name: &str) -> String {
    display_name_in(lang(), queue_id, client_name)
}

/// Jak [`display_name`], w podanym języku: krótka nazwa znanego trybu albo nazwa zapisana
/// z klienta (np. „ARAM”, „Arena”).
pub fn display_name_in(lang: Lang, queue_id: i64, client_name: &str) -> String {
    match queue_id {
        420 => text_in(lang, "core.queue.soloDuo"),
        430 => text_in(lang, "core.queue.blindPick"),
        440 => text_in(lang, "core.queue.flex"),
        900 => text_in(lang, "core.queue.urf"),
        2400 => text_in(lang, "core.queue.chaos"),
        _ => client_name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_queues_get_short_names_in_both_languages() {
        assert_eq!(
            display_name_in(Lang::Pl, 420, "Rankingowa solo/duet"),
            "Solo/Duo"
        );
        assert_eq!(
            display_name_in(Lang::Pl, 440, "Rankingowa elastyczna"),
            "Flex"
        );
        assert_eq!(display_name_in(Lang::Pl, 430, "Wybór w ciemno"), "W ciemno");
        assert_eq!(display_name_in(Lang::En, 430, "Blind Pick"), "Blind Pick");
        assert_eq!(display_name_in(Lang::Pl, 2400, "ARAM: Chaos"), "Chaos");
        assert_eq!(
            display_name_in(Lang::Pl, 900, "URF (Wszyscy losowo)"),
            "URF"
        );
    }

    #[test]
    fn unknown_queue_keeps_the_client_name() {
        assert_eq!(display_name_in(Lang::Pl, 450, "ARAM"), "ARAM");
        assert_eq!(display_name_in(Lang::En, 1700, "Arena"), "Arena");
        assert_eq!(display_name_in(Lang::Pl, 0, ""), "");
    }
}
