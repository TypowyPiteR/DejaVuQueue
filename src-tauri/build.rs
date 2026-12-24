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
    use std::time::UNIX_EPOCH;

    let Ok(entries) = std::fs::read_dir("icons") else {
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
        let _ = write!(stamp, "{}:{}:{};", path.display(), meta.len(), modified);
    }
    println!("cargo:rustc-env=DQ_ICON_STAMP={stamp}");
}
