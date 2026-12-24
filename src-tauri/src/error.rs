//! Błędy aplikacji: jeden typ wyniku dla całego rdzenia.

use std::fmt;

use crate::texts::{Lang, fill, text_in};

/// Błąd komunikacji z klientem League.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LcuError {
    /// Klient odrzucił poświadczenia (HTTP 401) — zwykle zmienił token po ponownym uruchomieniu.
    Unauthorized,
    /// Klient nie ma jeszcze tych danych (HTTP 404) — np. mecz tuż po zakończeniu gry.
    NotFound,
    /// Żądanie nie dotarło (połączenie, timeout).
    Transport(String),
    /// Odpowiedź ma nieoczekiwany kształt.
    Protocol(String),
}

/// Jedyny typ błędu rdzenia; interfejs dostaje jego komunikat.
#[derive(Debug)]
pub enum AppError {
    Lcu(LcuError),
    Db(rusqlite::Error),
    Io(std::io::Error),
    Json(serde_json::Error),
    Http(reqwest::Error),
    /// Próba zapisania notatki z samej białej spacji.
    EmptyNote,
    /// Nie znaleziono żądanego obiektu (gracza, meczu, notatki).
    NotFound(Text),
    /// Dane nie przeszły walidacji.
    InvalidData(Text),
    /// Błąd środowiska poza bazą danych i klientem League (np. autostart).
    System(Text),
    /// Komunikat dla użytkownika, który nie pasuje do innych kategorii.
    Message(Text),
}

/// Tekst w ładunku błędu: gotowy (szczegół techniczny, np. tekst błędu plików) albo klucz części
/// `core` plików tłumaczeń z wartościami do wstawienia — zamieniany na tekst w bieżącym języku
/// dopiero przy pokazaniu komunikatu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    Literal(String),
    Core {
        key: &'static str,
        args: Vec<String>,
    },
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self::Literal(text.to_string())
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self::Literal(text)
    }
}

impl Text {
    pub fn core(key: &'static str) -> Self {
        Self::Core {
            key,
            args: Vec::new(),
        }
    }

    pub fn core_args(key: &'static str, args: &[&str]) -> Self {
        Self::Core {
            key,
            args: args.iter().map(|arg| arg.to_string()).collect(),
        }
    }

    /// Tekst w danym języku.
    pub fn resolve(&self, lang: Lang) -> String {
        match self {
            Self::Literal(text) => text.clone(),
            Self::Core { key, args } => {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                fill(&text_in(lang, key), &args)
            }
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;

impl From<LcuError> for AppError {
    fn from(e: LcuError) -> Self {
        Self::Lcu(e)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        Self::Http(e)
    }
}

impl LcuError {
    /// Komunikat w danym języku; ładunek to szczegół techniczny (np. tekst błędu połączenia).
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::Unauthorized => text_in(lang, "core.error.lcuUnauthorized"),
            Self::NotFound => text_in(lang, "core.error.lcuNotFound"),
            Self::Transport(msg) => fill(&text_in(lang, "core.error.lcuTransport"), &[msg]),
            Self::Protocol(msg) => fill(&text_in(lang, "core.error.lcuProtocol"), &[msg]),
        }
    }
}

impl fmt::Display for LcuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(crate::texts::lang()))
    }
}

impl AppError {
    /// Komunikat zwykły z klucza tłumaczeń (bez kategorii).
    pub fn core(key: &'static str) -> Self {
        Self::Message(Text::core(key))
    }

    pub fn core_args(key: &'static str, args: &[&str]) -> Self {
        Self::Message(Text::core_args(key, args))
    }

    /// „Nieprawidłowe dane: …” z klucza tłumaczeń.
    pub fn core_invalid(key: &'static str) -> Self {
        Self::InvalidData(Text::core(key))
    }

    pub fn core_invalid_args(key: &'static str, args: &[&str]) -> Self {
        Self::InvalidData(Text::core_args(key, args))
    }

    /// „Błąd systemu: …” z klucza tłumaczeń.
    pub fn core_system_args(key: &'static str, args: &[&str]) -> Self {
        Self::System(Text::core_args(key, args))
    }

    /// „Nie znaleziono: …” z klucza tłumaczeń.
    pub fn core_not_found_args(key: &'static str, args: &[&str]) -> Self {
        Self::NotFound(Text::core_args(key, args))
    }

    /// Komunikat dla użytkownika w danym języku.
    pub fn user_message(&self, lang: Lang) -> String {
        match self {
            Self::Lcu(e) => e.message(lang),
            Self::Db(e) => fill(&text_in(lang, "core.error.db"), &[&e.to_string()]),
            Self::Io(e) => fill(&text_in(lang, "core.error.io"), &[&e.to_string()]),
            Self::Json(e) => fill(&text_in(lang, "core.error.json"), &[&e.to_string()]),
            Self::Http(e) => fill(&text_in(lang, "core.error.http"), &[&e.to_string()]),
            Self::EmptyNote => text_in(lang, "core.error.emptyNote"),
            Self::NotFound(what) => fill(
                &text_in(lang, "core.error.notFound"),
                &[&what.resolve(lang)],
            ),
            Self::InvalidData(msg) => fill(
                &text_in(lang, "core.error.invalidData"),
                &[&msg.resolve(lang)],
            ),
            Self::System(msg) => fill(&text_in(lang, "core.error.system"), &[&msg.resolve(lang)]),
            Self::Message(msg) => msg.resolve(lang),
        }
    }

