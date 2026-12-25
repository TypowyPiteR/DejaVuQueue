//! Typowane endpointy klienta League — tylko odczyt (GET).

use crate::error::AppResult;

use super::http::LcuClient;
use super::raw::{
    CurrentSummoner, FullMatch, GameflowSession, Lobby, MatchIndex, QueueInfo, Summoner,
};

impl LcuClient {
    /// Aktualna faza, np. `Lobby`, `ChampSelect`, `InProgress`, `EndOfGame`, `None`.
    pub async fn phase(&self) -> AppResult<String> {
        self.get_json("/lol-gameflow/v1/gameflow-phase").await
    }

    pub async fn session(&self) -> AppResult<GameflowSession> {
        self.get_json("/lol-gameflow/v1/session").await
    }

    /// Osoby, które są teraz w lobby klienta; `NotFound`, gdy lobby nie istnieje.
    /// Z odpowiedzi czytane są tylko pola opisane w [`Lobby`] — reszta (w tym poświadczenia czatu)
    /// jest pomijana.
    pub async fn lobby(&self) -> AppResult<Lobby> {
        self.get_json("/lol-lobby/v2/lobby").await
    }

    pub async fn current_summoner(&self) -> AppResult<CurrentSummoner> {
        self.get_json("/lol-summoner/v1/current-summoner").await
    }

    pub async fn summoner(&self, summoner_id: u64) -> AppResult<Summoner> {
        self.get_json(&format!("/lol-summoner/v1/summoners/{summoner_id}"))
            .await
    }

    /// Mecze konta od najnowszego; `beg` i `end` to indeksy z listy `[beg, end)`.
    pub async fn match_index(&self, beg: u32, end: u32) -> AppResult<MatchIndex> {
        self.get_json(&format!(
            "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex={beg}&endIndex={end}"
        ))
        .await
    }

    pub async fn full_match(&self, game_id: i64) -> AppResult<FullMatch> {
        self.get_json(&format!("/lol-match-history/v1/games/{game_id}"))
            .await
    }

    pub async fn queues(&self) -> AppResult<Vec<QueueInfo>> {
        self.get_json("/lol-game-queues/v1/queues").await
    }
}
