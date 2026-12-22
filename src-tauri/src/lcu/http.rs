//! Klient HTTP lokalnego API klienta League (LCU): `https://127.0.0.1:<port>`, Basic `riot:<token>`.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::redirect::Policy;
use serde::de::DeserializeOwned;

use crate::error::{AppError, AppResult, LcuError};

use super::finder::Credentials;

const TIMEOUT: Duration = Duration::from_secs(5);

/// Klient rozmawia tylko z `127.0.0.1`: adres składa się z portu klienta gry,
/// a przekierowania są wyłączone, więc akceptacja jego certyfikatu self-signed niczego nie otwiera.
/// Nie implementuje `Debug` — nie chce wyciekać tokenem.
#[derive(Clone)]
pub struct LcuClient {
    base: String,
    token: String,
    http: reqwest::Client,
}

impl LcuClient {
    pub fn new(creds: &Credentials) -> AppResult<Self> {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(Policy::none())
            .danger_accept_invalid_certs(true)
            .build()?;
        Ok(Self {
            base: format!("https://127.0.0.1:{}", creds.port),
            token: creds.token.clone(),
            http,
        })
    }

    pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> AppResult<T> {
        Ok(serde_json::from_slice(&self.get_bytes(path).await?)?)
    }

    /// Błędy połączenia i timeout to `Transport`, 404 to `NotFound` — oba znaczą „spróbuj za chwilę”.
    pub async fn get_bytes(&self, path: &str) -> AppResult<Vec<u8>> {
        let response = self
            .http
            .get(format!("{}{}", self.base, path))
            .basic_auth("riot", Some(&self.token))
            .send()
            .await
            .map_err(transport)?;

        match response.status() {
            StatusCode::OK => response
                .bytes()
                .await
                .map(|body| body.to_vec())
                .map_err(transport),
            StatusCode::UNAUTHORIZED => Err(LcuError::Unauthorized.into()),
            StatusCode::NOT_FOUND => Err(LcuError::NotFound.into()),
            status => Err(LcuError::Protocol(format!("HTTP {status} dla {path}")).into()),
        }
    }
}

fn transport(error: reqwest::Error) -> AppError {
    AppError::Lcu(LcuError::Transport(error.to_string()))
}
