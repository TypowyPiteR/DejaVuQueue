//! Błędy aplikacji: jeden typ wyniku dla całego rdzenia.

use std::fmt;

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
    NotFound(String),
    /// Dane nie przeszły walidacji.
    InvalidData(String),
    /// Błąd środowiska poza bazą danych i klientem League (np. autostart).
    System(String),
    /// Komunikat dla użytkownika, który nie pasuje do innych kategorii.
    Message(String),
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

impl fmt::Display for LcuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized => write!(f, "Klient League odrzucił poświadczenia"),
            Self::NotFound => write!(f, "Klient League nie ma jeszcze tych danych"),
            Self::Transport(msg) => write!(f, "Brak połączenia z klientem League: {msg}"),
            Self::Protocol(msg) => write!(f, "Nieoczekiwana odpowiedź klienta League: {msg}"),
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lcu(e) => e.fmt(f),
            Self::Db(e) => write!(f, "Błąd bazy danych: {e}"),
            Self::Io(e) => write!(f, "Błąd plików: {e}"),
            Self::Json(e) => write!(f, "Błąd formatu danych: {e}"),
            Self::Http(e) => write!(f, "Błąd połączenia: {e}"),
            Self::EmptyNote => write!(f, "Notatka jest pusta"),
            Self::NotFound(what) => write!(f, "Nie znaleziono: {what}"),
            Self::InvalidData(msg) => write!(f, "Nieprawidłowe dane: {msg}"),
            Self::System(msg) => write!(f, "Błąd systemu: {msg}"),
            Self::Message(msg) => write!(f, "{msg}"),
        }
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
