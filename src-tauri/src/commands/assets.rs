//! Komendy zasobów klienta League: ikony, nazwy zaklęć, run i postaci.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine;
use tauri::State;

use crate::config;
use crate::db::Db;
use crate::error::{AppError, AppResult, LcuError};
use crate::lcu::assets::{AssetCache, AssetKind, ItemMeta, image_mime};
use crate::lcu::finder::find_client;
use crate::lcu::http::LcuClient;

/// Nazwy zaklęć przywoływacza.
#[tauri::command]
pub async fn spell_names(db: State<'_, Arc<Db>>) -> AppResult<BTreeMap<i64, String>> {
    let factory = lcu_factory().await;
    let spells = asset_list(crate::lcu::assets::summoner_spells(&db, &factory)).await;
    Ok(spells
        .into_iter()
        .map(|spell| (spell.id, spell.name))
        .collect())
}

/// Nazwy run.
#[tauri::command]
pub async fn perk_names(db: State<'_, Arc<Db>>) -> AppResult<BTreeMap<i64, String>> {
    let factory = lcu_factory().await;
    let perks = asset_list(crate::lcu::assets::perks(&db, &factory)).await;
    let names = perks.into_iter().map(|perk| (perk.id, perk.name)).collect();
    // Znane runy nazywa wbudowana tabela w języku interfejsu; resztę klient [zgłoszenie 5, pkt 10].
    Ok(crate::runes::merged(crate::texts::lang(), names))
}

/// Klient League do jednorazowych odczytów; `NotFound`, gdy klient nie działa.
fn client() -> AppResult<LcuClient> {
    let creds = find_client().ok_or(LcuError::NotFound)?;
    LcuClient::new(&creds)
}

/// Fabryka klienta League do list zasobów: szukanie procesu klienta blokuje, więc idzie w tle.
/// Gdy klienta nie ma, pamięć podręczna bazy nadal odpowiada, a odświeżenie kończy się `NotFound`.
async fn lcu_factory() -> impl Fn() -> AppResult<LcuClient> + Send + Sync {
    let found = tokio::task::spawn_blocking(find_client)
        .await
        .ok()
        .flatten();
    move || -> AppResult<LcuClient> {
        match &found {
            Some(creds) => LcuClient::new(creds),
            None => Err(LcuError::NotFound.into()),
        }
    }
}

/// Lista z pamięci podręcznej bazy albo pusta, gdy odświeżenie się nie powiodło (np. brak klienta).
async fn asset_list<T>(list: impl std::future::Future<Output = AppResult<Vec<T>>>) -> Vec<T> {
    list.await.unwrap_or_default()
}

/// Ikona jako adres `data:image/…;base64,…` (portrety postaci to PNG, ikony przywoływaczy JPEG).
/// Bez klienta League i bez ikony w pamięci podręcznej odpowiada `NotFound` — interfejs pokazuje
/// wtedy kafelek z literą.
#[tauri::command]
pub async fn asset_url(db: State<'_, Arc<Db>>, kind: String, id: i64) -> AppResult<String> {
    let kind = AssetKind::parse(&kind)
        .ok_or_else(|| AppError::core_invalid_args("core.error.unknownAssetKind", &[&kind]))?;
    let data_dir = config::active_data_dir()?;
    let cache = AssetCache::new(&data_dir);
    let path = match cache.cached(kind, id) {
        Some(path) => path,
        None => {
            let lcu = joined(tokio::task::spawn_blocking(client).await)?;
            cache.ensure(&lcu, &db, kind, id).await?
        }
    };
    let bytes = joined(tokio::task::spawn_blocking(move || std::fs::read(path)).await)?;
    Ok(format!(
        "data:{};base64,{}",
        image_mime(kind, &bytes),
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Wynik zadania w tle; jego niedokończenie też jest błędem aplikacji.
fn joined<T, E: Into<AppError>>(
    result: Result<Result<T, E>, tokio::task::JoinError>,
) -> AppResult<T> {
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(error.into()),
        Err(error) => Err(AppError::core_invalid_args(
            "core.error.backgroundTaskFailed",
            &[&error.to_string()],
        )),
    }
}

/// Nazwa i cena przedmiotu z pamięci podręcznej (co tydzień odświeżanej z klienta).
#[tauri::command]
pub async fn item_meta(db: State<'_, Arc<Db>>, id: i64) -> AppResult<Option<ItemMeta>> {
    let factory = lcu_factory().await;
    crate::lcu::assets::item_meta(&db, id, &factory).await
}

/// Identyfikatory postaci z nazwami; w trybie demo uzupełnione nazwami z wbudowanej tabeli,
/// bo demo nie ma klienta, z którego można by je pobrać.
#[tauri::command]
pub async fn champion_names(db: State<'_, Arc<Db>>) -> AppResult<BTreeMap<i64, String>> {
    let factory = lcu_factory().await;
    let mut names = crate::lcu::assets::champion_names(&db, &factory)
        .await
        .unwrap_or_default();
    if crate::demo::enabled() {
        names.extend(crate::demo::champion_names().map(|(id, name)| (id, name.to_string())));
    }
    Ok(names)
}

#[cfg(test)]
mod asset_tests {
    use super::*;
    use crate::lcu::assets::SpellMeta;

    #[tokio::test]
    async fn a_failed_refresh_leaves_the_names_empty_and_a_good_one_maps_them() {
        let failed =
            asset_list::<SpellMeta>(async { Err(AppError::core("core.error.lcuNotFound")) }).await;
        assert!(failed.is_empty());

        let spells = asset_list(async {
            Ok(vec![SpellMeta {
                id: 4,
                name: "Ghost".into(),
                icon_path: String::new(),
            }])
        })
        .await;
        assert_eq!(spells.len(), 1);
        assert_eq!(spells[0].id, 4);
    }
}
