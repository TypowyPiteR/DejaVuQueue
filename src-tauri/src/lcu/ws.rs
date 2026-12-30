//! Strumień zdarzeń klienta League przez WebSocket `wss://127.0.0.1:<port>/`.
//!
//! Klient ma certyfikat self-signed, więc gniazdo — jak klient HTTP — akceptuje każdy certyfikat;
//! łączy się wyłącznie z `127.0.0.1`, więc nic to nie otwiera.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::net::TcpStream;
use tokio::time::{sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::Error as WsError;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
};

use crate::error::{AppError, AppResult, LcuError};

use super::finder::Credentials;

const PHASE_URI: &str = "/lol-gameflow/v1/gameflow-phase";
const SESSION_URI: &str = "/lol-gameflow/v1/session";
const LOBBY_URI: &str = "/lol-lobby/v2/lobby";
/// Subskrypcja wszystkich zdarzeń JSON API klienta.
const SUBSCRIBE: &str = "[5,\"OnJsonApiEvent\"]";
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Czy klient wysyła zmiany fazy przez WebSocket; `false` oznacza odpytywanie co 5 s.
pub const WS_PHASE_EVENTS: bool = true;

/// Zdarzenie z gniazda klienta; aplikacja obserwuje zmiany fazy gry i zmiany lobby.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LcuEvent {
    PhaseChanged(String),
    /// Lobby klienta się zmieniło (ktoś wszedł, wyszedł, lobby zniknęło) — trzeba je przeczytać od nowa.
    LobbyChanged,
    Other,
}

/// Polityka ponownych połączeń: odstęp rośnie od `initial` do `max`,
/// a po `max_failures` nieudanych próbach strumień się kończy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub initial: Duration,
    pub max: Duration,
    pub max_failures: u32,
    /// Limit handshake'u TLS przy otwarciu gniazda — pierwsze połączenie i każde ponowne.
    pub handshake_timeout: Duration,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(30),
            max_failures: 5,
            handshake_timeout: HANDSHAKE_TIMEOUT,
        }
    }
}

/// Rozpoznaje zmianę fazy w kopercie zdarzenia.
pub fn parse_event(text: &str) -> LcuEvent {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return LcuEvent::Other;
    };
    // Klient wysyła `[kod, "OnJsonApiEvent", {uri, eventType, data}]`; sam obiekt też jest przyjmowany.
    let envelope = match value.as_array().map(Vec::as_slice) {
        Some([_, _, payload, ..]) => payload,
        _ => &value,
    };
    // Zmiana lobby ma własny sygnał; jej treść nie jest czytana — supervisor pyta o lobby od nowa.
    if envelope["uri"].as_str() == Some(LOBBY_URI) {
        return LcuEvent::LobbyChanged;
    }
    // Usunięcie sesji albo fazy nie jest zmianą fazy (nową fazę niesie `Update`) [W-3].
    if envelope["eventType"].as_str() == Some("Delete") {
        return LcuEvent::Other;
    }
    let phase = match (envelope["uri"].as_str(), &envelope["data"]) {
        (Some(PHASE_URI), data) => data.as_str(),
        (Some(SESSION_URI), data) => data["phase"].as_str(),
        _ => None,
    };
    phase.map_or(LcuEvent::Other, |phase| {
        LcuEvent::PhaseChanged(phase.to_string())
    })
}

pub async fn connect(creds: &Credentials) -> AppResult<EventStream> {
    EventStream::connect_with_policy(creds, ReconnectPolicy::default()).await
}

/// Gniazdo zdarzeń klienta; samego ponownie łączy się po zerwaniu.
///
/// `next()` można przerywać przez `tokio::select!`: termin następnej próby i rozpoczęty
/// handshake żyją w strukturze, więc porzucenie przyszłości nie gubi próby ani nie zlicza jej
/// do limitu [W-6].
pub struct EventStream {
    creds: Credentials,
    policy: ReconnectPolicy,
    socket: Option<Socket>,
    failures: u32,
    backoff: Duration,
    /// Kiedy ostatnio klient przysłał jakąkolwiek wiadomość — miara ciszy dla supervisora.
    last_message: Instant,
    /// Termin następnej próby połączenia; zostaje w strukturze, dopóki próba nie dojdzie do skutku.
    next_attempt: Option<tokio::time::Instant>,
    /// Rozpoczęty handshake — wznawiany przy każdym `next()`, więc anulowanie go nie zrywa.
    attempt: Option<Pin<Box<dyn Future<Output = AppResult<Socket>> + Send>>>,
}

enum Received {
    Text(String),
    /// Wiadomość innego typu (np. odpowiedź na ping): dowodzi, że połączenie żyje, ale nic nie niesie.
    Skipped,
    Closed,
}

impl EventStream {
    #[doc(hidden)]
    pub async fn connect_with_policy(
        creds: &Credentials,
        policy: ReconnectPolicy,
    ) -> AppResult<Self> {
        let socket = open(creds, policy.handshake_timeout).await?;
        Ok(Self {
            creds: creds.clone(),
            policy,
            socket: Some(socket),
            failures: 0,
            backoff: policy.initial,
            last_message: Instant::now(),
            next_attempt: None,
            attempt: None,
        })
    }

