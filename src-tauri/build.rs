fn main() {
    tauri_build::build();
    watch_icons();
}

/// Ikony są zaszywane w programie przez skrypt budowania, a on obserwuje zmiany konfiguracji,
/// nie samych plików ikon: po samej zmianie ikon lokalna budowa zostawiała w programie starą
/// (zgłoszenie 10, pkt 1). Każdy plik z katalogu `icons/` jest więc obserwowany.
///
/// O przełączeniu programu decyduje data pliku, nie jego treść: Cargo buduje pakiet od nowa, gdy
/// którykolwiek obserwowany plik jest nowszy od programu — także po samym `touch` i także wtedy,
/// gdy wynik skryptu się nie zmienił (sprawdzone 2026-12-25 na Cargo 1.100: to samo dzieje się po
/// dotknięciu `tauri.conf.json`). Znacznik treści ikon niczego by nie zmienił, więc go nie ma
/// [zgłoszenie 12, pkt 3].
fn watch_icons() {
    use std::path::PathBuf;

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
    for path in entries.flatten().map(|entry| entry.path()) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}
