fn main() {
    tauri_build::build();
    watch_icons();
}

/// Ikony są zaszywane w programie przez skrypt budowania, a on obserwuje zmiany konfiguracji,
/// nie samych plików ikon: po samej zmianie ikon lokalna budowa zostawiała w programie starą
/// (zgłoszenie 10, pkt 1). Każdy plik z katalogu `icons/` jest więc obserwowany, a znacznik ich
/// rozmiarów i dat modyfikacji trafia do kompilatora jako zmienna — po zmianie ikony program
/// zawsze jest przełączany od nowa razem z zasobem.
fn watch_icons() {
    use std::fmt::Write as _;
    use std::path::PathBuf;
    use std::time::UNIX_EPOCH;

    // Cargo uruchamia skrypt w katalogu pakietu; bierzemy jednak udokumentowaną zmienną.
    let Some(root) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return;
    };
    let dir = PathBuf::from(root).join("icons");
    // Sam katalog też: dodanie lub usunięcie pliku ikony zmienia jego datę modyfikacji.
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    let mut stamp = String::new();
    for path in paths {
        println!("cargo:rerun-if-changed={}", path.display());
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        let modified = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_millis());
        // Sama nazwa pliku: znacznik nie zależy od miejsca, gdzie leży kopia repozytorium.
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let _ = write!(stamp, "{name}:{}:{};", meta.len(), modified);
    }
    // Tego znacznika nie czyta żaden kod. Działa sam fakt, że Cargo przełącza program od nowa,
    // gdy wynik skryptu budowania się zmienia; samo obserwowanie plików bez zmiany wyniku nie
    // wystarcza. Usunięcie tej linii przywraca starą ikonę w lokalnych budowach.
    println!("cargo:rustc-env=DQ_ICON_STAMP={stamp}");
}
