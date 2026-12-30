//! Serwer udający lokalne API klienta League: HTTPS z certyfikatem self-signed,
//! kontrola nagłówka `Authorization`, odpowiedzi z podanej listy tras i gniazdo WebSocket.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{self, Cursor};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::server::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

type WsSink = Arc<AsyncMutex<SplitSink<WebSocketStream<Prefixed>, Message>>>;

/// Trasy zmienne w trakcie testu: ścieżka → bajty odpowiedzi.
type Routes = Arc<AsyncMutex<HashMap<String, Vec<u8>>>>;

/// Odpowiedzi z opóźnieniem: ścieżka → (bajty odpowiedzi, opóźnienie wysłania).
type Delayed = Arc<AsyncMutex<HashMap<String, (Vec<u8>, Duration)>>>;

/// Odpowiedź liczona z celu żądania (ścieżki z zapytaniem): ścieżka → funkcja.
type Responders =
    Arc<AsyncMutex<HashMap<String, Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>>>>;

/// Jedno żądanie przyjęte przez atrapę klienta: metoda, pełny cel (ścieżka z zapytaniem)
/// i chwila nadejścia.
#[derive(Clone, Debug)]
pub struct Hit {
    pub method: String,
    pub target: String,
    pub at: Instant,
}

/// Stan serwera-atrapy dzielony przez zadania obsługi połączeń.
struct Server {
    token: String,
    routes: Routes,
    delayed: Delayed,
    responders: Responders,
    hits: Arc<Mutex<Vec<Hit>>>,
    sockets: Arc<Mutex<Vec<WsSink>>>,
    connections: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    /// Chwilowa odmowa uaktualnienia WebSocket (HTTP odpowiada dalej normalnie).
    websocket_refused: Arc<AtomicBool>,
}

pub struct MockLcu {
    pub port: u16,
    pub token: String,
    /// Żądania w kolejności nadejścia (także odrzucone — metoda, cel, czas).
    pub hits: Arc<Mutex<Vec<Hit>>>,
    server: Arc<Server>,
    stop: watch::Sender<bool>,
    serve: tokio::task::JoinHandle<()>,
}

impl MockLcu {
    /// Uruchamia serwer na wolnym porcie w bieżącym środowisku tokio; `routes`: ścieżka → bajty odpowiedzi.
    pub async fn start(routes: Vec<(String, Vec<u8>)>) -> Self {
        let port = free_port().await;
        Self::start_on(port, routes).await
    }

    /// Wiąże podany port — służy do symulowania restartu klienta na tym samym porcie.
    pub async fn start_on(port: u16, routes: Vec<(String, Vec<u8>)>) -> Self {
        let listener = bind_with_retry(port).await;
        let tls = TlsAcceptor::from(Arc::new(self_signed_tls()));
        let token = "mock-token".to_string();
        let routes: Routes = Arc::new(AsyncMutex::new(routes.into_iter().collect()));
        let delayed: Delayed = Arc::new(AsyncMutex::new(HashMap::new()));
        let hits = Arc::new(Mutex::new(Vec::new()));
        let sockets = Arc::new(Mutex::new(Vec::new()));
        let responders: Responders = Arc::new(AsyncMutex::new(HashMap::new()));
        let connections = Arc::new(Mutex::new(Vec::new()));
        let websocket_refused = Arc::new(AtomicBool::new(false));
        let (stop, stopped) = watch::channel(false);
        let server = Arc::new(Server {
            token: token.clone(),
            routes,
            delayed,
            responders,
            hits: hits.clone(),
            sockets,
            connections,
            websocket_refused,
        });

        let serve = tokio::spawn(serve(listener, tls, server.clone(), stopped));

        Self {
            port,
            token,
            hits,
            server,
            stop,
            serve,
        }
    }

    /// Ustawia (lub podmienia) odpowiedź ścieżki.
    pub async fn set(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.server
            .routes
            .lock()
            .await
            .insert(path.to_string(), body.into());
    }

