//! Ikony z klienta League — postacie, przedmioty, zaklęcia i runy — z pamięcią podręczną na dysku
//! (`<katalog danych>\ikony\<rodzaj>\<id>.png`) i listami zasobów w bazie (tabela `game_data`).
//! Wszystkie żądania są tylko do odczytu.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::db::Db;
use crate::db::game_data::{WEEK_MS, game_data_async};
use crate::error::{AppError, AppResult, LcuError};
use crate::lcu::http::LcuClient;

const ITEMS_URL: &str = "/lol-game-data/assets/v1/items.json";
const SPELLS_URL: &str = "/lol-game-data/assets/v1/summoner-spells.json";
const PERKS_URL: &str = "/lol-game-data/assets/v1/perks.json";
const CHAMPIONS_URL: &str = "/lol-game-data/assets/v1/champion-summary.json";
const ASSET_ROOT: &str = "/lol-game-data/";

/// Rodzaj ikony; decyduje o folderze na dysku i źródle na kliencie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Champion,
    Item,
    Spell,
    Perk,
    /// Ikona przywoływacza gracza (karta w lobby).
    Profile,
}

impl AssetKind {
    /// Nazwa używana przez interfejs (`assetUrl(kind, id)`).
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "champion" => Some(Self::Champion),
            "item" => Some(Self::Item),
            "spell" => Some(Self::Spell),
            "perk" => Some(Self::Perk),
            "profile" => Some(Self::Profile),
            _ => None,
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Champion => "champion",
            Self::Item => "item",
            Self::Spell => "spell",
            Self::Perk => "perk",
            Self::Profile => "profile",
        }
    }

    /// Rozszerzenie pliku na dysku — jak format, w którym podaje ją klient.
    fn extension(self) -> &'static str {
        match self {
            Self::Profile => "jpg",
            _ => "png",
        }
    }
}

/// Typ ikony w adresie `data:` dla interfejsu — wg zawartości pliku: klient daje ikony
/// przywoływaczy jako JPEG, a skrypt zrzutów wydania wstawia je jako PNG. Dla nieznanej
/// zawartości — wg rodzaju ikony.
pub fn image_mime(kind: AssetKind, bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        return "image/png";
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    match kind {
        AssetKind::Profile => "image/jpeg",
        _ => "image/png",
    }
}

/// Rzecz z listy, która ma ikonę na kliencie.
trait WithIcon {
    fn id(&self) -> i64;
    fn icon_path(&self) -> &str;
}

/// Przedmiot z `/lol-game-data/assets/v1/items.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemMeta {
    pub id: i64,
    pub name: String,
    pub icon_path: String,
    pub price_total: Option<i64>,
}

/// Zaklęcie przywoływacza z `summoner-spells.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpellMeta {
    pub id: i64,
    pub name: String,
    pub icon_path: String,
}

/// Runa z `perks.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PerkMeta {
    pub id: i64,
    pub name: String,
    pub icon_path: String,
}

/// Postać z `champion-summary.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampionSummary {
    pub id: i64,
    pub name: String,
}

macro_rules! with_icon {
    ($($ty:ty),* $(,)?) => {
        $(impl WithIcon for $ty {
            fn id(&self) -> i64 {
                self.id
            }
            fn icon_path(&self) -> &str {
                &self.icon_path
            }
        })*
    };
}

with_icon!(ItemMeta, SpellMeta, PerkMeta);

/// Dostawca klienta League; wołany tylko wtedy, gdy trzeba odświeżyć dane z klienta.
pub type ClientFactory<'a> = &'a (dyn Fn() -> AppResult<LcuClient> + Send + Sync);

/// Pamięć podręczna ikon w katalogu danych.
pub struct AssetCache {
    data_dir: PathBuf,
}

