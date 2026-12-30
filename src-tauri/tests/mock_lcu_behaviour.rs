//! Zachowanie samej atrapy klienta League: przyjmuje wyłącznie `GET` i uaktualnienie WebSocket,
//! a `stop()` zamyka port od razu i zrywa otwarte połączenia.

mod common;

use std::time::Duration;

use common::MockLcu;
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::ws::{LcuEvent, connect};

const PHASE_PATH: &str = "/lol-gameflow/v1/gameflow-phase";

/// Aplikacja tylko czyta klienta League: `GET` przechodzi, zapisowe metody są odrzucane
/// i trafiają do rejestru żądań z metodą, a subskrypcja WebSocket działa.
#[tokio::test]
async fn only_get_requests_and_websocket_upgrade_reach_the_client() {
    let mock = MockLcu::start(vec![(PHASE_PATH.to_string(), br#""Lobby""#.to_vec())]).await;
    let http = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .expect("klient HTTP");
    let url = format!("https://127.0.0.1:{}{}", mock.port, PHASE_PATH);

    let response = http
        .get(&url)
        .basic_auth("riot", Some(&mock.token))
        .send()
        .await
        .expect("GET do atrapy");
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(mock.targets(), [PHASE_PATH]);
    assert_eq!(mock.methods(), ["GET"]);

    for method in [
        reqwest::Method::POST,
        reqwest::Method::PUT,
        reqwest::Method::DELETE,
    ] {
        let response = http
            .request(method.clone(), &url)
            .basic_auth("riot", Some(&mock.token))
            .send()
            .await
            .expect("żądanie zapisowe do atrapy");
        assert_eq!(
            response.status(),
            reqwest::StatusCode::METHOD_NOT_ALLOWED,
            "atrapa przyjęła {method}"
        );
    }
    // Próba zapisu zostaje w rejestrze razem z metodą — regresja nie przejdzie niezauważona.
    assert_eq!(
        mock.hit_log()
            .into_iter()
            .map(|hit| hit.method)
            .collect::<Vec<_>>(),
        ["GET", "POST", "PUT", "DELETE"]
    );

    let creds = Credentials {
        port: mock.port,
        token: mock.token.clone(),
    };
    let mut stream = connect(&creds).await.expect("gniazdo");
    mock.wait_for_socket().await;
    mock.send(&format!(
        r#"{{"uri":"{PHASE_PATH}","eventType":"Update","data":"ChampSelect"}}"#
    ))
    .await;
    assert_eq!(
        stream.next().await,
        Some(LcuEvent::PhaseChanged("ChampSelect".into()))
    );
    // Uaktualnienie WebSocket poszło jako `GET` na `/`.
    let upgrade = mock.hit_log().pop().expect("żądanie uaktualnienia");
    assert_eq!(
        (upgrade.method.as_str(), upgrade.target.as_str()),
        ("GET", "/")
    );
}

/// `stop()` zamyka port od razu: nowe połączenie jest odrzucane, a wcześniej otwarte zostaje
/// zamknięte — bez czekania na sprawdzenie zadania serwera przez scheduler.
#[tokio::test]
async fn stop_closes_the_port_and_open_connections_at_once() {
    use tokio::io::AsyncReadExt;

    let mock = MockLcu::start(vec![]).await;
    let port = mock.port;
    let mut open = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("połączenie z atrapą");
    // Daj serwerowi chwilę na przyjęcie połączenia i rozpoczęcie obsługi.
    tokio::time::sleep(Duration::from_millis(20)).await;

    mock.stop().await;

    // Windows odmawia połączenia do zamkniętego portu po ~2 s (retransmisja SYN), więc limit
    // jest z zapasem; związany port przyjmowałby połączenie od razu.
    let refused = tokio::time::timeout(
        Duration::from_secs(4),
        tokio::net::TcpStream::connect(("127.0.0.1", port)),
    )
    .await;
    match refused {
        Ok(Ok(_)) => panic!("port atrapy przyjmuje połączenia po stop()"),
        Ok(Err(_)) => {}
        Err(_) => panic!("połączenie do portu atrapy trwało ponad 4 s po stop()"),
    }

    let mut byte = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(2), open.read(&mut byte)).await;
    match read {
        Ok(Ok(0)) | Ok(Err(_)) => {}
        Ok(Ok(_)) => panic!("po stop() przyszły dane na wcześniejsze połączenie"),
        Err(_) => panic!("wcześniejsze połączenie nie zostało zamknięte w 2 s"),
    }
}
