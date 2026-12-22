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