    /// Ustawia odpowiedź ścieżki wysyłaną dopiero po `delay` — asynchronicznie, więc nie blokuje
    /// runtime'u testu, a nagłówek żądania trafia do listy od razu (do sprawdzania spóźnionych
    /// odczytów [W-4, W-13]).
    pub async fn set_delayed(&self, path: &str, body: impl Into<Vec<u8>>, delay: Duration) {
        self.server
            .delayed
            .lock()
            .await
            .insert(path.to_string(), (body.into(), delay));
    }

    /// Odpowiada na ścieżkę funkcją pełnego celu żądania (np. strony indeksu wg `begIndex`);
    /// `None` oznacza 404. Funkcja ma pierwszeństwo przed odpowiedzią z [`Self::set`].
    pub async fn respond_with(
        &self,
        path: &str,
        responder: impl Fn(&str) -> Option<Vec<u8>> + Send + Sync + 'static,
    ) {
        self.server
            .responders
            .lock()
            .await
            .insert(path.to_string(), Arc::new(responder));
    }

    /// Usuwa ścieżkę — klient odpowiada wtedy 404.
    pub async fn remove(&self, path: &str) {
        self.server.routes.lock().await.remove(path);
    }

    /// Chwilowa odmowa uaktualnienia WebSocket (`503`): HTTP odpowiada dalej normalnie,
    /// a próba upgrade'u (jak każda inna) trafia do listy żądań.
    pub fn set_websocket_refused(&self, refused: bool) {
        self.server
            .websocket_refused
            .store(refused, Ordering::Relaxed);
    }

    /// Zmienia fazę gry: podmienia odpowiedź `/lol-gameflow/v1/gameflow-phase`
    /// i — jak prawdziwy klient — ogłasza zmianę przez WebSocket.
    pub async fn set_phase(&self, phase: &str) {
        self.set_phase_quiet(phase).await;
        self.send(&format!(
            r#"{{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"{phase}"}}"#
        ))
        .await;
    }

    /// Zmienia tylko odpowiedź o fazę, bez zdarzenia w gnieździe — jak klient, który zmienił fazę,
    /// a jego strumień zdarzeń milczy albo zgubił wiadomość.
    pub async fn set_phase_quiet(&self, phase: &str) {
        self.set("/lol-gameflow/v1/gameflow-phase", format!("\"{phase}\""))
            .await;
    }

    /// Uchwyt do wysyłania wiadomości do gniazd — do zadań w tle testu.
    pub fn sender(&self) -> MockSender {
        MockSender {
            sockets: Arc::clone(&self.server.sockets),
        }
    }

    /// Wszystkie żądania w kolejności nadejścia (metoda, cel, czas).
    pub fn hit_log(&self) -> Vec<Hit> {
        self.hits.lock().expect("lista żądań").clone()
    }

    /// Cele (ścieżki z zapytaniem) kolejnych żądań, bez metody.
    pub fn targets(&self) -> Vec<String> {
        self.hit_log().into_iter().map(|hit| hit.target).collect()
    }

    /// Metody kolejnych żądań.
    pub fn methods(&self) -> Vec<String> {
        self.hit_log().into_iter().map(|hit| hit.method).collect()
    }

    /// Liczba żądań, których cel zaczyna się od `prefix`.
    pub fn hit_count(&self, prefix: &str) -> usize {
        self.hits
            .lock()
            .expect("lista żądań")
            .iter()
            .filter(|hit| hit.target.starts_with(prefix))
            .count()
    }

    /// Łączna liczba żądań do klienta-atrapy.
    pub fn hit_total(&self) -> usize {
        self.hits.lock().expect("lista żądań").len()
    }

    /// Czeka, aż jakiś klient połączy się przez WebSocket.
    pub async fn wait_for_socket(&self) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while self.server.sockets.lock().expect("gniazda").is_empty() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "brak połączenia WebSocket"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Wysyła wiadomość tekstową do wszystkich podłączonych gniazd.
    pub async fn send(&self, text: &str) {
        send_to_sockets(&self.server.sockets, Message::Text(text.into())).await;
    }

