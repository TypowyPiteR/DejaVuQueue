//! Strumień zdarzeń klienta League, testowany na serwerze udającym klienta.

#[path = "mock_lcu.rs"]
mod mock_lcu;

use std::time::Duration;

use dejavu_queue_lib::error::{AppError, LcuError};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::ws::{EventStream, LcuEvent, ReconnectPolicy, connect};
use mock_lcu::{MockLcu, free_port};

fn creds(mock: &MockLcu) -> Credentials {
    Credentials {
        port: mock.port,
        token: mock.token.clone(),
    }
}

fn phase(name: &str) -> String {
    format!(r#"{{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"{name}"}}"#)
}

#[tokio::test]
async fn stream_yields_phase_events_from_mock() {
    let mock = MockLcu::start(vec![]).await;
    let mut stream = connect(&creds(&mock)).await.expect("połączenie");
    mock.wait_for_socket().await;

    mock.send(r#"{"uri":"/lol-chat/v1/friends","eventType":"Update","data":[]}"#)
        .await;
    mock.send(&phase("ChampSelect")).await;
    mock.send(&phase("Lobby")).await;

    assert_eq!(
        stream.next().await,
        Some(LcuEvent::PhaseChanged("ChampSelect".into()))
    );
    assert_eq!(
        stream.next().await,
        Some(LcuEvent::PhaseChanged("Lobby".into()))
    );
}

#[tokio::test]
async fn stream_reconnects_after_mock_restarts() {
    let port = free_port().await;
    let mock = MockLcu::start_on(port, vec![]).await;
    let mut stream = connect(&creds(&mock)).await.expect("połączenie");
    mock.wait_for_socket().await;
    mock.send(&phase("ChampSelect")).await;
    assert_eq!(
        stream.next().await,
        Some(LcuEvent::PhaseChanged("ChampSelect".into()))
    );

    mock.stop().await;
    let restarted = MockLcu::start_on(port, vec![]).await;

    let next = tokio::spawn(async move { stream.next().await });
    restarted.wait_for_socket().await;
    restarted.send(&phase("Lobby")).await;

    assert_eq!(
        next.await.expect("zadanie"),
        Some(LcuEvent::PhaseChanged("Lobby".into()))
    );
}

#[tokio::test]
async fn wrong_token_is_unauthorized_at_handshake() {
    let mock = MockLcu::start(vec![]).await;

    let error = match connect(&Credentials {
        port: mock.port,
        token: "zly-token".into(),
    })
    .await
    {
        Err(error) => error,
        Ok(_) => panic!("błędny token powinien zostać odrzucony"),
    };

    assert!(matches!(error, AppError::Lcu(LcuError::Unauthorized)));
}

#[tokio::test]
async fn the_stream_tells_how_long_the_client_has_been_silent() {
    use std::time::Instant;

    let mock = MockLcu::start(vec![]).await;
    let mut stream = connect(&creds(&mock)).await.expect("połączenie");
    mock.wait_for_socket().await;

    // Klient nic nie wysyła: cisza liczy się od połączenia.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(stream.silent_for() >= Duration::from_millis(140));

    // Każda wiadomość klienta — także zdarzenie innego typu — przerywa ciszę, gdy tylko strumień
    // ją przeczyta; samego zdarzenia strumień nie podaje.
    mock.send(r#"{"uri":"/lol-chat/v1/friends","eventType":"Update","data":[]}"#)
        .await;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(5)) => {}
            event = stream.next() => panic!("zdarzenie innego typu nie może wyjść ze strumienia: {event:?}"),
        }
        if stream.silent_for() < Duration::from_millis(50) {
            break;
        }
        assert!(Instant::now() < deadline, "cisza nie liczy się od nowa");
    }
}

#[tokio::test]
async fn vanished_client_ends_the_stream() {
    let port = free_port().await;
    let mock = MockLcu::start_on(port, vec![]).await;
    let mut stream = EventStream::connect_with_policy(
        &creds(&mock),
        ReconnectPolicy {
            initial: Duration::from_millis(20),
            max: Duration::from_millis(50),
            max_failures: 1,
        },
    )
    .await
    .expect("połączenie");
    mock.wait_for_socket().await;

    mock.stop().await;

    assert_eq!(stream.next().await, None);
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