    /// Jak dawno klient nie przysłał żadnej wiadomości. Odczyt tego, co przyszło, liczy się
    /// od nowa — także wiadomości innego typu niż zmiana fazy.
    pub fn silent_for(&self) -> Duration {
        self.last_message.elapsed()
    }

    /// Czeka na następną zmianę fazy gry; zdarzenia innych typów są pomijane.
    /// `None` — strumień wyczerpał limit ponowień gniazda; supervisor przechodzi wtedy na
    /// odpytywanie i otwiera nowy strumień w tle (to nie jest koniec klienta) [W-6].
    pub async fn next(&mut self) -> Option<LcuEvent> {
        loop {
            match self.read().await? {
                Received::Text(text) => match parse_event(&text) {
                    event @ (LcuEvent::PhaseChanged(_) | LcuEvent::LobbyChanged) => {
                        return Some(event);
                    }
                    LcuEvent::Other => {}
                },
                Received::Skipped | Received::Closed => {}
            }
        }
    }

    async fn read(&mut self) -> Option<Received> {
        loop {
            if let Some(socket) = self.socket.as_mut() {
                match socket.next().await {
                    // Pożegnanie, zerwanie i koniec strumienia: to połączenie jest martwe.
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => {
                        self.socket = None;
                        self.schedule_attempt();
                        return Some(Received::Closed);
                    }
                    Some(Ok(message)) => {
                        // Dopiero dane od klienta dowodzą, że połączenie działa: wtedy licznik prób
                        // i cisza startują od nowa.
                        self.failures = 0;
                        self.backoff = self.policy.initial;
                        self.last_message = Instant::now();
                        return Some(match message {
                            Message::Text(text) => Received::Text(text.to_string()),
                            _ => Received::Skipped,
                        });
                    }
                }
            }
            if self.failures >= self.policy.max_failures {
                return None;
            }
            self.reconnect().await;
        }
    }

    /// Zerwane gniazdo: następna próba wypada po odstępie `backoff` (pierwsza po `initial`).
    fn schedule_attempt(&mut self) {
        self.next_attempt = Some(tokio::time::Instant::now() + self.backoff);
        self.attempt = None;
    }

    /// Czeka do terminu próby i podejmuje (albo wznawia przerwany) handshake. Termin i przyszłość
    /// otwarcia zostają w strukturze, więc przerwanie przez `tokio::select!` niczego nie gubi
    /// ani nie zlicza do limitu — liczy się wyłącznie zakończona próba (także gniazdo przyjęte
    /// i zaraz zerwane). Odstęp do następnej próby rośnie ×2 do `policy.max`.
    async fn reconnect(&mut self) {
        let deadline = match self.next_attempt {
            Some(deadline) => deadline,
            None => {
                let deadline = tokio::time::Instant::now() + self.backoff;
                self.next_attempt = Some(deadline);
                deadline
            }
        };
        sleep_until(deadline).await;
        if self.attempt.is_none() {
            let creds = self.creds.clone();
            let handshake_timeout = self.policy.handshake_timeout;
            self.attempt = Some(Box::pin(
                async move { open(&creds, handshake_timeout).await },
            ));
        }
        let result = self
            .attempt
            .as_mut()
            .expect("próba otwarcia jest rozpoczęta")
            .await;
        self.attempt = None;
        self.next_attempt = None;
        self.failures += 1;
        self.backoff = self.backoff.saturating_mul(2).min(self.policy.max);
        if let Ok(socket) = result {
            self.socket = Some(socket);
            self.last_message = Instant::now();
        }
    }
}

async fn open(creds: &Credentials, handshake_timeout: Duration) -> AppResult<Socket> {
    let mut request = format!("wss://127.0.0.1:{}/", creds.port)
        .into_client_request()
        .map_err(protocol)?;
    let auth = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("riot:{}", creds.token))
    );
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&auth).map_err(protocol)?,
    );

    let connected = timeout(
        handshake_timeout,
        connect_async_tls_with_config(
            request,
            None,
            true,
            Some(Connector::Rustls(Arc::new(client_config()))),
        ),
    )
    .await
    .map_err(|_| LcuError::Transport(crate::texts::text("core.error.wsTimeout")))?
    .map_err(|error| match error {
        WsError::Http(response) if response.status() == 401 => LcuError::Unauthorized,
        error => LcuError::Transport(error.to_string()),
    })?;

    let (mut socket, _response) = connected;
    socket
        .send(Message::Text(SUBSCRIBE.into()))
        .await
        .map_err(transport)?;
    Ok(socket)
}

fn client_config() -> rustls::ClientConfig {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("obsługiwane wersje TLS")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnyServerCert {
            algorithms: provider.signature_verification_algorithms,
        }))
        .with_no_client_auth()
}

