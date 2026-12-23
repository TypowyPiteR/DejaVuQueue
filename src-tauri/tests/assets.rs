//! Pobieranie ikon z klienta League i ich pamięć podręczna na dysku.

#[path = "mock_lcu.rs"]
mod mock_lcu;

use dejavu_queue_lib::db::open_in_memory;
use dejavu_queue_lib::error::{AppError, LcuError};
use dejavu_queue_lib::lcu::assets::{AssetCache, AssetKind, ItemMeta, item_meta};
use dejavu_queue_lib::lcu::finder::Credentials;
use dejavu_queue_lib::lcu::http::LcuClient;
use mock_lcu::MockLcu;

const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

const CHAMPION_4: &str = "/lol-game-data/assets/v1/champion-icons/4.png";
const ITEMS: &str = "/lol-game-data/assets/v1/items.json";
const ITEM_1001: &str = "/lol-game-data/assets/v1/items/1001.png";
const PERKS: &str = "/lol-game-data/assets/v1/perks.json";
const ELECTROCUTE: &str =
    "/lol-game-data/assets/v1/perk-images/Styles/Domination/Electrocute/Electrocute.png";
const TASTE_OF_BLOOD: &str = "/lol-game-data/assets/v1/perk-images/Styles/Domination/TasteOfBlood/GreenTerror_TasteOfBlood.png";

async fn setup(
    routes: Vec<(String, Vec<u8>)>,
) -> (
    MockLcu,
    LcuClient,
    tempfile::TempDir,
    AssetCache,
    std::sync::Arc<dejavu_queue_lib::db::Db>,
) {
    let mock = MockLcu::start(routes).await;
    let lcu = LcuClient::new(&Credentials {
        port: mock.port,
        token: mock.token.clone(),
    })
    .unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let cache = AssetCache::new(dir.path());
    let db = std::sync::Arc::new(open_in_memory().unwrap());
    (mock, lcu, dir, cache, db)
}

#[tokio::test]
async fn asset_is_downloaded_once_and_then_served_from_disk() {
    let (mock, lcu, dir, cache, db) = setup(vec![(CHAMPION_4.to_string(), PNG.to_vec())]).await;

    let first = cache
        .ensure(&lcu, &db, AssetKind::Champion, 4)
        .await
        .unwrap();
    let second = cache
        .ensure(&lcu, &db, AssetKind::Champion, 4)
        .await
        .unwrap();

    assert_eq!(first, second);
    assert_eq!(mock.hit_count(CHAMPION_4), 1);
    assert!(first.starts_with(dir.path()));
    assert!(
        first
            .to_string_lossy()
            .replace('\\', "/")
            .ends_with("ikony/champion/4.png")
    );
    assert_eq!(std::fs::read(&first).unwrap(), PNG);
}

#[tokio::test]
async fn missing_asset_is_not_found_error_and_no_file_is_written() {
    let (mock, lcu, dir, cache, db) = setup(vec![]).await;

    let error = cache
        .ensure(&lcu, &db, AssetKind::Champion, 999)
        .await
        .unwrap_err();

    assert!(matches!(error, AppError::Lcu(LcuError::NotFound)));
    assert!(!cache.cached(AssetKind::Champion, 999).is_some());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("ikony").join("champion"))
        .map(|entries| entries.filter_map(Result::ok).collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    assert_eq!(mock.hit_count(CHAMPION_4), 0);
}

