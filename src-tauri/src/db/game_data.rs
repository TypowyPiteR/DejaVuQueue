//! Pamięć podręczna danych gry z klienta League (nazwy i ikony przedmiotów, zaklęć, postaci).

use std::future::Future;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};

use crate::db::Db;
use crate::error::AppResult;
use crate::journal::now_ms;

/// Tydzień w milisekundach — tyle trzymamy dane gry bez odświeżania.
pub const WEEK_MS: i64 = 7 * 86_400_000;

/// Pamięć podręczna danych gry z loaderem asynchronicznym: świeży wpis wraca bez wołania
/// loadera, przeterminowany jest odświeżany, a gdy loader zawiedzie i jakiś wpis istnieje —
/// wraca stary. Blokada bazy jest trzymana tylko przy odczycie i zapisie wpisu, nie w czasie
/// pobierania danych.
pub async fn game_data_async<T, F>(db: &Db, key: &str, max_age_ms: i64, loader: F) -> AppResult<T>
where
    T: DeserializeOwned + Serialize,
    F: Future<Output = AppResult<T>>,
{
    if let Cache::Fresh(value) = peek(db, key, max_age_ms)? {
        return Ok(value);
    }
    let value = match loader.await {
        Ok(value) => value,
        Err(error) => {
            return match peek(db, key, i64::MAX)? {
                Cache::Fresh(value) | Cache::Stale(value) => Ok(value),
                Cache::None => Err(error),
            };
        }
    };
    let conn = db.lock()?;
    store(&conn, key, &value)?;
    Ok(value)
}

enum Cache<T> {
    Fresh(T),
    Stale(T),
    None,
}

fn peek<T: DeserializeOwned>(db: &Db, key: &str, max_age_ms: i64) -> AppResult<Cache<T>> {
    let conn = db.lock()?;
    cached(&conn, key, max_age_ms)
}

fn cached<T: DeserializeOwned>(
    conn: &Connection,
    key: &str,
    max_age_ms: i64,
) -> AppResult<Cache<T>> {
    let entry: Option<(String, i64)> = conn
        .query_row(
            "SELECT json, fetched_at_ms FROM game_data WHERE key = ?1",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((json, fetched_at_ms)) = entry else {
        return Ok(Cache::None);
    };
    // Wpis, którego nie da się odczytać, traktujemy jak brak wpisu.
    let value = serde_json::from_str::<T>(&json).ok();
    Ok(match value {
        Some(value) if now_ms() - fetched_at_ms <= max_age_ms => Cache::Fresh(value),
        Some(value) => Cache::Stale(value),
        None => Cache::None,
    })
}

fn store<T: Serialize>(conn: &Connection, key: &str, value: &T) -> AppResult<()> {
    let json = serde_json::to_string(value)?;
    conn.execute(
        "INSERT INTO game_data (key, json, fetched_at_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT (key) DO UPDATE SET json = excluded.json, fetched_at_ms = excluded.fetched_at_ms",
        params![key, json, now_ms()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Arc;

    use serde::Deserialize;

    use crate::error::AppError;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Prices {
        total: i64,
    }

    fn prices(total: i64) -> AppResult<Prices> {
        Ok(Prices { total })
    }

    fn fail() -> AppResult<Prices> {
        Err(AppError::Lcu(crate::error::LcuError::Transport(
            "offline".into(),
        )))
    }

    #[tokio::test]
    async fn fresh_game_data_entry_skips_the_loader() {
        let db = crate::db::open_in_memory().unwrap();
        let calls = Cell::new(0);
        let load = || async {
            calls.set(calls.get() + 1);
            prices(3000)
        };

        game_data_async(&db, "items", WEEK_MS, load())
            .await
            .unwrap();
        let value = game_data_async(&db, "items", WEEK_MS, load())
            .await
            .unwrap();

        assert_eq!(value, Prices { total: 3000 });
        assert_eq!(
            calls.get(),
            1,
            "pierwsze wywołanie ładuje, drugie korzysta z cache"
        );
    }

    #[tokio::test]
    async fn stale_entry_calls_loader_once_and_updates_cache() {
        let db = crate::db::open_in_memory().unwrap();
        game_data_async(&db, "items", WEEK_MS, async { prices(1) })
            .await
            .unwrap();

        // Wpis postarzany ręcznie poza okres ważności.
        db.lock()
            .unwrap()
            .execute(
                "UPDATE game_data SET fetched_at_ms = 1 WHERE key = 'items'",
                [],
            )
            .unwrap();
        let value = game_data_async(&db, "items", WEEK_MS, async { prices(2) })
            .await
            .unwrap();

        assert_eq!(value, Prices { total: 2 });
        let (json, fetched): (String, i64) = db
            .lock()
            .unwrap()
            .query_row(
                "SELECT json, fetched_at_ms FROM game_data WHERE key = 'items'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(json.contains('2'));
        assert!(fetched > 1);
    }

    #[tokio::test]
    async fn loader_failure_falls_back_to_an_existing_entry() {
        let db = crate::db::open_in_memory().unwrap();
        game_data_async(&db, "spells", WEEK_MS, async { prices(7) })
            .await
            .unwrap();
        db.lock()
            .unwrap()
            .execute(
                "UPDATE game_data SET fetched_at_ms = 1 WHERE key = 'spells'",
                [],
            )
            .unwrap();

        // Z postarzałego wpisu: klient nie odpowiada, więc zwracamy to, co mamy.
        let value = game_data_async(&db, "spells", WEEK_MS, async { fail() })
            .await
            .unwrap();
        assert_eq!(value, Prices { total: 7 });
    }

    #[tokio::test]
    async fn loader_failure_without_entry_is_an_error() {
        let db = crate::db::open_in_memory().unwrap();

        assert!(matches!(
            game_data_async(&db, "brak", WEEK_MS, async { fail() }).await,
            Err(AppError::Lcu(_))
        ));
    }

    #[tokio::test]
    async fn async_loader_takes_the_lock_only_around_the_cache() {
        let db = Arc::new(crate::db::open_in_memory().unwrap());

        let first = game_data_async(&db, "async", WEEK_MS, async { Ok(Prices { total: 5 }) })
            .await
            .unwrap();
        // W trakcie ładowania baza nie jest zablokowana.
        let during = game_data_async(&db, "other", WEEK_MS, async {
            assert!(db.0.try_lock().is_ok());
            Ok(Prices { total: 6 })
        })
        .await
        .unwrap();

        assert_eq!((first, during), (Prices { total: 5 }, Prices { total: 6 }));
    }
}
