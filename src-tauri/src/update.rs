//! Aktualizacje z GitHub Releases dla wersji przenośnej [D7]: sprawdzenie manifestu, pobranie,
//! weryfikacja podpisu i podmiana pliku programu.
//!
//! Wtyczka Tauri nie nadaje się do wersji przenośnej: w Windows nigdy nie podmienia działającego
//! programu, tylko uruchamia instalator z paczki. Tu dlatego jest własna droga — ten sam format
//! manifestu `latest.json` i te same klucze `tauri signer`.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine as _;
use serde::Serialize;
use serde_json::Value;
use zip::ZipArchive;

use tauri::{Emitter as _, Manager as _};

use crate::error::{AppError, AppResult};

/// Jak często aplikacja pyta o nową wersję [D7].
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// Platforma w manifeście, którą czyta ta aplikacja.
const PLATFORM: &str = "windows-x86_64";

fn invalid(what: &str) -> AppError {
    AppError::InvalidData(format!("aktualizacja: {what}"))
}

fn credential(error: keyring::Error) -> AppError {
    AppError::Message(format!("Menedżer poświadczeń Windows: {error}"))
}

fn entry() -> AppResult<keyring::Entry> {
    keyring::Entry::new("DejaVuQueue", "github-token").map_err(credential)
}

/// Nagłówki zapytań o wydania; bez tokena nie ma nagłówka `Authorization`.
pub fn update_headers(token: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("User-Agent".to_string(), "DejaVuQueue".to_string()),
        (
            "Accept".to_string(),
            "application/vnd.github+json".to_string(),
        ),
    ];
    if let Some(token) = token.map(str::trim).filter(|token| !token.is_empty()) {
        headers.push(("Authorization".to_string(), format!("Bearer {token}")));
    }
    headers
}

/// Token GitHuba z Menedżera poświadczeń; `None`, gdy go nie ma.
pub fn load_github_token() -> AppResult<Option<String>> {
    match entry()?.get_password() {
        Ok(token) => Ok(Some(token)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(credential(error)),
    }
}

pub fn set_github_token(token: &str) -> AppResult<()> {
    let token = token.trim();
    if token.is_empty() {
        return Err(AppError::InvalidData("token GitHuba jest pusty".into()));
    }
    entry()?.set_password(token).map_err(credential)
}

pub fn clear_github_token() -> AppResult<()> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(credential(error)),
    }
}

/// Etapy zdarzenia `update-progress`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Checking,
    Downloading,
    Installing,
    None,
}

/// Zdarzenie `update-progress`: etap i — przy pobieraniu — procent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub stage: Stage,
    pub detail: Option<u32>,
}

/// Nowa wersja z manifestu `latest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    pub url: String,
    /// Podpis paczki zakodowany w base64, jak plik `.sig` narzędzia `tauri signer`.
    pub signature: String,
}

/// Skąd aplikacja bierze wydania: adres manifestu i klucz publiczny autorstwa aktualizacji.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseSource {
    pub manifest_url: String,
    pub public_key: String,
}

pub fn parse_manifest(json: &str) -> AppResult<Update> {
    let value: Value = serde_json::from_str(json).map_err(|_| invalid("manifest nie jest JSON"))?;
    let shape = || invalid("manifest ma nieoczekiwany kształt");
    let platform = value
        .pointer(&format!("/platforms/{PLATFORM}"))
        .ok_or_else(shape)?;
    let text = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .map(str::to_string)
            .ok_or_else(shape)
    };
    Ok(Update {
        version: text(value.get("version"))?,
        url: text(platform.get("url"))?,
        signature: text(platform.get("signature"))?,
    })
}

