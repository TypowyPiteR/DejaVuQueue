//! Odnajdowanie uruchomionego klienta League i odczyt jego poświadczeń.

use std::fmt;
use std::sync::LazyLock;

use regex::Regex;
use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};

const CLIENT_EXE: &str = "LeagueClientUx.exe";

/// Argument zaczyna się po spacji lub cudzysłowie; token kończy się na cudzysłowie lub spacji.
static APP_PORT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:^|[\s"])--app-port=(\d+)"#).unwrap());
static REMOTING_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:^|[\s"])--remoting-auth-token=([^"\s]+)"#).unwrap());

/// Poświadczenia lokalnego API klienta; token jest tajny i nigdy nie trafia do logów.
#[derive(Clone)]
pub struct Credentials {
    pub port: u16,
    pub token: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("port", &self.port)
            .field("token", &"***")
            .finish()
    }
}

/// Czyta port i token z linii poleceń klienta; `None`, gdy czegoś brakuje.
pub fn parse_credentials(cmdline: &str) -> Option<Credentials> {
    let port: u16 = APP_PORT.captures(cmdline)?.get(1)?.as_str().parse().ok()?;
    let token = REMOTING_TOKEN.captures(cmdline)?.get(1)?.as_str().to_string();
    (port != 0).then_some(Credentials { port, token })
}

/// Szuka procesu `LeagueClientUx.exe` i czyta jego poświadczenia z linii poleceń.
pub fn find_client() -> Option<Credentials> {
    let kinds = RefreshKind::nothing()
        .with_processes(ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always));
    let system = System::new_with_specifics(kinds).ok()?;

    system
        .processes()
        .values()
        .find_map(|process| {
            if !process.name().eq_ignore_ascii_case(CLIENT_EXE) {
                return None;
            }
            let cmdline = process
                .cmd()
                .iter()
                .map(|arg| arg.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            parse_credentials(&cmdline)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Token o kształcie prawdziwego, ale wymyślony.
    const TOKEN: &str = "TOKEN-Z-TESTOW-12345678";

    #[test]
    fn token_ended_by_quote_is_cut_exactly() {
        let cmdline = format!(
            r#""C:\Riot Games\League of Legends\LeagueClientUx.exe" "--riotclient-auth-token=other-token" "--remoting-auth-token={TOKEN}" "--app-port=51946" "--install-directory=C:\Riot Games\League of Legends""#
        );

        let creds = parse_credentials(&cmdline).unwrap();

        assert_eq!(creds.port, 51946);
        assert_eq!(creds.token, TOKEN);
    }

    #[test]
    fn token_ended_by_space_is_cut_exactly() {
        let cmdline = "--remoting-auth-token=abc123 --app-port=51946 --locale=pl_PL";

        let creds = parse_credentials(cmdline).unwrap();

        assert_eq!(creds.token, "abc123");
        assert_eq!(creds.port, 51946);
    }

    #[test]
    fn missing_port_or_token_returns_none() {
        assert!(parse_credentials("--remoting-auth-token=abc123").is_none());
        assert!(parse_credentials("--app-port=51946").is_none());
        assert!(parse_credentials("").is_none());
        assert!(parse_credentials("--riotclient-auth-token=abc123 --app-port=51946").is_none());
    }

    #[test]
    fn port_outside_u16_returns_none() {
        assert!(parse_credentials("--app-port=70000 --remoting-auth-token=abc123").is_none());
        assert!(parse_credentials("--app-port=0 --remoting-auth-token=abc123").is_none());
    }

    #[test]
    fn token_never_appears_in_debug_output() {
        let creds = parse_credentials("--app-port=51946 --remoting-auth-token=abc123").unwrap();

        let debug = format!("{creds:?}");

        assert!(!debug.contains("abc123"));
        assert!(debug.contains("51946"));
    }

    /// Ręczne sprawdzenie przy uruchomionym kliencie: `cargo test -- --ignored live_`.
    #[test]
    #[ignore = "wymaga uruchomionego klienta League"]
    fn live_find_client_reports_port_without_token() {
        let creds = find_client();
        println!("port: {:?}", creds.as_ref().map(|c| c.port));
        println!("debug: {:?}", creds);
    }
}