    /// Zrywa wszystkie podłączone gniazda, ale nadal nasłuchuje — jak klient, który przyjmuje
    /// połączenie i zaraz je odcina.
    pub async fn drop_sockets(&self) {
        let sinks: Vec<WsSink> = std::mem::take(&mut *self.server.sockets.lock().expect("gniazda"));
        for sink in sinks {
            let _ = sink.lock().await.close().await;
        }
    }

    /// Zamyka gniazda i przestaje nasłuchiwać — jak zakończony klient League. Po powrocie port
    /// odrzuca nowe połączenia, a wszystkie dotychczasowe (także przyjęte w trakcie zamykania)
    /// są zerwane.
    pub async fn stop(self) {
        self.stop.send_replace(true);
        // Listener należy do zadania `serve`: czekamy na jego koniec, żeby port był zwolniony
        // jeszcze przed powrotem z `stop()`.
        let _ = self.serve.await;
        // Gniazda dołączone w trakcie zamykania też dostają `Close`.
        send_to_sockets(&self.server.sockets, Message::Close(None)).await;
        // Zerwij wszystkie przyjęte połączenia, także te w trakcie TLS albo obsługi żądania.
        let connections: Vec<_> =
            std::mem::take(&mut *self.server.connections.lock().expect("połączenia"));
        for connection in connections {
            connection.abort();
            let _ = connection.await;
        }
        self.server.sockets.lock().expect("gniazda").clear();
    }
}

/// Wysyła wiadomość do wszystkich podłączonych gniazd serwera-atrapy.
async fn send_to_sockets(sockets: &Mutex<Vec<WsSink>>, message: Message) {
    let sinks = sockets.lock().expect("gniazda").clone();
    for sink in sinks {
        let _ = sink.lock().await.send(message.clone()).await;
    }
}

/// Wysyła wiadomości tekstowe do wszystkich podłączonych gniazd serwera-atrapy.
#[derive(Clone)]
pub struct MockSender {
    sockets: Arc<Mutex<Vec<WsSink>>>,
}

impl MockSender {
    pub async fn send(&self, text: &str) {
        send_to_sockets(&self.sockets, Message::Text(text.into())).await;
    }
}

/// Wiąże port, odczekując do 3 s, gdy poprzedni serwer właśnie zwalnia połączenia.
async fn bind_with_retry(port: u16) -> TcpListener {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => return listener,
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(error) => panic!("port {port}: {error}"),
        }
    }
}

/// Port, którego nikt właśnie teraz nie nasłuchuje.
pub async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("wolny port");
    listener.local_addr().expect("adres lokalny").port()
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
    server: Arc<Server>,
    mut stopped: watch::Receiver<bool>,
) {
    loop {
        let stream = tokio::select! {
            biased;
            _ = stopped.changed() => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => stream,
                Err(_) => continue,
            },
        };
        let (tls_conn, server_conn, mut stopped_conn) =
            (tls.clone(), server.clone(), stopped.clone());
        let connection = tokio::spawn(async move {
            if let Ok(stream) = tls_conn.accept(stream).await {
                let _ = handle(stream, &server_conn, &mut stopped_conn).await;
            }
        });
        server
            .connections
            .lock()
            .expect("połączenia")
            .push(connection);
    }
}