/// Klient League podpisuje się własnym certyfikatem, którego nie da się zweryfikować;
/// podpis handshake'u jest nadal sprawdzany.
#[derive(Debug)]
struct AcceptAnyServerCert {
    algorithms: rustls::crypto::WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for AcceptAnyServerCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn protocol<E: fmt::Display>(error: E) -> AppError {
    AppError::Lcu(LcuError::Protocol(error.to_string()))
}

fn transport<E: fmt::Display>(error: E) -> AppError {
    AppError::Lcu(LcuError::Transport(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_event_reads_both_envelopes() {
        let plain = r#"{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"ChampSelect"}"#;
        let named = r#"{"eventName":"OnJsonApiEvent","uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"Lobby"}"#;

        assert_eq!(
            parse_event(plain),
            LcuEvent::PhaseChanged("ChampSelect".into())
        );
        assert_eq!(parse_event(named), LcuEvent::PhaseChanged("Lobby".into()));
    }

    #[test]
    fn parse_event_reads_array_envelope() {
        // Koperta zaobserwowana u prawdziwego klienta.
        let live = r#"[8,"OnJsonApiEvent",{"data":"ChampSelect","eventType":"Update","uri":"/lol-gameflow/v1/gameflow-phase"}]"#;
        let chat =
            r#"[8,"OnJsonApiEvent",{"uri":"/lol-chat/v1/me","eventType":"Update","data":{}}]"#;

        assert_eq!(
            parse_event(live),
            LcuEvent::PhaseChanged("ChampSelect".into())
        );
        assert_eq!(parse_event(chat), LcuEvent::Other);
        assert_eq!(parse_event(""), LcuEvent::Other);
    }

    #[test]
    fn parse_event_reads_lobby_changes() {
        // Zmiana lobby (ktoś wszedł, wyszedł, lobby zniknęło) to sygnał do ponownego odczytu.
        for event_type in ["Update", "Create", "Delete"] {
            let text = format!(
                r#"[8,"OnJsonApiEvent",{{"uri":"/lol-lobby/v2/lobby","eventType":"{event_type}","data":{{}}}}]"#
            );
            assert_eq!(parse_event(&text), LcuEvent::LobbyChanged, "{event_type}");
        }
        assert_eq!(
            parse_event(r#"{"uri":"/lol-chat/v1/me","eventType":"Update","data":{}}"#),
            LcuEvent::Other
        );
    }

    #[test]
    fn parse_event_ignores_unrelated_uris() {
        assert_eq!(
            parse_event(r#"{"uri":"/lol-chat/v1/friends","eventType":"Update","data":[]}"#),
            LcuEvent::Other
        );
        assert_eq!(
            parse_event(r#"{"eventName":"OnJsonApiEvent"}"#),
            LcuEvent::Other
        );
        assert_eq!(parse_event("[5,\"OnJsonApiEvent\"]"), LcuEvent::Other);
        assert_eq!(parse_event("not json"), LcuEvent::Other);
    }

    #[test]
    fn parse_event_reads_data_as_object() {
        let session = r#"{"uri":"/lol-gameflow/v1/session","eventType":"Update","data":{"phase":"InProgress","gameData":{"gameId":1}}}"#;
        assert_eq!(
            parse_event(session),
            LcuEvent::PhaseChanged("InProgress".into())
        );
        assert_eq!(
            parse_event(r#"{"uri":"/lol-gameflow/v1/session","data":{"gameData":{}}}"#),
            LcuEvent::Other
        );
    }

    #[test]
    fn parse_event_ignores_deleted_session_or_phase() {
        // W-3: usunięcie sesji albo fazy nie jest zmianą fazy — nową fazę niesie `Update`.
        // Usunięcie lobby nadal znaczy „przeczytaj lobby od nowa”.
        for uri in [PHASE_URI, SESSION_URI] {
            let text = format!(
                r#"[8,"OnJsonApiEvent",{{"uri":"{uri}","eventType":"Delete","data":{{"phase":"ChampSelect"}}}}]"#
            );
            assert_eq!(parse_event(&text), LcuEvent::Other, "{uri}");
        }
        let phase_delete = r#"{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Delete","data":"ChampSelect"}"#;
        assert_eq!(parse_event(phase_delete), LcuEvent::Other);

        let session_update = r#"{"uri":"/lol-gameflow/v1/session","eventType":"Update","data":{"phase":"ChampSelect"}}"#;
        assert_eq!(
            parse_event(session_update),
            LcuEvent::PhaseChanged("ChampSelect".into())
        );
        let phase_update =
            r#"{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"Lobby"}"#;
        assert_eq!(
            parse_event(phase_update),
            LcuEvent::PhaseChanged("Lobby".into())
        );
        let lobby_delete =
            r#"[8,"OnJsonApiEvent",{"uri":"/lol-lobby/v2/lobby","eventType":"Delete","data":{}}]"#;
        assert_eq!(parse_event(lobby_delete), LcuEvent::LobbyChanged);
    }
}