/// Czy `candidate` jest nowsza niż `current` (porównanie liczb `x.y.z`).
pub fn version_is_newer(current: &str, candidate: &str) -> bool {
    match (numbers(current), numbers(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

fn numbers(version: &str) -> Option<Vec<u64>> {
    let core = version.split(['-', '+']).next()?;
    core.split('.')
        .map(|part| part.trim().parse::<u64>().ok())
        .collect()
}

/// Sprawdza, że `bytes` są podpisane kluczem prywatnym odpowiadającym `public_key`.
pub fn verify(public_key: &str, bytes: &[u8], signature_base64: &str) -> AppResult<()> {
    fn mismatch<T>(_: T) -> AppError {
        invalid("podpis nie pasuje do pobranego pliku")
    }
    let signature = String::from_utf8(
        base64::engine::general_purpose::STANDARD
            .decode(signature_base64.trim())
            .map_err(mismatch)?,
    )
    .map_err(mismatch)?;
    // Klucz w konfiguracji Tauri to base64 całego pliku `.pub`: komentarz i linia klucza.
    let public_key = String::from_utf8(
        base64::engine::general_purpose::STANDARD
            .decode(public_key.trim())
            .map_err(mismatch)?,
    )
    .map_err(mismatch)?;
    let public_key = minisign_verify::PublicKey::decode(&public_key).map_err(mismatch)?;
    let signature = minisign_verify::Signature::decode(&signature).map_err(mismatch)?;
    public_key
        .verify(bytes, &signature, false)
        .map_err(mismatch)
}

/// Zawartość pliku programu z paczki aktualizacji; paczka może mieć inne pliki.
pub fn extract_executable(zip_bytes: &[u8], exe_name: &str) -> AppResult<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|_| invalid("paczka aktualizacji nie jest plikiem ZIP"))?;
    let mut file = archive
        .by_name(exe_name)
        .map_err(|_| invalid(&format!("w paczce nie ma pliku {exe_name}")))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Adres API GitHuba dla manifestu na `github.com`; `None` dla innych serwerów.
pub fn github_api_base(manifest_url: &str) -> Option<String> {
    let url = reqwest::Url::parse(manifest_url).ok()?;
    if url.host_str()? != "github.com" {
        return None;
    }
    let mut parts = url.path_segments()?.filter(|part| !part.is_empty());
    let owner = parts.next()?;
    let repo = parts.next()?;
    Some(format!("https://api.github.com/repos/{owner}/{repo}"))
}

/// Nazwa pliku podanego w adresie.
fn file_name(url: &str) -> Option<&str> {
    let name = url.rsplit('/').next()?;
    (!name.is_empty()).then_some(name)
}

/// Adres pobrania pliku wydania przez API GitHuba.
pub fn asset_url(release: &Value, name: &str) -> AppResult<String> {
    release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("GitHub przysłał wydanie bez listy plików"))?
        .iter()
        .find(|asset| asset.get("name").and_then(Value::as_str) == Some(name))
        .and_then(|asset| asset.get("url"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| AppError::NotFound(format!("plik wydania {name}")))
}

fn http() -> AppResult<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()?)
}

async fn get_bytes(url: &str, headers: &[(String, String)]) -> AppResult<Vec<u8>> {
    let mut request = http()?.get(url);
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let response = request.send().await?;
    let status = response.status();
    if !status.is_success() {
        return Err(AppError::Message(format!(
            "serwer aktualizacji odpowiedział kodem {status}"
        )));
    }
    Ok(response.bytes().await?.to_vec())
}

/// Gdzie pobrać plik wydania: bezpośrednio z podanego adresu, a przez API GitHuba, gdy jest
/// token — prywatne repozytorium udostępnia pliki tylko tak.
async fn locate(
    address: &str,
    source: &ReleaseSource,
    token: Option<&str>,
) -> AppResult<(String, Vec<(String, String)>)> {
    let (api, token) = match (
        github_api_base(&source.manifest_url),
        token.map(str::trim).filter(|token| !token.is_empty()),
    ) {
        (Some(api), Some(token)) => (api, token),
        _ => return Ok((address.to_string(), update_headers(token))),
    };
    let release: Value = serde_json::from_slice(
        &get_bytes(
            &format!("{api}/releases/latest"),
            &update_headers(Some(token)),
        )
        .await?,
    )
    .map_err(|_| invalid("GitHub przysłał nieoczekiwaną odpowiedź"))?;
    let name = file_name(address).ok_or_else(|| invalid("adres pliku bez nazwy"))?;
    // Plik wydania pobiera się z API z akceptacją zawartości binarnej.
    let mut headers = update_headers(Some(token));
    headers.retain(|(name, _)| name != "Accept");
    headers.push(("Accept".to_string(), "application/octet-stream".to_string()));
    Ok((asset_url(&release, name)?, headers))
}