impl AssetCache {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
        }
    }

    /// Gdzie ikona trafia na dysk.
    pub fn path(&self, kind: AssetKind, id: i64) -> PathBuf {
        self.data_dir
            .join("ikony")
            .join(kind.folder())
            .join(format!("{id}.{}", kind.extension()))
    }

    /// Ikona już pobrana wcześniej. Klient zapisuje ikony przywoływaczy jako `.jpg`, a skrypt
    /// zrzutów wydania wstawia je jako `.png` pod tym samym numerem — każda jest brana.
    pub fn cached(&self, kind: AssetKind, id: i64) -> Option<PathBuf> {
        let path = self.path(kind, id);
        if path.is_file() {
            return Some(path);
        }
        if kind == AssetKind::Profile {
            let png = path.with_extension("png");
            return png.is_file().then_some(png);
        }
        None
    }

    /// Zwraca ścieżkę ikony; pobiera ją z klienta, jeśli jej jeszcze nie ma na dysku.
    pub async fn ensure(
        &self,
        lcu: &LcuClient,
        db: &Db,
        kind: AssetKind,
        id: i64,
    ) -> AppResult<PathBuf> {
        if let Some(path) = self.cached(kind, id) {
            return Ok(path);
        }
        // Lista przedmiotów, zaklęć lub run jest w pamięci podręcznej bazy; klient jest już
        // połączony, więc fabryka oddaje ten sam klient.
        let factory: ClientFactory<'_> = &|| -> AppResult<LcuClient> { Ok(lcu.clone()) };
        let remote = match kind {
            AssetKind::Champion => format!("/lol-game-data/assets/v1/champion-icons/{id}.png"),
            // Ikony przywoływaczy klient podaje tylko jako JPEG (sprawdzone na żywym kliencie 2026-12-25).
            AssetKind::Profile => format!("/lol-game-data/assets/v1/profile-icons/{id}.jpg"),
            AssetKind::Item => icon_of::<ItemMeta>(db, factory, "items", ITEMS_URL, id).await?,
            AssetKind::Spell => icon_of::<SpellMeta>(db, factory, "spells", SPELLS_URL, id).await?,
            AssetKind::Perk => icon_of::<PerkMeta>(db, factory, "perks", PERKS_URL, id).await?,
        };
        let bytes = lcu.get_bytes(&remote).await?;
        let path = self.path(kind, id);
        write_atomically(&path, &bytes)?;
        Ok(path)
    }
}

/// Lista z pamięcią podręczną w bazie (ważna tydzień): świeża nie woła klienta, przeterminowana
/// jest odświeżana, a gdy klient nie odpowiada — zostaje stara. Klient jest tworzony dopiero przy
/// odświeżaniu, więc świeży wpis nie dotyka klienta.
async fn cached_list<T>(
    db: &Db,
    client: ClientFactory<'_>,
    key: &str,
    url: &str,
) -> AppResult<Vec<T>>
where
    T: DeserializeOwned + Serialize,
{
    game_data_async(db, key, WEEK_MS, async { client()?.get_json(url).await }).await
}

/// Nazwa i cena przedmiotu z listy w pamięci podręcznej (co tydzień odświeżanej).
pub async fn item_meta(db: &Db, id: i64, client: ClientFactory<'_>) -> AppResult<Option<ItemMeta>> {
    let items = items(db, client).await?;
    Ok(items.into_iter().find(|item| item.id == id))
}

/// Pełne listy z pamięcią podręczną (dla ekranów, które potrzebują wielu rzeczy naraz).
pub async fn items(db: &Db, client: ClientFactory<'_>) -> AppResult<Vec<ItemMeta>> {
    cached_list(db, client, "items", ITEMS_URL).await
}

pub async fn summoner_spells(db: &Db, client: ClientFactory<'_>) -> AppResult<Vec<SpellMeta>> {
    cached_list(db, client, "spells", SPELLS_URL).await
}

pub async fn perks(db: &Db, client: ClientFactory<'_>) -> AppResult<Vec<PerkMeta>> {
    cached_list(db, client, "perks", PERKS_URL).await
}

/// Identyfikatory postaci z ich nazwami.
pub async fn champion_names(
    db: &Db,
    client: ClientFactory<'_>,
) -> AppResult<BTreeMap<i64, String>> {
    let list: Vec<ChampionSummary> = cached_list(db, client, "champions", CHAMPIONS_URL).await?;
    Ok(list
        .into_iter()
        .map(|champion| (champion.id, champion.name))
        .collect())
}

/// Rzecz z listy o danym identyfikatorze; lista jest wspólna z [`cached_list`].
async fn lookup<T>(
    db: &Db,
    client: ClientFactory<'_>,
    key: &str,
    url: &str,
    id: i64,
) -> AppResult<Option<T>>
where
    T: DeserializeOwned + Serialize + WithIcon,
{
    let list: Vec<T> = cached_list(db, client, key, url).await?;
    Ok(list.into_iter().find(|entry| entry.id() == id))
}

/// Ścieżka ikony rzeczy na kliencie (bez adresu); brak rzeczy na liście to `NotFound`.
async fn icon_of<T>(
    db: &Db,
    client: ClientFactory<'_>,
    key: &str,
    url: &str,
    id: i64,
) -> AppResult<String>
where
    T: DeserializeOwned + Serialize + WithIcon,
{
    let entry = lookup::<T>(db, client, key, url, id).await?;
    entry
        .map(|entry| client_path(entry.icon_path()))
        .ok_or_else(|| LcuError::NotFound.into())
}