    /// Rodzaj błędu do dziennika: krótka nazwa po angielsku, bez szczegółów — te bywałyby
    /// ścieżką z nazwą konta Windows albo nazwą gracza.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Lcu(LcuError::Unauthorized) => "lcu-unauthorized",
            Self::Lcu(LcuError::NotFound) => "lcu-not-found",
            Self::Lcu(LcuError::Transport(_)) => "lcu-transport",
            Self::Lcu(LcuError::Protocol(_)) => "lcu-protocol",
            Self::Db(_) => "db",
            Self::Io(_) => "io",
            Self::Json(_) => "json",
            Self::Http(_) => "http",
            Self::EmptyNote => "empty-note",
            Self::NotFound(_) => "not-found",
            Self::InvalidData(_) => "invalid-data",
            Self::System(_) => "system",
            Self::Message(_) => "message",
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message(crate::texts::lang()))
    }
}

/// Interfejs dostaje sam komunikat błędu, nie jego wewnętrzną budowę.
impl serde::Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl std::error::Error for LcuError {}

impl std::error::Error for AppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Lcu(e) => Some(e),
            Self::Db(e) => Some(e),
            Self::Io(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::Http(e) => Some(e),
            Self::EmptyNote
            | Self::NotFound(_)
            | Self::InvalidData(_)
            | Self::System(_)
            | Self::Message(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_errors_convert_with_question_mark() {
        fn io() -> AppResult<()> {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "brak"))?;
            Ok(())
        }
        fn db() -> AppResult<()> {
            Err(rusqlite::Error::InvalidParameterName("x".into()))?;
            Ok(())
        }
        fn json() -> AppResult<()> {
            let _: () = serde_json::from_str("{")?;
            Ok(())
        }
        fn lcu() -> AppResult<()> {
            Err(LcuError::Unauthorized)?;
            Ok(())
        }

        assert!(matches!(io(), Err(AppError::Io(_))));
        assert!(matches!(db(), Err(AppError::Db(_))));
        assert!(matches!(json(), Err(AppError::Json(_))));
        assert!(matches!(lcu(), Err(AppError::Lcu(LcuError::Unauthorized))));
    }

    #[test]
    fn kind_names_the_error_without_its_details() {
        // Do dziennika: rodzaj błędu po angielsku, bez szczegółów — te mogą nieść ścieżki
        // z nazwą konta Windows albo nazwy graczy.
        assert_eq!(
            AppError::Lcu(LcuError::Unauthorized).kind(),
            "lcu-unauthorized"
        );
        assert_eq!(AppError::Lcu(LcuError::NotFound).kind(), "lcu-not-found");
        assert_eq!(
            AppError::Lcu(LcuError::Transport("127.0.0.1:51234".into())).kind(),
            "lcu-transport"
        );
        assert_eq!(
            AppError::Lcu(LcuError::Protocol("x".into())).kind(),
            "lcu-protocol"
        );
        assert_eq!(AppError::EmptyNote.kind(), "empty-note");
        assert_eq!(AppError::NotFound("gracz".into()).kind(), "not-found");
        assert_eq!(
            AppError::InvalidData("bez puuid".into()).kind(),
            "invalid-data"
        );
        assert_eq!(AppError::System("C:\\Users\\ktos".into()).kind(), "system");
        assert_eq!(AppError::Message("x".into()).kind(), "message");
        assert_eq!(
            AppError::Db(rusqlite::Error::InvalidParameterName("x".into())).kind(),
            "db"
        );
        assert_eq!(
            AppError::Io(std::io::Error::other("C:\\Users\\ktos")).kind(),
            "io"
        );
        assert_eq!(
            AppError::Json(serde_json::from_str::<()>("{").unwrap_err()).kind(),
            "json"
        );
    }

    #[test]
    fn messages_follow_the_language() {
        use crate::texts::Lang;

        assert_eq!(
            AppError::EmptyNote.user_message(Lang::En),
            "The note is empty"
        );
        assert_eq!(
            AppError::core_invalid("core.error.dataDirAbsolute").user_message(Lang::En),
            "Invalid data: the data folder path must be absolute (with a drive letter)"
        );
        assert_eq!(
            AppError::core_not_found_args("core.error.playerNotFound", &["abc"])
                .user_message(Lang::En),
            "Not found: player abc"
        );
        assert_eq!(
            AppError::EmptyNote.user_message(Lang::Pl),
            "Notatka jest pusta"
        );
        assert_eq!(
            AppError::core_invalid("core.error.dataDirAbsolute").user_message(Lang::Pl),
            "Nieprawidłowe dane: ścieżka folderu danych musi być pełna (z literą dysku)"
        );
    }

    #[test]
    fn messages_are_polish() {
        assert_eq!(AppError::EmptyNote.to_string(), "Notatka jest pusta");
        assert_eq!(
            AppError::NotFound("gracz".into()).to_string(),
            "Nie znaleziono: gracz"
        );
        assert_eq!(
            AppError::InvalidData("bez puuid".into()).to_string(),
            "Nieprawidłowe dane: bez puuid"
        );
        assert_eq!(
            AppError::System("autostart: odmowa dostępu".into()).to_string(),
            "Błąd systemu: autostart: odmowa dostępu"
        );
        assert_eq!(
            AppError::Message("Klient League nie jest uruchomiony".into()).to_string(),
            "Klient League nie jest uruchomiony"
        );
        assert_eq!(
            AppError::Lcu(LcuError::Unauthorized).to_string(),
            "Klient League odrzucił poświadczenia"
        );
        assert_eq!(
            AppError::Lcu(LcuError::Transport("timeout".into())).to_string(),
            "Brak połączenia z klientem League: timeout"
        );
    }
}
