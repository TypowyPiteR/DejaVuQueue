//! Źródło danych o kliencie League dla supervisora: prawdziwy klient (`LiveSource`)
//! albo symulator trybu demo. Wszystkie operacje są tylko do odczytu.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::error::AppResult;
use crate::journal;
use crate::lcu::finder::Credentials;
use crate::lcu::http::LcuClient;
use crate::lcu::raw::{
    ChampSelectSession, CurrentSummoner, FullMatch, GameflowSession, Lobby, MatchIndex, QueueInfo,
    Summoner,
};
use crate::lcu::ws::{EventStream, LcuEvent, ReconnectPolicy, WS_PHASE_EVENTS};

/// Strumień zmian fazy gry; `None`, gdy strumień się skończył.
pub trait EventFeed: Send {
    fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<LcuEvent>> + Send + '_>>;

    /// Jak dawno źródło nie dostało żadnej wiadomości od klienta; `None`, gdy źródło tego nie wie.
    fn silent_for(&self) -> Option<Duration> {
        None
    }
}

impl EventFeed for EventStream {
    fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<LcuEvent>> + Send + '_>> {
        Box::pin(EventStream::next(self))
    }

    fn silent_for(&self) -> Option<Duration> {
        Some(EventStream::silent_for(self))
    }
}

/// To, czego supervisor potrzebuje od klienta League.
pub trait Source: Send + Sync + Sized + 'static {
    /// Łączy się z klientem; `want_events = false` rezygnuje z gniazda zdarzeń (tryb odpytywania).
    /// Drugi element to strumień zdarzeń — `None`, gdy gniazdo jest nieosiągalne.
    fn open(
        creds: &Credentials,
        reconnect: ReconnectPolicy,
        want_events: bool,
    ) -> impl Future<Output = AppResult<(Self, Option<Box<dyn EventFeed>>)>> + Send;

    /// Otwiera nowy strumień zdarzeń dla już połączonego klienta — po tym, jak poprzedni się
    /// skończył albo gdy pierwsze otwarcie gniazda się nie udało [W-1, W-6].
    fn open_events(
        &self,
        reconnect: ReconnectPolicy,
    ) -> impl Future<Output = AppResult<Box<dyn EventFeed>>> + Send;

    /// Kopia bez gniazda zdarzeń do zadań w tle (odpytywanie statystyk).
    fn for_background(&self) -> AppResult<Self>;

    fn phase(&self) -> impl Future<Output = AppResult<String>> + Send;

    fn session(&self) -> impl Future<Output = AppResult<GameflowSession>> + Send;

    /// Sesja wyboru postaci; `None`, gdy jej nie ma. W ARAMie sesja gameflow nie istnieje
    /// [zgłoszenie 19] i skład jest tylko tutaj.
    fn champ_select(&self) -> impl Future<Output = AppResult<Option<ChampSelectSession>>> + Send;

    /// Osoby w lobby klienta; `LcuError::NotFound`, gdy lobby nie istnieje.
    fn lobby(&self) -> impl Future<Output = AppResult<Lobby>> + Send;

    fn current_summoner(&self) -> impl Future<Output = AppResult<CurrentSummoner>> + Send;

    fn summoner(&self, summoner_id: u64) -> impl Future<Output = AppResult<Summoner>> + Send;

    fn full_match(&self, game_id: i64) -> impl Future<Output = AppResult<FullMatch>> + Send;

    /// Strona indeksu historii konta — mecze od najnowszego; import i uzupełnianie braków.
    fn match_index(&self, beg: u32, end: u32)
    -> impl Future<Output = AppResult<MatchIndex>> + Send;

    /// Kolejki z opisami — nazwa trybu meczu, którego nie widziała sesja.
    fn queues(&self) -> impl Future<Output = AppResult<Vec<QueueInfo>>> + Send;
}

/// Prawdziwy klient League: HTTP pod `127.0.0.1` i jego gniazdo zdarzeń.
pub struct LiveSource {
    http: LcuClient,
    creds: Credentials,
}

impl Source for LiveSource {
    async fn open(
        creds: &Credentials,
        reconnect: ReconnectPolicy,
        want_events: bool,
    ) -> AppResult<(Self, Option<Box<dyn EventFeed>>)> {
        let http = LcuClient::new(creds)?;
        let events: Option<Box<dyn EventFeed>> = if want_events && WS_PHASE_EVENTS {
            match EventStream::connect_with_policy(creds, reconnect).await {
                Ok(stream) => Some(Box::new(stream)),
                Err(error) => {
                    // Gniazdo nie wyszło: dziennik ma powiedzieć dlaczego (sam rodzaj błędu,
                    // bez tokenu i poświadczeń). Supervisor spróbuje otworzyć strumień w tle.
                    journal::log("stream", format!("connect-failed kind={}", error.kind()));
                    None
                }
            }
        } else {
            None
        };
        Ok((
            Self {
                http,
                creds: creds.clone(),
            },
            events,
        ))
    }

    async fn open_events(&self, reconnect: ReconnectPolicy) -> AppResult<Box<dyn EventFeed>> {
        let stream = EventStream::connect_with_policy(&self.creds, reconnect).await?;
        Ok(Box::new(stream))
    }

    fn for_background(&self) -> AppResult<Self> {
        Ok(Self {
            http: LcuClient::new(&self.creds)?,
            creds: self.creds.clone(),
        })
    }

    async fn phase(&self) -> AppResult<String> {
        self.http.phase().await
    }

    async fn session(&self) -> AppResult<GameflowSession> {
        self.http.session().await
    }

    async fn champ_select(&self) -> AppResult<Option<ChampSelectSession>> {
        self.http.champ_select().await
    }

    async fn lobby(&self) -> AppResult<Lobby> {
        self.http.lobby().await
    }

    async fn current_summoner(&self) -> AppResult<CurrentSummoner> {
        self.http.current_summoner().await
    }

    async fn summoner(&self, summoner_id: u64) -> AppResult<Summoner> {
        self.http.summoner(summoner_id).await
    }

    async fn full_match(&self, game_id: i64) -> AppResult<FullMatch> {
        self.http.full_match(game_id).await
    }

    async fn match_index(&self, beg: u32, end: u32) -> AppResult<MatchIndex> {
        self.http.match_index(beg, end).await
    }

    async fn queues(&self) -> AppResult<Vec<QueueInfo>> {
        self.http.queues().await
    }
}