/// Klient podaje ścieżkę `/lol-game-data/...`; gdyby dodał adres, odcinamy wszystko przed nią.
fn client_path(icon_path: &str) -> String {
    match icon_path.find(ASSET_ROOT) {
        Some(start) => icon_path[start..].to_string(),
        None => icon_path.to_string(),
    }
}

/// Zapis przez plik tymczasowy, żeby przerwanie nie zostawiło uciętej ikony.
fn write_atomically(path: &Path, bytes: &[u8]) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = path.with_extension("png.part");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, path).map_err(|error| {
        let _ = std::fs::remove_file(&partial);
        AppError::Io(error)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_path_drops_any_address_prefix() {
        assert_eq!(
            client_path("/lol-game-data/assets/v1/items/1001.png"),
            "/lol-game-data/assets/v1/items/1001.png"
        );
        assert_eq!(
            client_path("https://127.0.0.1:51234/lol-game-data/assets/v1/items/1001.png"),
            "/lol-game-data/assets/v1/items/1001.png"
        );
    }

    #[test]
    fn kinds_match_the_names_used_by_the_interface() {
        assert_eq!(AssetKind::parse("champion"), Some(AssetKind::Champion));
        assert_eq!(AssetKind::parse("item"), Some(AssetKind::Item));
        assert_eq!(AssetKind::parse("spell"), Some(AssetKind::Spell));
        assert_eq!(AssetKind::parse("perk"), Some(AssetKind::Perk));
        assert_eq!(AssetKind::parse("rune"), None);
    }

    #[test]
    fn profile_icons_are_kept_apart_from_champion_portraits() {
        // Ikona przywoływacza (karta w lobby) to osobny folder; klient daje JPEG, a skrypt zrzutów
        // wstawia PNG pod tym samym numerem — każda jest brana, a typ w adresie `data:` wynika
        // z zawartości pliku.
        let dir = tempfile::TempDir::new().unwrap();
        let cache = AssetCache::new(dir.path());
        let profile = AssetKind::parse("profile").expect("rodzaj ikony");
        assert_eq!(cache.cached(profile, 29), None);
        let png = dir.path().join("ikony").join("profile").join("29.png");
        std::fs::create_dir_all(png.parent().unwrap()).unwrap();
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(cache.cached(profile, 29), Some(png));
        assert_eq!(image_mime(profile, b"\x89PNG\r\n"), "image/png");
        assert_eq!(image_mime(profile, b"\xFF\xD8\xFF\xE0"), "image/jpeg");
        assert_eq!(image_mime(profile, b"??"), "image/jpeg");
        assert_eq!(
            image_mime(AssetKind::Champion, b"\xFF\xD8\xFF"),
            "image/jpeg"
        );
        assert_eq!(image_mime(AssetKind::Champion, b"??"), "image/png");
        assert_eq!(
            cache.path(profile, 29),
            dir.path().join("ikony").join("profile").join("29.jpg")
        );
    }

    #[test]
    fn cached_finds_the_file_written_by_ensure() {
        // `cached` i `path` składają ten sam adres ikony — plik zapisany przez `ensure` jest
        // znajdowany przy następnym odczycie [lcu-standards-1].
        let dir = tempfile::TempDir::new().unwrap();
        let cache = AssetCache::new(dir.path());
        for kind in [
            AssetKind::Champion,
            AssetKind::Item,
            AssetKind::Spell,
            AssetKind::Perk,
        ] {
            let path = cache.path(kind, 7);
            assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("png"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
            assert_eq!(cache.cached(kind, 7), Some(path));
        }
        let profile = AssetKind::Profile;
        let jpg = cache.path(profile, 9);
        std::fs::create_dir_all(jpg.parent().unwrap()).unwrap();
        std::fs::write(&jpg, b"x").unwrap();
        assert_eq!(cache.cached(profile, 9), Some(jpg));
        let png = cache.path(profile, 10).with_extension("png");
        std::fs::write(&png, b"x").unwrap();
        assert_eq!(cache.cached(profile, 10), Some(png));
        // Pozostałe rodzaje nie szukają `.png` pod plikiem `.jpg`.
        let item_jpg = cache.path(AssetKind::Item, 11).with_extension("jpg");
        std::fs::write(&item_jpg, b"x").unwrap();
        assert_eq!(cache.cached(AssetKind::Item, 11), None);
    }

    #[test]
    fn icon_file_is_written_whole_or_not_at_all() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("ikony").join("item").join("7.png");

        write_atomically(&path, b"abc").unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert!(!dir.path().join("ikony/item/7.png.part").exists());
    }
}