/// Obsługa jednego żądania: atrapa przyjmuje wyłącznie `GET` i uaktualnienie WebSocket
/// (aplikacja tylko czyta klienta League) — każdą inną metodę odrzuca `405`.
async fn handle(
    mut stream: TlsStream<TcpStream>,
    server: &Server,
    stopped: &mut watch::Receiver<bool>,
) -> io::Result<()> {
    let head = read_head(&mut stream).await?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();
    let path = target.split('?').next().unwrap_or_default().to_string();
    let headers: Vec<&str> = lines.collect();
    let expected = format!(
        "authorization: basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("riot:{}", server.token))
    );
    let authorized = headers
        .iter()
        .any(|line| line.eq_ignore_ascii_case(&expected));
    let upgrade = headers
        .iter()
        .any(|line| line.eq_ignore_ascii_case("upgrade: websocket"));

    server.hits.lock().expect("lista żądań").push(Hit {
        method: method.clone(),
        target: target.clone(),
        at: Instant::now(),
    });

    // Aplikacja czyta klienta wyłącznie żądaniami `GET` i subskrypcją WebSocket
    // [design §11, CONTRIBUTING]: zapis odmawiany, a próba zostaje w rejestrze żądań.
    if method != "GET" {
        return respond(
            &mut stream,
            "405 Method Not Allowed",
            br#"{"errorCode":"RPC_ERROR","httpStatus":405,"message":"Method not allowed"}"#,
        )
        .await;
    }

    if upgrade {
        return if !authorized {
            respond(&mut stream, "401 Unauthorized", br#""Unauthorized""#).await
        } else if server.websocket_refused.load(Ordering::Relaxed) {
            respond(
                &mut stream,
                "503 Service Unavailable",
                br#"{"errorCode":"UNAVAILABLE","httpStatus":503,"message":"Service unavailable"}"#,
            )
            .await
        } else {
            accept_websocket(stream, head, &server.sockets, stopped.clone()).await
        };
    }

    if !authorized {
        return respond(&mut stream, "401 Unauthorized", br#""Unauthorized""#).await;
    }
    let delayed = server.delayed.lock().await.get(&path).cloned();
    if let Some((body, delay)) = delayed {
        tokio::time::sleep(delay).await;
        return respond(&mut stream, "200 OK", &body).await;
    }
    if let Some(body) = server
        .responders
        .lock()
        .await
        .get(&path)
        .and_then(|responder| responder(&target))
    {
        return respond(&mut stream, "200 OK", &body).await;
    }
    let routes = server.routes.lock().await;
    match routes.get(&path) {
        Some(body) => respond(&mut stream, "200 OK", body).await,
        None => respond(&mut stream, "404 Not Found", br#""Not found""#).await,
    }
}

async fn respond(stream: &mut TlsStream<TcpStream>, status: &str, body: &[u8]) -> io::Result<()> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    stream.write_all(&response).await?;
    stream.shutdown().await
}

/// Przejmuje uaktualnienie do WebSocket; przeczytany już nagłówek żądania jest oddawany handshake'owi.
async fn accept_websocket(
    stream: TlsStream<TcpStream>,
    head: String,
    sockets: &Mutex<Vec<WsSink>>,
    mut stopped: watch::Receiver<bool>,
) -> io::Result<()> {
    let prefixed = Prefixed {
        head: Cursor::new(head.into_bytes()),
        inner: stream,
    };
    let Ok(socket) = tokio_tungstenite::accept_async(prefixed).await else {
        return Ok(());
    };
    let (sink, mut incoming) = socket.split();
    let sink: WsSink = Arc::new(AsyncMutex::new(sink));
    sockets.lock().expect("gniazda").push(sink.clone());

    loop {
        tokio::select! {
            _ = stopped.changed() => break,
            message = incoming.next() => match message {
                Some(Ok(message)) if !message.is_close() => {}
                _ => break,
            },
        }
    }
    drop(incoming);
    sockets
        .lock()
        .expect("gniazda")
        .retain(|other| !Arc::ptr_eq(other, &sink));
    Ok(())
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

/// Strumień, który najpierw oddaje zapamiętany nagłówek, a potem czyta z gniazda.
struct Prefixed {
    head: Cursor<Vec<u8>>,
    inner: TlsStream<TcpStream>,
}

impl AsyncRead for Prefixed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let position = self.head.position() as usize;
        let remaining = &self.head.get_ref()[position..];
        if !remaining.is_empty() {
            let length = remaining.len().min(buf.remaining());
            buf.put_slice(&remaining[..length]);
            self.head.set_position((position + length) as u64);
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for Prefixed {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