#[tokio::test]
async fn item_icon_path_comes_from_the_items_list_cached_in_the_database() {
    let items = br#"[
        {"id": 1001, "name": "Amplifying Tome", "iconPath": "/lol-game-data/assets/v1/items/1001.png", "priceTotal": 435},
        {"id": 1052, "name": "Blasting Wand", "iconPath": "/lol-game-data/assets/v1/items/1052.png", "priceTotal": 850}
    ]"#
    .to_vec();
    let (mock, lcu, _dir, cache, db) = setup(vec![
        (ITEMS.to_string(), items),
        (ITEM_1001.to_string(), PNG.to_vec()),
    ])
    .await;

    let path = cache
        .ensure(&lcu, &db, AssetKind::Item, 1001)
        .await
        .unwrap();

    assert_eq!(mock.hit_count(ITEM_1001), 1);
    assert_eq!(std::fs::read(&path).unwrap(), PNG);
    // Lista przedmiotów jest w cache: druga ikona nie pobiera jej ponownie.
    cache
        .ensure(&lcu, &db, AssetKind::Item, 1052)
        .await
        .unwrap_err();
    assert_eq!(mock.hit_count(ITEMS), 1);

    let factory = || Ok(lcu.clone());
    let meta = item_meta(&db, 1052, &factory)
        .await
        .unwrap()
        .expect("przedmiot");
    assert_eq!(meta.name, "Blasting Wand");
    assert_eq!(meta.price_total, Some(850));
    assert!(item_meta(&db, 7, &factory).await.unwrap().is_none());
}

#[tokio::test]
async fn perk_icon_path_comes_from_the_perks_list_cached_in_the_database() {
    let perks = br#"[
        {"id": 8112, "name": "Electrocute", "iconPath": "/lol-game-data/assets/v1/perk-images/Styles/Domination/Electrocute/Electrocute.png"},
        {"id": 8139, "name": "Taste of Blood", "iconPath": "/lol-game-data/assets/v1/perk-images/Styles/Domination/TasteOfBlood/GreenTerror_TasteOfBlood.png"}
    ]"#
    .to_vec();
    let (mock, lcu, _dir, cache, db) = setup(vec![
        (PERKS.to_string(), perks),
        (ELECTROCUTE.to_string(), PNG.to_vec()),
        (TASTE_OF_BLOOD.to_string(), PNG.to_vec()),
    ])
    .await;

    let first = cache
        .ensure(&lcu, &db, AssetKind::Perk, 8112)
        .await
        .unwrap();

    assert_eq!(mock.hit_count(ELECTROCUTE), 1);
    assert_eq!(std::fs::read(&first).unwrap(), PNG);
    // Lista run jest w pamięci podręcznej: druga ikona nie pobiera jej ponownie.
    let second = cache
        .ensure(&lcu, &db, AssetKind::Perk, 8139)
        .await
        .unwrap();
    assert_eq!(mock.hit_count(TASTE_OF_BLOOD), 1);
    assert_eq!(std::fs::read(&second).unwrap(), PNG);
    assert_eq!(mock.hit_count(PERKS), 1);
    for (path, id) in [(&first, 8112), (&second, 8139)] {
        assert!(
            path.to_string_lossy()
                .replace('\\', "/")
                .ends_with(&format!("ikony/perk/{id}.png"))
        );
    }
    // Runa spoza listy to NotFound — bez żadnego zapytania o plik.
    let error = cache
        .ensure(&lcu, &db, AssetKind::Perk, 42)
        .await
        .unwrap_err();
    assert!(matches!(error, AppError::Lcu(LcuError::NotFound)));
    assert_eq!(mock.hit_count(ELECTROCUTE), 1);
    assert_eq!(mock.hit_count(TASTE_OF_BLOOD), 1);
}

#[tokio::test]
async fn item_missing_from_the_list_is_not_found() {
    let (mock, lcu, _dir, cache, db) = setup(vec![(ITEMS.to_string(), br#"[{"id": 1001, "name": "Amplifying Tome", "iconPath": "/lol-game-data/assets/v1/items/1001.png"}]"#.to_vec())]).await;

    let error = cache
        .ensure(&lcu, &db, AssetKind::Item, 42)
        .await
        .unwrap_err();

    assert!(matches!(error, AppError::Lcu(LcuError::NotFound)));
    assert_eq!(mock.hit_count(ITEMS), 1);
}

#[test]
fn item_meta_price_is_optional_when_absent() {
    let meta: ItemMeta = serde_json::from_str(r#"{"id": 2003, "name": "Health Potion"}"#).unwrap();
    assert_eq!(
        (meta.name.as_str(), meta.price_total),
        ("Health Potion", None)
    );
}
