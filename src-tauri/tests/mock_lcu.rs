//! Serwer udający lokalne API klienta League: HTTPS z certyfikatem self-signed,
//! kontrola nagłówka `Authorization` i odpowiedzi z podanej listy tras.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

use base64::Engine;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::server::TlsStream;

pub struct MockLcu {
    pub port: u16,
    pub token: String,
    /// Pełne cele żądań (ścieżka z zapytaniem) w kolejności nadejścia.
    pub hits: Arc<Mutex<Vec<String>>>,
}

impl MockLcu {
    /// Uruchamia serwer na wolnym porcie w bieżącym środowisku tokio; `routes`: ścieżka → bajty odpowiedzi.
    pub async fn start(routes: Vec<(String, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("wolny port");
        let port = listener.local_addr().expect("adres lokalny").port();
        let tls = TlsAcceptor::from(Arc::new(self_signed_tls()));
        let token = "mock-token".to_string();
        let routes: HashMap<String, Vec<u8>> = routes.into_iter().collect();
        let hits = Arc::new(Mutex::new(Vec::new()));

        tokio::spawn(serve(
            listener,
            tls,
            token.clone(),
            Arc::new(routes),
            hits.clone(),
        ));

        Self { port, token, hits }
    }
}

fn self_signed_tls() -> ServerConfig {
    let certified = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()])
        .expect("certyfikat self-signed");
    let key = PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der());
    ServerConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("wersje TLS")
    .with_no_client_auth()
    .with_single_cert(
        vec![certified.cert.der().clone()],
        PrivateKeyDer::Pkcs8(key),
    )
    .expect("konfiguracja TLS")
}

async fn serve(
    listener: TcpListener,
    tls: TlsAcceptor,
    token: String,
    routes: Arc<HashMap<String, Vec<u8>>>,
    hits: Arc<Mutex<Vec<String>>>,
) {
    while let Ok((stream, _)) = listener.accept().await {
        let (tls, token, routes, hits) = (tls.clone(), token.clone(), routes.clone(), hits.clone());
        tokio::spawn(async move {
            if let Ok(stream) = tls.accept(stream).await {
                let _ = handle(stream, &token, &routes, &hits).await;
            }
        });
    }
}

async fn handle(
    mut stream: TlsStream<TcpStream>,
    token: &str,
    routes: &HashMap<String, Vec<u8>>,
    hits: &Mutex<Vec<String>>,
) -> io::Result<()> {
    let head = read_head(&mut stream).await?;
    let mut lines = head.split("\r\n");
    let target = lines
        .next()
        .unwrap_or_default()
        .split(' ')
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let path = target.split('?').next().unwrap_or_default().to_string();
    let expected = format!(
        "authorization: basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("riot:{token}"))
    );
    let authorized = lines.any(|line| line.eq_ignore_ascii_case(&expected));

    hits.lock().expect("lista żądań").push(target);

    let (status, body): (&str, &[u8]) = match routes.get(&path) {
        _ if !authorized => ("401 Unauthorized", br#""Unauthorized""#),
        Some(body) => ("200 OK", body.as_slice()),
        None => ("404 Not Found", br#""Not found""#),
    };
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    stream.write_all(&response).await?;
    stream.shutdown().await
}

/// Czyta nagłówek żądania do pustej linii.
async fn read_head(stream: &mut TlsStream<TcpStream>) -> io::Result<String> {
    let mut head = Vec::new();
    let mut chunk = [0u8; 4096];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 64 * 1024 {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        head.extend_from_slice(&chunk[..read]);
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}