/// Czy jest nowsza wersja niż `current`; błąd połączenia lub manifestu to `Err`.
pub async fn check(
    source: &ReleaseSource,
    token: Option<&str>,
    current: &str,
) -> AppResult<Option<Update>> {
    let (url, headers) = locate(&source.manifest_url, source, token).await?;
    let manifest = get_bytes(&url, &headers).await?;
    let manifest = parse_manifest(
        std::str::from_utf8(&manifest).map_err(|_| invalid("manifest nie jest tekstem"))?,
    )?;
    Ok(version_is_newer(current, &manifest.version).then_some(manifest))
}

/// Pobiera paczkę aktualizacji, zgłaszając procent w miarę pobierania.
pub async fn download(
    source: &ReleaseSource,
    token: Option<&str>,
    update: &Update,
    progress: &(dyn Fn(u32) + Send + Sync),
) -> AppResult<Vec<u8>> {
    let (url, headers) = locate(&update.url, source, token).await?;
    let mut request = http()?.get(&url);
    for (name, value) in &headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let mut response = request.send().await?;
    let status = response.status();
    if !status.is_success() {
        return Err(AppError::Message(format!(
            "serwer aktualizacji odpowiedział kodem {status}"
        )));
    }
    let total = response.content_length().filter(|total| *total > 0);
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        bytes.extend_from_slice(&chunk);
        if let Some(total) = total {
            let percent = (bytes.len() as f64 / total as f64 * 100.0).clamp(0.0, 100.0);
            progress(percent.round() as u32);
        }
    }
    Ok(bytes)
}

/// Podmienia plik programu: nowy plik trafia obok pod tymczasową nazwą, stary zmienia nazwę
/// na `.old`, a tymczasowy zajmuje jego miejsce. Przy niepowodzeniu stary program wraca
/// na miejsce. Wynikiem jest ścieżka nowego programu.
pub fn install(bytes: &[u8]) -> AppResult<PathBuf> {
    let current = std::env::current_exe()?;
    let name = current
        .file_name()
        .ok_or_else(|| invalid("nieznana nazwa programu"))?
        .to_string_lossy()
        .into_owned();
    let dir = current
        .parent()
        .ok_or_else(|| invalid("nieznany folder programu"))?;
    let staged = dir.join(format!(".{name}-update"));
    let old = dir.join(format!("{name}.old"));
    std::fs::write(&staged, bytes)?;
    let replaced = (|| -> std::io::Result<()> {
        std::fs::rename(&current, &old)?;
        match std::fs::rename(&staged, &current) {
            Ok(()) => Ok(()),
            Err(error) => {
                let _ = std::fs::rename(&old, &current);
                Err(error)
            }
        }
    })();
    if let Err(error) = replaced {
        let _ = std::fs::remove_file(&staged);
        return Err(AppError::Message(format!(
            "nie udało się podmienić pliku programu: {error}"
        )));
    }
    Ok(current)
}

/// Usuwa ślady poprzedniej aktualizacji obok programu: stary program (`.old`), którego nie dało
/// się usunąć, gdy jeszcze działał, i niedokończoną kopię z pobierania.
pub fn remove_leftovers() {
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = current.parent() else {
        return;
    };
    let name = current.file_name().unwrap_or_default().to_string_lossy();
    for leftover in [format!("{name}.old"), format!(".{name}-update")] {
        let _ = std::fs::remove_file(dir.join(leftover));
    }
}

