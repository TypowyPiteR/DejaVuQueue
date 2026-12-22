# Déjà Queue

Lokalna aplikacja dla Windows 11, która korzystając z klienta League of Legends pokazuje, **z kim
grasz**: gdy wchodzisz do gry — kogo masz w drużynie i po drugiej stronie i czy już się spotkaliście
(kiedy, w jakim trybie, z jakim wynikiem i K/D/A); po meczu pozwala zapisać notatkę o każdym graczu;
a w „Historii” szuka graczy i przegląda wspólne mecze ze szczegółami (wyposażenie, zaklęcia, runy,
statystyki).

Wszystkie dane zostają na twoim komputerze. Aplikacja czyta wyłącznie lokalne API klienta League
(tylko odczyt), nie używa oficjalnego API Riot, nie wysyła nigdzie danych o graczach i nie ma
telemetrii. Jedyny ruch wychodzący to GitHub — przy sprawdzaniu aktualizacji.

## Uruchomienie

1. Pobierz z [Releases](https://github.com/TypowyPiteR/DejaVuQueue/releases) plik
   `DejaVuQueue_<wersja>_x64.zip` i rozpakuj go do dowolnego folderu.
2. Uruchom `dejavu-queue.exe`. Instalator nie jest potrzebny.

Przy pierwszym uruchomieniu aplikacja pyta, gdzie trzymać dane (domyślnie folder `dane` obok
programu) i ile meczów pobrać z historii.

- **Ostrzeżenie SmartScreen.** Program nie jest podpisany cyfrowo, więc Windows przy pierwszym
  uruchomieniu pokazuje „System Windows ochronił ten komputer”. Wystarczy wybrać **Więcej
  informacji → Uruchom mimo to**. Ostrzeżenie dotyczy tylko plików pobranych przeglądarką —
  wersja doinstalowana przez aktualizator nie wywołuje go.
- **WebView2.** Interfejs rysuje przeglądarka Microsoft Edge WebView2, którą Windows 11 ma
  zainstalowaną. Na komputerze bez niej aplikacja nie wystartuje i pokaże okno z komunikatem o
  braku tego składnika — wtedy trzeba doinstalować darmowy
  [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
  (Taka sytuacja nie była sprawdzana — na komputerze, na którym powstawała aplikacja, WebView2 jest.)

## Co robi

- **Teraz.** Gdy wejdziesz do gry, okno pokazuje się samo: sojusznicy i przeciwnicy z portretami
  postaci, liczbą wspólnych meczów, bilansem i ostatnim spotkaniem; po najechaniu — lista wspólnych
  meczów i twoje notatki.
- **Koniec gry.** Po meczu pojawia się sam; w polu przy każdym graczu można zapisać notatkę
  (Enter zapisuje i przechodzi dalej, Esc porzuca). Niezapisany tekst nie przepada, gdy ekran ma
  zniknąć.
- **Historia.** Wyszukiwarka graczy, strona gracza (postacie, bilans, średnie K/D/A, notatki) i
  wspólne mecze rozwijane po kliknięciu.
- **Zasobnik.** Krzyżyk chowa okno do zasobnika (aplikacja dalej działa i wykrywa grę); menu
  zasobnika ma „Otwórz”, „Historia”, „Ustawienia”, „Zakończ”. Przy uruchomieniu z Windows aplikacja
  czeka w zasobniku — autostart można wyłączyć w ustawieniach.
- **Ustawienia** (zębatka w pasku okna): autostart, sprawdzanie aktualizacji, import historii,
  folder danych, kopia zapasowa w pliku ZIP, token GitHuba, usuwanie wszystkich danych.

## Gdzie są dane

W folderze wybranym przy pierwszym uruchomieniu (domyślnie `dane` obok programu):

- `dejavu-queue.sqlite` — mecze, gracze i notatki;
- `config.json` — ustawienia;
- `ikony/` — pobrane z klienta League portrety i ikony (pamięć podręczna).

Folder można później zmienić w ustawieniach (aplikacja przenosi dane), a całość zapisać do
jednego pliku ZIP i wczytać na innym komputerze. Ustawienia → „Usuń wszystkie dane” czyści bazę,
ikonę i ustawienia. Token GitHuba trzymany jest w Menedżerze poświadczeń Windows, nie w tym folderze.

Folder może leżeć w katalogu synchronizowanym (np. OneDrive), ale nie uruchamiaj aplikacji na dwóch
komputerach naraz na tym samym folderze — baza z notatkami może się uszkodzić.

## Aktualizacje

Aplikacja sprawdza przy starcie i co 6 godzin, czy w najnowszym Release na GitHubie jest nowa wersja,
i oznacza to złotą kropką przy zębatce. Instalacja jest na żądanie: pobrana paczka jest sprawdzana
podpisem kluczem wbudowanym w aplikację, dopiero potem program jest podmieniany i restartowany.
Folder danych nie jest ruszany; nieudana aktualizacja nie psuje działającej wersji.

Repozytorium jest prywatne, dlatego trzeba podać w ustawieniach token GitHuba z uprawnieniem
tylko do odczytu zawartości. Bez tokena sprawdzanie nie znajdzie wydania, ale aplikacja działa
normalnie. Jak powstały klucze i jak wydać wersję — w [docs/release.md](docs/release.md).

## Co warto wiedzieć

- Klient League musi być uruchomiony i zalogowany. Aplikacja korzysta z nieoficjalnego, lokalnego
  API klienta (wyłącznie odczyt). Ryzyko, że Riot uzna to za naruszenie reguł, oceniam jako niskie,
  ale nie da się go zagwarantować.
- Import historii korzysta z tego, co klient League ma właśnie załadowane: na starcie klient udostępnia
  tylko ostatnio załadowane mecze, a starsze doimportowują się przy kolejnych uruchomieniach
  aplikacji, gdy klient je doładuje.
- „Koniec gry” zależy od tego, czy klient ma już statystyki meczu; zwykle pojawia się od razu.

## Budowa ze źródeł

Potrzebne: Node.js z npm, Rust (MSVC) i narzędzia kompilacji Visual Studio z pakietem C++.

```powershell
npm install
npm run tauri dev      # uruchomienie w trybie deweloperskim
npm run demo           # tryb demo: scenariusz meczu zamiast klienta League
npm test               # testy interfejsu (Vitest)
cargo test --manifest-path src-tauri/Cargo.toml   # testy rdzenia
npm run typecheck
npx tauri build --no-bundle   # program w src-tauri/target/release/dejavu-queue.exe
```

Tryb demo (`npm run demo`) przeprowadza całą pętlę meczu na danych przykładowych, w osobnym folderze
`dane-demo` — do oglądania ekranów bez grania; w pasku okna jest wtedy znacznik „Demo”.

## Struktura projektu

- `src/` — interfejs (React, TypeScript): ekrany „Teraz”, „Koniec gry”, „Historia”, pierwsze
  uruchomienie, ustawienia.
- `src-tauri/src/` — rdzeń (Rust): połączenie z klientem League (`lcu/`), automat stanów gry
  (`flow/`), baza SQLite (`db/`), import historii (`sync.rs`), kopia ZIP (`backup.rs`), aktualizacje
  (`update.rs`), zasobnik (`tray.rs`), tryb demo (`demo/`).
- `docs/` — [design](docs/superpowers/specs/2026-12-22-deja-queue-design.md),
  [plan](docs/superpowers/plans/2026-12-22-deja-queue-app.md), [notatki o API klienta](docs/lcu-notes.md),
  [wydanie](docs/release.md), [odbiór wersji](docs/odbior/0.1.0.md).
