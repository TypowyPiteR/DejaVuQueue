//! Strumień zdarzeń klienta League, testowany na serwerze udającym klienta.

mod common;

use std::time::{Duration, Instant};

use common::{MockLcu, free_port};
use dejavu_queue_lib::error::{AppError, LcuError};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::ws::{EventStream, LcuEvent, ReconnectPolicy, connect};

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

/// W-6: przerwanie `next()` przez `tokio::select!` (krótkie tyknięcie) nie może liczyć prób ani
/// gubić terminu ponowienia. Po powrocie klienta na tym samym porcie strumień ma odczekać odstęp
/// i połączyć się ponownie, a potem oddać zdarzenie fazy.
#[tokio::test]
async fn a_cancelled_next_does_not_use_up_reconnect_attempts() {
    let port = free_port().await;
    let mock = MockLcu::start_on(port, vec![]).await;
    let policy = ReconnectPolicy {
        // Odstęp wyraźnie dłuższy niż tyknięcie selecta: każde oczekiwanie zostanie przerwane.
        initial: Duration::from_millis(120),
        max: Duration::from_millis(200),
        max_failures: 2,
        handshake_timeout: Duration::from_millis(500),
    };
    let mut stream = EventStream::connect_with_policy(&creds(&mock), policy)
        .await
        .expect("połączenie");
    mock.wait_for_socket().await;
    mock.send(&phase("ChampSelect")).await;
    assert_eq!(
        stream.next().await,
        Some(LcuEvent::PhaseChanged("ChampSelect".into()))
    );

    // Klient znika i wraca na tym samym porcie; do podłączonych gniazd wysyła zdarzenie.
    mock.stop().await;
    let restarted = MockLcu::start_on(port, vec![]).await;
    let sender = restarted.sender();
    let chatter = tokio::spawn(async move {
        loop {
            sender.send(&phase("Lobby")).await;
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    });

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let event = loop {
        assert!(
            tokio::time::Instant::now() < deadline,
            "strumień nie wrócił do zdarzeń po restarcie klienta"
        );
        tokio::select! {
            event = stream.next() => break event,
            _ = tokio::time::sleep(Duration::from_millis(10)) => {}
        }
    };
    chatter.abort();
    assert_eq!(event, Some(LcuEvent::PhaseChanged("Lobby".into())));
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
            handshake_timeout: Duration::from_millis(500),
        },
    )
    .await
    .expect("połączenie");
    mock.wait_for_socket().await;

    mock.stop().await;

    assert_eq!(stream.next().await, None);
}

/// Zamrożony klient: przyjmuje połączenie i trzyma je otwarte, ale nic nie odpowiada.
fn frozen_listener(listener: tokio::net::TcpListener) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            held.push(socket);
        }
    })
}

async fn bind_after_stop(port: u16) -> tokio::net::TcpListener {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => return listener,
            Err(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(error) => panic!("port {port}: {error}"),
        }
    }
}

fn short_policy(max_failures: u32) -> ReconnectPolicy {
    ReconnectPolicy {
        initial: Duration::from_millis(50),
        max: Duration::from_millis(100),
        max_failures,
        handshake_timeout: Duration::from_millis(100),
    }
}

/// Zamrożony klient (port przyjmuje połączenie, ale nic nie odpowiada — handshake TLS czeka):
/// otwarcie strumienia kończy się błędem transportu po `handshake_timeout` z polityki (tu 100 ms),
/// a nie po stałych 5 s.
#[tokio::test]
async fn a_frozen_client_times_out_the_first_handshake_after_the_policy_timeout() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("nasłuch");
    let port = listener.local_addr().expect("adres").port();
    let hold = frozen_listener(listener);
    let creds = Credentials {
        port,
        token: "mock-token".into(),
    };

    let started = Instant::now();
    let error = EventStream::connect_with_policy(&creds, short_policy(2))
        .await
        .err()
        .expect("zamrożony klient nie może otworzyć strumienia");
    let elapsed = started.elapsed();
    hold.abort();

    assert!(
        matches!(error, AppError::Lcu(LcuError::Transport(_))),
        "błąd nie jest błędem transportu: {error:?}"
    );
    assert!(
        elapsed >= Duration::from_millis(50),
        "handshake zakończył się zbyt szybko ({elapsed:?}) — to nie jest oczekiwanie na limit polityki"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "handshake trwał {elapsed:?} — limit polityki (100 ms) nie został użyty, a stałe 5 s"
    );
}

#[tokio::test]
async fn a_reconnect_uses_the_policy_handshake_timeout() {
    let port = free_port().await;
    let mock = MockLcu::start_on(port, vec![]).await;
    let mut stream = EventStream::connect_with_policy(&creds(&mock), short_policy(1))
        .await
        .expect("połączenie");
    mock.wait_for_socket().await;

    // Klient znika; na jego porcie zostaje zamrożony serwer: TCP przyjęty, TLS milczy.
    mock.stop().await;
    let listener = bind_after_stop(port).await;
    let hold = frozen_listener(listener);

    let started = Instant::now();
    let event = stream.next().await;
    let elapsed = started.elapsed();
    hold.abort();

    assert_eq!(
        event, None,
        "po wyczerpaniu prób strumień ma się skończyć bez zdarzenia"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "ponowne połączenie trwało {elapsed:?} — limit polityki (100 ms) nie został użyty"
    );
}