/// Skąd brać wydania: sekcja `plugins.updater` konfiguracji Tauri (klucz publiczny
/// autorstwa aktualizacji i adres manifestu — pierwszy z listy).
pub fn source_from_plugins(plugins: &HashMap<String, Value>) -> AppResult<ReleaseSource> {
    let missing = || invalid("w konfiguracji brak plugins.updater (pubkey, endpoints)");
    let updater = plugins.get("updater").ok_or_else(missing)?;
    let public_key = updater
        .get("pubkey")
        .and_then(Value::as_str)
        .filter(|key| !key.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(missing)?;
    let manifest_url = match updater.get("endpoints").ok_or_else(missing)? {
        Value::String(url) => Some(url.clone()),
        Value::Array(list) => list.first().and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
    .ok_or_else(missing)?;
    Ok(ReleaseSource {
        manifest_url,
        public_key,
    })
}

/// Numer procesu podany w `--after-pid`: nowy program czeka, aż stary się zakończy.
pub fn after_pid(args: &[String]) -> Option<u32> {
    let index = args.iter().position(|arg| arg == "--after-pid")?;
    args.get(index + 1)?.parse().ok()
}

/// Czeka, aż proces `pid` zakończy się (stary program zwalnia gniazdo jednej instancji),
/// najwyżej 20 s.
pub fn wait_for_exit(pid: u32) {
    use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let kinds = RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing());
        if let Ok(system) = System::new_with_specifics(kinds)
            && system.process(Pid::from_u32(pid)).is_none()
        {
            return;
        }
        if std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Nowa wersja znaleziona przez ostatnie sprawdzenie, czekająca na decyzję użytkownika.
#[derive(Debug, Default)]
pub struct PendingUpdate(pub std::sync::Mutex<Option<Update>>);

impl PendingUpdate {
    pub fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Option<Update>>> {
        self.0.lock().map_err(|_| {
            AppError::InvalidData(
                "blokada oczekującej aktualizacji została przejęta po błędzie w innym wątku".into(),
            )
        })
    }
}

/// Zapamiętuje wynik sprawdzenia i mówi interfejsowi o nowej wersji.
pub fn remember(app: &tauri::AppHandle, found: Option<Update>) {
    if let Some(pending) = app.try_state::<PendingUpdate>()
        && let Ok(mut slot) = pending.lock()
    {
        *slot = found.clone();
    }
    if let Some(update) = found {
        let _ = app.emit("update-available", update.version);
    }
}

/// Pętla sprawdzania [D7]: przy starcie i co `CHECK_INTERVAL`, tylko gdy użytkownik nie
/// wyłączył sprawdzania w ustawieniach. Błąd połączenia nie przerywa pracy aplikacji.
pub async fn run_checks(app: tauri::AppHandle, source: std::sync::Arc<ReleaseSource>) {
    loop {
        let enabled = crate::config::active_data_dir()
            .and_then(|dir| crate::config::Config::load(&dir))
            .map(|cfg| cfg.check_updates)
            .unwrap_or(false);
        if enabled {
            let outcome = async {
                let token = load_github_token()?;
                check(&source, token.as_deref(), crate::VERSION).await
            }
            .await;
            match outcome {
                Ok(found) => remember(&app, found),
                Err(error) => eprintln!("Aktualizacje: {error}"),
            }
        }
        tokio::time::sleep(CHECK_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;

    #[test]
    fn no_token_means_no_authorization_header() {
        let headers = update_headers(None);

        assert!(
            headers
                .iter()
                .all(|(name, _)| !name.eq_ignore_ascii_case("authorization"))
        );
        // Nazwa klienta i akceptowana odpowiedź są podane zawsze.
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "User-Agent" && value == "DejaVuQueue")
        );
    }

    #[test]
    fn token_becomes_bearer_header() {
        let headers = update_headers(Some("ghp_sekret"));

        assert!(headers.contains(&("Authorization".to_string(), "Bearer ghp_sekret".to_string())));
    }

    #[tokio::test]
    async fn check_with_unreachable_endpoint_returns_error_not_panic() {
        let source = ReleaseSource {
            manifest_url: "http://127.0.0.1:9/latest.json".into(),
            public_key: String::new(),
        };

        let outcome = check(&source, None, "0.1.0").await;

        assert!(outcome.is_err());
    }

    #[test]
    fn manifest_gives_version_url_and_signature() {
        let update = parse_manifest(
            r#"{"version":"0.1.1","pub_date":"2026-12-22T18:00:00Z","platforms":{"windows-x86_64":{
                "url":"https://example.org/DejaVuQueue_0.1.1_x64.zip","signature":"c2ln"}}}"#,
        )
        .unwrap();

        assert_eq!(
            (
                update.version.as_str(),
                update.url.as_str(),
                update.signature.as_str()
            ),
            (
                "0.1.1",
                "https://example.org/DejaVuQueue_0.1.1_x64.zip",
                "c2ln"
            )
        );
        assert!(
            parse_manifest(r#"{"version":"0.1.1","platforms":{"darwin-aarch64":{}}}"#).is_err()
        );
        assert!(parse_manifest("{}").is_err());
        assert!(parse_manifest("to nie jest JSON").is_err());
    }

    #[test]
    fn only_a_higher_version_counts_as_an_update() {
        assert!(version_is_newer("0.1.0", "0.1.1"));
        assert!(version_is_newer("0.1.9", "0.2.0"));
        assert!(version_is_newer("1.9.9", "1.10.0"));
        assert!(!version_is_newer("0.1.1", "0.1.1"));
        assert!(!version_is_newer("0.2.0", "0.1.9"));
        assert!(!version_is_newer("0.1.0", "nie-wersja"));
    }

    /// Klucz publiczny w formacie konfiguracji Tauri: base64 całego pliku `.pub`
    /// (komentarz i linia klucza), nie samej linii klucza.
    fn tauri_public_key(pair: &minisign::KeyPair) -> String {
        base64::engine::general_purpose::STANDARD.encode(format!(
            "untrusted comment: minisign public key\n{}\n",
            pair.pk.to_base64()
        ))
    }

    #[test]
    fn signature_is_checked_against_the_public_key() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let public_key = tauri_public_key(&pair);
        let payload = b"zawartosc pliku z aktualizacja".to_vec();
        let signed = minisign::sign(None, &pair.sk, payload.as_slice(), None, None)
            .unwrap()
            .to_string();
        // Manifest niesie podpis zakodowany w base64, jak plik `.sig` narzędzia `tauri signer`.
        let signature = base64::engine::general_purpose::STANDARD.encode(signed);

        verify(&public_key, &payload, &signature).unwrap();

        let mut changed = payload.clone();
        changed[0] ^= 1;
        assert!(verify(&public_key, &changed, &signature).is_err());
        let other = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        assert!(verify(&tauri_public_key(&other), &payload, &signature).is_err());
        assert!(verify(&public_key, &payload, "bm90IHBvZHNwaXM").is_err());
        // Sama linia klucza (base64 42 bajtów) to nie jest format konfiguracji.
        assert!(verify(&pair.pk.to_base64(), &payload, &signature).is_err());
    }

    #[test]
    fn signature_from_tauri_signer_is_accepted_with_the_configured_key() {
        // Prawdziwy podpis narzędzia `tauri signer sign` (kluczem projektu) małego pliku
        // i klucz publiczny z `tauri.conf.json` — ta sama para, której używa wydanie.
        let root = env!("CARGO_MANIFEST_DIR");
        let config: Value = serde_json::from_str(
            &std::fs::read_to_string(format!("{root}/tauri.conf.json")).unwrap(),
        )
        .unwrap();
        let public_key = config
            .pointer("/plugins/updater/pubkey")
            .and_then(Value::as_str)
            .expect("plugins.updater.pubkey w tauri.conf.json");
        let payload = std::fs::read(format!("{root}/tests/fixtures/update-signed.txt")).unwrap();
        let signature =
            std::fs::read_to_string(format!("{root}/tests/fixtures/update-signed.txt.sig"))
                .unwrap();

        verify(public_key, &payload, &signature).unwrap();

        let mut changed = payload.clone();
        changed[0] ^= 1;
        assert!(verify(public_key, &changed, &signature).is_err());
    }

    #[test]
    fn executable_is_taken_from_the_archive_by_its_own_name() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("readme.txt", options).unwrap();
        zip.write_all(b"instrukcja").unwrap();
        zip.start_file("dejavu-queue.exe", options).unwrap();
        zip.write_all(b"MZ program").unwrap();
        let bytes = zip.finish().unwrap().into_inner();

        assert_eq!(
            extract_executable(&bytes, "dejavu-queue.exe").unwrap(),
            b"MZ program"
        );
        assert!(extract_executable(&bytes, "inny.exe").is_err());
    }

    #[test]
    fn github_sources_are_recognised_by_their_manifest_address() {
        let source = ReleaseSource {
            manifest_url:
                "https://github.com/TypowyPiteR/DejaVuQueue/releases/latest/download/latest.json"
                    .into(),
            public_key: String::new(),
        };
        assert_eq!(
            github_api_base(&source.manifest_url).as_deref(),
            Some("https://api.github.com/repos/TypowyPiteR/DejaVuQueue")
        );
        assert_eq!(github_api_base("http://127.0.0.1:8787/latest.json"), None);

        let release = serde_json::json!({"assets": [
            {
                "name": "DejaVuQueue_0.1.1_x64.zip",
                "url": "https://api.github.com/repos/x/y/releases/assets/1",
                "browser_download_url": "https://github.com/x/y/releases/download/v0.1.1/DejaVuQueue_0.1.1_x64.zip"
            },
            { "name": "latest.json", "url": "https://api.github.com/repos/x/y/releases/assets/2" }
        ]});
        assert_eq!(
            asset_url(&release, "latest.json").unwrap(),
            "https://api.github.com/repos/x/y/releases/assets/2"
        );
        assert!(asset_url(&release, "brak.zip").is_err());
    }

    fn plugins(value: Value) -> HashMap<String, Value> {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn release_source_is_read_from_the_updater_section() {
        let section = plugins(serde_json::json!({"updater": {
            "pubkey": "KLUCZ",
            "endpoints": [
                "https://github.com/a/b/releases/latest/download/latest.json",
                "https://inny.example/latest.json"
            ]
        }}));
        let source = source_from_plugins(&section).unwrap();
        assert_eq!(
            source.manifest_url,
            "https://github.com/a/b/releases/latest/download/latest.json"
        );
        assert_eq!(source.public_key, "KLUCZ");

        // Adres może być pojedynczym tekstem.
        let single = plugins(serde_json::json!({"updater": {
            "pubkey": "K", "endpoints": "https://x.example/latest.json"
        }}));
        assert_eq!(
            source_from_plugins(&single).unwrap().manifest_url,
            "https://x.example/latest.json"
        );

        for incomplete in [
            serde_json::json!({}),
            serde_json::json!({"updater": {"pubkey": "K"}}),
            serde_json::json!({"updater": {"pubkey": "K", "endpoints": []}}),
            serde_json::json!({"updater": {"pubkey": "  ", "endpoints": ["https://x/latest.json"]}}),
        ] {
            let section = incomplete.to_string();
            assert!(
                source_from_plugins(&plugins(incomplete)).is_err(),
                "{section}"
            );
        }
    }

    #[test]
    fn after_pid_is_read_from_the_command_line() {
        let args = |items: &[&str]| {
            items
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        };

        assert_eq!(after_pid(&args(&["app", "--after-pid", "123"])), Some(123));
        assert_eq!(after_pid(&args(&["app", "--after-pid"])), None);
        assert_eq!(after_pid(&args(&["app", "--after-pid", "zero"])), None);
        assert_eq!(after_pid(&args(&["app"])), None);
    }
}
