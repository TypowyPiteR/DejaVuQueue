# Déjà Queue — projekt tury napraw po odbiorze 0.1.0

Data: 2026-12-22. Stan wyjściowy: gałąź `feat/app`, commit `19fb798`, lokalny tag `v0.1.0`, nic nie
wypchnięte. Dokument opisuje jedną turę napraw: trzy zgłoszenia użytkownika, czwarte dodane podczas
układania planu i moje znaleziska z odbioru. Główne decyzje produktu leżą w
[projekcie aplikacji](2026-12-22-deja-queue-design.md); ten dokument je zmienia — wykaz zmian jest
w rozdziale 10.

---

## 1. Cel

Doprowadzić aplikację do stanu, w którym można ją opublikować: interfejs poprawiony według
zgłoszeń, interfejs w dwóch językach (polski i angielski), aktualizacje bez tokena, repozytorium
gotowe na publiczne (historia po angielsku, bez rzeczy wrażliwych, z ciągłą integracją i regułami
ochrony gałęzi głównej).

Dlaczego teraz: odbiór 0.1.0 wykazał listę braków w wyglądzie i zachowaniu, a użytkownik zdecydował,
że repozytorium będzie publiczne. Wersja 0.1.0 nie była nigdzie opublikowana, więc poprawki można
włączyć do niej zamiast tworzyć 0.1.1.

## 2. Zakres

### Cele

1. Wszystkie punkty z listy `.superpowers/do-poprawy.md` (zgłoszenia 1–4) — patrz tabela w rozdz. 10.
2. Tłumaczenia: każdy tekst widoczny w interfejsie, w zasobniku, w oknach dialogowych i w komunikatach
   błędów pochodzi z jednego pliku na język; pierwszy język według języka Windows, przełącznik w ustawieniach.
3. Repozytorium publiczne: licencja, README po angielsku ze zrzutami ekranu, CI przy pull requestach,
   ochrona `main` (właściciel pcha bezpośrednio, pozostali tylko przez PR scalany przez właściciela).
4. Dokumentacja zgodna ze stanem po naprawach: projekt aplikacji, instrukcja wydania, odbiór.

### Poza zakrosem

- Nowe funkcje poza listą zgłoszeń.
- Sprawdzenia wymagające rozegrania prawdziwego meczu — pozostają w dokumencie odbioru jako
  „do sprawdzenia przez użytkownika”.
- Tłumaczenia językowe klienta League: nazwy trybów meczów przychodzą z klienta w jego języku
  (polski klient → polskie nazwy) i w interfejsie angielskim zostają polskie.
- Instalator, podpisywanie kodu, inne platformy.
- Tłumaczenie wewnętrznych dokumentów (projekt, plany, notatki o API klienta, instrukcja wydania,
  odbiór) — zostają po polsku.

### Anty-cele

- Interfejs nie zyskuje nowych opisów, podpowiedzi ani pasków stanu: krótkie, stałe teksty;
  błąd pokazuje komunikat, bo to informacja, a nie podpowiedź.
- Nic wrażliwego nie trafia do publicznej historii (tokeny klienta League, nick, sekrety podpisu).
- Żadnej pętli do klienta League bez limitu i przerw — ta tura nie dodaje nowych zapytań do klienta.
- Publikacja (wypchnięcie, zmiana widoczności, wydanie) nie następuje bez osobnego polecenia użytkownika.

## 3. Ograniczenia

- Windows 11, 64-bit; Tauri 2, Rust (MSVC), React 19 + TypeScript + Vite; testy Vitest i `cargo test`;
  commit wymaga czystego `cargo clippy --all-targets -- -D warnings` i `cargo fmt --check`.
- Commity po angielsku. Gałąź robocza: `feat/app`.
- Do klienta League wyłącznie odczyty. Poświadczeń klienta i klucza Mikrusa nigdzie nie zapisujemy.
- `ci/` (klucz podpisu), `.superpowers/`, `probe/` i `Development API Key.txt` pozostają poza git.
- Instalacja narzędzi (GitHub CLI) wymaga potwierdzenia UAC użytkownika; logowanie do GitHuba
  i wklejenie sekretów robi użytkownik.
- Tag `v0.1.0` jest lokalny i nigdzie nie opublikowany — można go usunąć i wystawić od nowa.

## 4. Decyzje

### Ustalone przez użytkownika **[U]**

- **[U1] Licencja:** MIT.
- **[U2] Commity:** po angielsku, łącznie z przepisaniem dotychczasowych 23 commitów (22 na
  `feat/app` i jeden na `main`).
- **[U3] Pamięć:** kryterium zmienia się z „suma pamięci roboczej poniżej 150 MB” na „pamięć prywatna
  poniżej 200 MB” (zmierzone 147–159 MB).
- **[U4] Znak:** wzorcem jest ikona aplikacji i zasobnika (gruby złoty pierścień z ogonkiem);
  pasek okna dostaje ten sam znak jako SVG.
- **[U5] README:** tylko po angielsku.
- **[U6] Język interfejsu:** przy pierwszym uruchomieniu według języka Windows (polski → PL, wszystko
  inne → EN); w ustawieniach przełącznik PL / EN.
- **[U7] Konfiguracja GitHuba:** przez GitHub CLI — ja instaluję, użytkownik loguje się raz w przeglądarce.
- **[U8] Gałąź główna:** właściciel jako prowadzący pcha bezpośrednio na `main`; pozostali zgłaszają
  zmiany przez pull requesty, które scala tylko właściciel.
- **[U9] Pierwsze uruchomienie:** brak pytania o liczbę meczów; pierwszy import pobiera zawsze 20
  (zgłoszenie 2, pkt 2).
- **[U10] Ekran „Teraz” w spoczynku:** rodzina ekranów w jednym stylu — czekanie na grę, klient
  wyłączony, błąd (zgłoszenie 4).
- **[U11] Słownictwo:** krótkie, zawodowe teksty, bez zbędnych podpowiedzi; „Zwycięstwo / Porażka”
  zamiast „Wygrana / Przegrana” (zgłoszenia 1 pkt 6 i 9, zgłoszenie 3 pkt 18).

### Przyjęte przeze mnie **[R]** — do potwierdzenia lub zmiany

**Tłumaczenia**

- **[R1]** Biblioteka `i18next` + `react-i18next`. Dwa pliki, `src/i18n/pl.json` i `src/i18n/en.json`,
  każdy z dwiema częściami: `ui` (teksty interfejsu) i `core` (teksty rdzenia: menu zasobnika, tytuły
  okien dialogowych, komunikaty błędów). Rdzeń czyta te same pliki (`include_str!`), więc na jeden
  język przypada dokładnie jeden plik.
- **[R2]** Skrypt `scripts/i18n-sync.mjs` (`npm run i18n`) znajduje w kodzie użyte klucze, dopisuje
  brakujące z wartością `TODO`, wypisuje zbędne. Test w `npm test` nie przechodzi, gdy: pliki mają
  różne zestawy kluczy, jest klucz nieużywany, jest wartość `TODO`, w `src/**/*.tsx` poza `src/i18n`
  i testami jest na stałe tekst z polskimi literami.
- **[R3]** Język w konfiguracji: `language` = `"pl"`, `"en"` albo brak (automatycznie). Automatycznie
  znaczy: wartość `LocaleName` z rejestru `HKCU\Control Panel\International` (wybór Polski → PL,
  w przeciwnym razie EN). Ten sam język dostaje zasobnik i okna dialogowe; zmiana w ustawieniach
  przebudowuje menu zasobnika od razu.
- **[R4]** Testy interfejsu działają po polsku — dotychczasowe asercje zostają, poza tekstami, które
  ta tura zmienia.

**Rdzeń**

- **[R5]** Token GitHuba znika całkowicie: z ustawień, poleceń, zależności `keyring` i drogi pobierania
  przez API GitHuba. Pliki wydania pobierane są wprost z adresów z manifestu.
- **[R6]** Polecenie `run_import` i sekcja „Historia” w ustawieniach znikają; import zostaje tylko
  przy pierwszym uruchomieniu (stała 20). Uzupełnianie braków przy każdym połączeniu (do 40 meczów)
  pozostaje bez zmian i przejmuje rolę dawniejszego przycisku.
- **[R11]** Stany spoczynku „Teraz” i błędy: rdzeń niesie w stanie aplikacji pole `problem`
  (`unreachable` — proces klienta jest, ale nie odpowiada; `failure` — operacja się nie powiodła)
  z gotowym komunikatem. Błąd znika, gdy ta sama operacja powiedzie się później albo połączenie
  wróci. Kropka w pasku okna: zielona (połączony), szara (klient wyłączony), czerwona (niedostępny).
  Zdarzenie `error`, którego nikt nie słucha, znika.

**Interfejs**

- **[R7]** Nazwa trybu w wierszu meczu: układ, nie tabela skrótów. Plakietki mają stałą szerokość
  pod najdłuższe polskie słowa; gdy panel gracza jest węższy niż ~850 px, wiersz meczu łamie się na
  dwie linie (pierwsza: strzałka, tryb z czasem meczu, portret; druga: kiedy, plakietki, K/D/A).
  Próg zależy od szerokości panelu (zapytanie kontenerowe), nie okna.
- **[R8]** W otwartym polu notatki przyciski „Zapisz” i „Usuń” są zawsze widoczne — w „Historia”
  i w „Koniec gry” tak samo. „Zapisz” jest nieaktywny przy pustym tekście. „Usuń” przy nowym wpisie
  w „Historia” zamyka pole, a w „Koniec gry” tylko je czyści — tam pole każdego gracza bez notatki
  jest otwarte stale i nie ma stanu zamkniętego; przy edycji usuwa zapisaną notatkę. Enter i Esc
  bez zmian.
- **[R9]** „Pierwsza krew” to złota plakietka widoczna tylko wtedy, gdy gracz ją zdobył.
- **[R10]** Rozwinięty mecz: cztery pola (zadane obrażenia, otrzymane obrażenia, leczenie, złoto)
  i plakietka „Pierwsza krew”; bez nagłówków grup; obliczenia, których już nic nie pokazuje
  (udział w zabójstwach, złoto na minutę, udział w złocie), są usuwane razem z testami.
- **[R12]** Okno ustawień: pasek skopiowany z paska okna aplikacji (znak i nazwa, po prawej samo „X”
  w rozmiarze przycisków okna), pasek stały, przewija się tylko treść; kliknięcie w tło lub Esc zamyka.
  Grupy: Uruchamianie (dwa przełączniki), Język (dwa przyciski), Dane (folder danych, eksport i import
  ZIP, usunięcie danych — jedna grupa), Aktualizacje. Jedyna pozostała podpowiedź (tekst stały)
  to ostrzeżenie o folderze synchronizowanym w chmurze, pokazywane tylko dla takiego folderu.
  Stan wykonywanej czynności zostaje: procent pobierania aktualizacji, „Instalowanie…”, wynik
  sprawdzenia, ścieżka zapisanej kopii.
- **[R13]** Ekran pierwszego uruchomienia: samo pytanie o folder danych, bez tekstu wprowadzającego,
  bez pytania o liczbę meczów, bez podpowiedzi o kliencie.
- **[R14]** Lista „Historia” uporządkowana po dacie ostatniego wspólnego meczu (najnowsze na górze),
  przy równej dacie po liczbie meczów.

**Repozytorium**

- **[R15]** Przepisanie historii: `git filter-branch` z filtrem komunikatów (angielskie odpowiedniki
  wszystkich 23 commitów) i filtrem zawartości, który zastępuje rzeczy wrażliwe:
  - dwa przykładowe tokeny klienta League (stała `TOKEN` w `src-tauri/src/lcu/finder.rs`, fragment planu);
  - nick użytkownika we wszystkich siedmiu plikach, w których się pojawia: komentarz i dane testowe
    w `src-tauri/src/db/players.rs`, dane demo w `src-tauri/src/demo/mod.rs` (gracz z tym nickiem
    trafiłby na zrzuty do README), komentarz w `src/lib/format.ts`, testy `src/lib/format.test.ts`
    i `src/components/Now.test.tsx`, plan budowy i `docs/odbior/0.1.0.md`; nick zostaje zastąpiony
    zmyśloną nazwą z polską literą („Zębak” — test składania diakrytyków ma co sprawdzać), a fragmenty
    wyszukiwania w testach — odpowiadającym mu fragmentem („zeba”);
  - sześć prawdziwych identyfikatorów meczów z konta użytkownika w `src-tauri/tests/fixtures/*.json`
    i w testach, które je powtarzają — zastąpione liczbami o tej samej liczbie cyfr, w tej samej
  kolejności rosnącej.
  Przed przepisaniem zostaje lokalne odniesienie zapasowe; tag `v0.1.0` jest usuwany i wystawiany
  od nowa na końcowym commicie tury.
- **[R16]** Ochrona `main`: jeden zestaw reguł (ruleset) — zakaz usunięcia gałęzi, zakaz wypychania
  z pominięciem historii (force push), wymagany pull request z jednym zatwierdzeniem, wymagany stan
  „ci” —
  z pominięciem reguł dla roli administratora repozytorium (właściciela). Scalanie wyłącznie typu
  squash, gałąź usuwana po scaleniu.
- **[R17]** CI (`.github/workflows/ci.yml`) przy pull requestach i wypchnięciach na `main`:
  instalacja zależności, testy interfejsu, typowanie, budowa interfejsu, `cargo fmt --check`,
  clippy z `-D warnings`, `cargo test`, `npx tauri build --no-bundle`. Dependabot: npm, cargo, actions.
- **[R18]** Pliki publicznego repozytorium po angielsku: `LICENSE`, `README.md` (ze zrzutami z trybu
  demo, bez znacznika „Demo” na zrzutach, z informacją, że dane są przykładowe, i z zastrzeżeniem
  o braku związku z Riot Games), `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1),
  `SECURITY.md`, `CHANGELOG.md` (0.1.0), formularze zgłoszeń (błąd, propozycja), szablon pull requesta.
- **[R19]** Opis repozytorium i tematy ustawiane przez GitHub CLI; raportowanie podatności w trybie
  prywatnym włączone.

**Dokumenty i porządek**

- **[R20]** Projekt aplikacji jest poprawiany w miejscu (lista zmian w rozdz. 10); instrukcja wydania
  traci token, zyskuje uwagę o ikonie w zbudowanym programie i rozdział o konfiguracji repozytorium;
  dokument odbioru 0.1.0 dostaje zmienione kryteria, anonimowe nazwy i wyniki ponownego sprawdzenia.
- **[R21]** Kolejność etapów: historia gita → rdzeń → interfejs → tłumaczenia → repozytorium →
  dokumenty i odbiór. Tłumaczenia po poprawkach interfejsu, żeby każda zmiana tekstu następowała raz.
- **[R22]** Po turze: katalog `probe/` usunięty, zrzuty ekranu w `docs/screenshots/`, pomiar pamięci
  prywatnej na buildzie wydaniowym, przegląd całej gałęzi przez świeżego recenzenta, tag `v0.1.0`.

## 5. Rozważane podejścia

### 5.1 Tłumaczenia interfejsu

| Podejście | Co daje | Koszt |
|---|---|---|
| **A. `i18next` + `react-i18next`** — wybrane | Standard w React: wstawianie wartości, odmiana przez `Intl.PluralRules` (polskie „mecz / mecze / meczów” bez własnych reguł), klucze typowane na podstawie pliku polskiego | Dwie małe zależności; teksty w JSON zamiast w kodzie |
| B. Własna funkcja `t()` z typowanymi kluczami | Zero zależności | Odmiana, wartości domyślne i narzędzia pisane ręcznie |
| C. Lingui / typesafe-i18n (wyciąganie tekstów z kodu) | Wygodne przy wielu językach | Wtyczka do Vite i inny model pracy; za dużo jak na dwa języki |

### 5.2 Nazwa trybu, która nie mieści się w wierszu meczu

| Podejście | Co daje | Koszt |
|---|---|---|
| **A. Układ: szersze plakietki i druga linia w wąskim panelu** — wybrane | Działa dla każdej nazwy, także takiej, która pojawi się w przyszłej wersji gry | Wiersz meczu jest wyższy w wąskim panelu |
| B. Tabela krótkich nazw trybów po identyfikatorze | Zwięzłe wszędzie | Psuje się po zmianie nazwy lub dodaniu trybu w grze; błędna nazwa wygląda nieprofesjonalnie |
| C. Łamanie nazwy trybu do dwóch linii w jej kolumnie | Jedna linia wiersza na szerokich ekranach | Wiersze różnych wysokości, przesunięte kolumny |

### 5.3 Błędy i stany spoczynku na ekranie „Teraz”

| Podejście | Co daje | Koszt |
|---|---|---|
| **A. Błąd w stanie aplikacji, nadawany przez rdzeń** — wybrane | Jedno źródło prawdy; stan znany od pierwszego wyrenderowania; znika po ustąpieniu przyczyny | Zmiana w rdzeniu: nowe pole stanu i zgłaszanie niepowodzeń |
| B. Interfejs słucha istniejących zdarzeń `error` i pokazuje ostatnie | Bez zmian w rdzeniu | Stan nie jest znany po uruchomieniu; błąd nie znika sam |
| C. Powiadomienia wyskakujące | Widoczne także podczas gry | Nowy element interfejsu i kolejka; sprzeczne z życzeniem stabilnego układu |

### 5.4 Ochrona gałęzi głównej

| Podejście | Co daje | Koszt |
|---|---|---|
| **A. Zestaw reguł (ruleset) z pominięciem dla administratora** — wybrane | Właściciel pcha bezpośrednio; pozostali tylko przez PR; reguły są plikiem JSON w repozytorium | Jednorazowa konfiguracja przez GitHub CLI |
| B. Klasyczna ochrona gałęzi | To samo w większości | Pominięcie dla administratorów to jeden przełącznik „łącznie z administratorami”; mechanizm starszy |
| C. Bez ochrony (w publicznym repozytorium obcy i tak nie pchają) | Zero pracy | Nie chroni przed bezpośrednim wypchnięciem przez ewentualnego współpracownika z prawem zapisu |

### 5.5 Przepisanie historii gita

| Podejście | Co daje | Koszt |
|---|---|---|
| **A. `git filter-branch` z filtrem komunikatów i filtrem zawartości** — wybrane | Jest w Git for Windows; jedno przejście po 23 commitach | Wolniejsze niż filter-repo, przy tej liczbie commitów bez znaczenia |
| B. `git filter-repo` | Szybsze i wygodniejsze | Wymaga doinstalowania Pythona |
| C. Zsquashowanie wszystkiego do jednego commita | Najprościej | Traci historię zadanie po zadaniu |

### 5.6 Wykrycie języka Windows

| Podejście | Co daje | Koszt |
|---|---|---|
| **A. Rejestr `HKCU\Control Panel\International\LocaleName`** — wybrane | Bez nowej zależności (`winreg` już jest); testowalne na rejestrze w pamięci, jak w `config.rs` | Odczyt rejestru tylko na Windows — zgodne z zakresem projektu |
| B. Wtyczka `tauri-plugin-os` | Oficjalna funkcja `locale()` | Kolejna wtyczka |
| C. `navigator.language` po stronie interfejsu | Najprostsze | Rdzeń potrzebuje języka wcześniej (menu zasobnika powstaje przed wczytaniem strony) |

## 6. Projekt: rdzeń

### 6.1 Aktualizacje bez tokena (zgłoszenie 1 pkt 3a)

- Z `src-tauri/src/update.rs` znikają: `credential`, `entry`, `load_github_token`, `set_github_token`,
  `clear_github_token`, parametr `token` z `update_headers`, `locate`, `check`, `download`, oraz droga
  przez API GitHuba (`github_api_base`, `asset_url`, gałąź z `releases/latest`). Zostaje: nagłówki
  `User-Agent` i `Accept`, pobieranie wprost z adresu z manifestu.
- Z `commands.rs` znikają polecenia `set_github_token`, `clear_github_token`; `SettingsView` traci
  `github_token_set`. Z `lib.rs` — rejestracja obu poleceń. Z `Cargo.toml` — `keyring`.
- Interfejs: wiersz tokena, pole `.token`, wywołania w `api.ts`, atrapy w `src/test/setup.ts`, test.
- Testy: `no_token_means_no_authorization_header` zostaje jako „zapytania nie mają nagłówka
  `Authorization`”; `token_becomes_bearer_header` i `github_sources_are_recognised_by_their_manifest_address`
  znikają.

### 6.2 Import tylko przy pierwszym uruchomieniu (zgłoszenia 1 pkt 4 i 2 pkt 2)

- Stała `FIRST_IMPORT: u32 = 20` w `src-tauri/src/sync/mod.rs`; `complete_setup(data_dir)` uruchamia
  import w tle z tą wartością. Parametr `import_count` znika.
- Polecenie `run_import` znika (funkcja, rejestracja, `api.runImport`, atrapa). Typ `ImportCount`
  znika z interfejsu. Nieudany pierwszy import nie jest pokazywany: historia doimportuje się
  przez uzupełnianie braków przy pierwszym połączeniu z klientem. Zdarzenia `import-progress`,
  `import-done` i `import-failed` nie mają już odbiorcy, więc znikają razem z komunikatem `NO_CLIENT`
  i nasłuchem w ustawieniach; błąd pierwszego importu trafia tylko do standardowego wyjścia błędów
  (jak błąd sprawdzania aktualizacji).

### 6.3 Stan problemu (zgłoszenie 4)

- `AppState` dostaje `problem: Option<Problem>`; `Problem { kind: "unreachable" | "failure", text }`.
- Pętla pracy (`src-tauri/src/flow/supervisor.rs`):
  - proces klienta istnieje, ale otwarcie źródła albo pierwsze zapytanie o fazę kończy się błędem
    połączenia lub odrzuceniem poświadczeń → `unreachable` z tekstem błędu, `client_connected = false`,
    jedna przerwa i ponowna próba; udane zapytanie o fazę czyści ten stan;
  - zapis meczu do bazy (szkielet albo pełny) i uzupełnianie braków zgłaszają niepowodzenie przez
    nowe wejście `Input::Problem(text)` (zadania w tle przez adapter emittera); pętla zapamiętuje
    je jako `failure`, nie podaje automatu stanów i wysyła stan do interfejsu;
  - udany zapis meczu (`SkeletonSaved`, `FullMatchSaved`) albo zakończone uzupełnianie (`BackfillDone`)
    czyści `failure`; uzupełnianie wysyła `BackfillDone` przed zgłoszeniem problemu.
- Testy (na atrapie klienta z `tests/mock_lcu.rs`): klient odrzuca poświadczenia → stan z
  `unreachable`; po odzyskaniu → `problem == null`; nieudany zapis → `failure`, potem udany → czysto.

### 6.4 Lista „Historia” i czas meczu w wierszu (zgłoszenie 3 pkt 7 i 9)

- `ORDER BY last_at_ms DESC, matches DESC, p.game_name` w `src-tauri/src/db/players.rs`; test z graczem,
  który ma mniej meczów, ale grał ostatnio — ma być pierwszy.
- `MatchLine` dostaje `duration_s` (JSON `durationS: number | null`). Tę strukturę budują dwa zapytania
  w `src-tauri/src/db/players.rs`: `player_page` (wiersze meczów w „Historia”) i `shared_matches`
  (karty i dymek „Teraz”) — oba czytają kolumnę `duration_s` tabeli `"match"` (jest w schemacie od
  początku). Mecz-szkielet ma `NULL`, więc czas pokazuje się tylko dla meczów ze statystykami.

## 7. Projekt: interfejs

Wszystkie teksty poniżej są polskie; angielskie odpowiedniki powstają w etapie tłumaczeń.

### 7.1 Pasek okna (zgłoszenia 2 pkt 1; 3 pkt 15 i 16)

- Znak: `src/components/ui/Mark.tsx` — SVG o geometrii ikony: okrąg o środku (512, 492) i promieniu 300
  oraz odcinek (668, 668)–(812, 812), oba kreską 104 na obszarze 1024 × 1024, w kolorze bieżącego
  tekstu; w pasku 18 px, złoty. Rysowany w CSS `.dqmark` znika.
- „Historia”: sam przycisk z ikoną zegara w rozmiarze przycisków okna (46 px szerokości), z etykietą
  dostępną `Historia`; stan aktywny (złoty kolor i złota linia u dołu) bez zmian.
- Zębatka: gdy ustawienia są otwarte, ma ten sam wygląd aktywny; złota kropka nowej wersji pozostaje
  w obu stanach.
- Kropka stanu klienta: trzeci stan — czerwony, gdy `problem.kind === "unreachable"`.

### 7.2 Ekran „Teraz” w spoczynku (zgłoszenia 3 pkt 10 i 4 pkt 1)

Jeden komponent `Status` wyśrodkowany w obszarze ekranu: ikona 48 px, pod nią napis 20 px w kolorze
tekstu, ewentualnie jeden wiersz szczegółów 13 px w kolorze przygaszonym (szerokość do 560 px, łamie
się). Tytuły kolumn są widoczne tylko, gdy jest gra.

```
                       (zielona kropka)                (szara)                    (czerwona)

                              ◯                             ◯                           ◯
                          złoty pierścień             pierścień 45% widoczności   pierścień + przekreślenie
                Czekam na rozpoczęcie gry    Klient League nie jest        Nie można połączyć się
                                                      uruchomiony               z klientem League
                                                                              Klient League odrzucił poświadczenia

                       (błąd działania)

                              ⚠  trójkąt z wykrzyknikiem, czerwony
                           Coś poszło nie tak
                     Błąd bazy danych: database is locked
```

Priorytet przy wyborze wersji: `failure` → `unreachable` → klient wyłączony → czekanie. Podczas gry
karty zastępują ekran stanu; błąd działania wraca na ekran stanu przy następnym spoczynku.

### 7.3 Okno ustawień (zgłoszenia 1 pkt 4, 5, 6, 8, 9; 3 pkt 11)

```
┌──────────────────────────────────────────────────────────────┐
│ ◯ DÉJÀ QUEUE                                          [X]   │  ← pasek jak okna aplikacji, stały
├──────────────────────────────────────────────────────────────┤
│ URUCHAMIANIE                                                 │
│   Uruchamiaj przy starcie systemu                       (●)  │
│   Automatyczne sprawdzanie aktualizacji                 (○)  │
│ JĘZYK                                                         │
│   [Polski]  English                                          │
│ DANE                                                          │
│   C:\Users\…\dane                          [Zmień…] [Otwórz folder] │
│   [Eksportuj do pliku ZIP] [Importuj z pliku ZIP]  status    │
│   [Usuń wszystkie dane]                                      │
│ AKTUALIZACJE                                                  │
│   Wersja 0.1.0                        [Sprawdź teraz]         │
│                                                        ↑ przewija się tylko to
└──────────────────────────────────────────────────────────────┘
```

- Struktura: `.dqoverlay` (tło; klik zamyka) → `.settings` (kolumna flex: `.dqtopbar` + `.settings-body`
  z przewijaniem). `Esc` zamyka.
- Przycisk „X” w pasku okna ustawień ma styl przycisków okna (46 × 40 px, ikona wyśrodkowana).
- „Usuń wszystkie dane” prosi o potwierdzenie w miejscu, jak dotąd.

### 7.4 Ekran pierwszego uruchomienia

Karta z tytułem „Déjà Queue” i jedną sekcją „Gdzie trzymać dane?” — ścieżka, przycisk „Wybierz inny
folder”, ostrzeżenie dla folderu synchronizowanego; przycisk „Zapisz i zacznij”.

### 7.5 „Historia” (zgłoszenia 1 pkt 2; 3 pkt 1, 2, 4, 5, 6, 8, 12, 13, 14, 17)

Wiersz meczu na szerokim panelu (jedna linia):

```
 ›   2 dni temu   ARAM: Chaos (20:10)          SOJUSZNIK   PORAŻKA   K/D/A 12/5/9   [portret]
chevron  kiedy      tryb + czas meczu             relacja    wynik                 postać gracza
```

- Kolumny: strzałka 24 px (SVG, 16 px, przygaszona; po rozwinięciu obrócona i złota), kiedy 108 px,
  tryb — reszta szerokości, plakietki po 124 px, K/D/A 116 px, portret 36 px.
- Wąski panel (poniżej ~850 px, zapytanie kontenerowe `.history .detail`): dwie linie —
  strzałka, tryb z czasem i portret u góry; pod spodem, wcięte: kiedy, plakietki, K/D/A.
- Plakietki „Zwycięstwo / Porażka”, „Sojusznik / Przeciwnik”; tekst w plakietce ma równe odstępy
  u góry i u dołu (bez dolnego dolewania; w razie potrzeby korekta optyczna z pomiaru pikseli).
- Notatka: przycisk „+” 34 × 34 px z odstępem 8 px, pole 34 px, zapisana notatka 34 px — wiersz nie
  zmienia wysokości; przyciski „Zapisz” i „Usuń” zawsze widoczne w otwartym polu (także w „Koniec gry”).
- Pola podsumowania: szerokości proporcjonalne `0.7fr 0.9fr 0.8fr 1.8fr 1.4fr` (mecze, sojusznik /
  przeciwnik, bilans, K/D/A, ostatnio).
- Strona gracza bez plakietki „Pierwszy mecz”; plakietka postaci nadal do trzech najczęstszych.

Rozwinięty mecz:

```
WYPOSAŻENIE                              ZADANE      OTRZYMANE                ZŁOTO  [PIERWSZA KREW]
[o1] [o2] [o3] [dod.]                    OBRAŻENIA   OBRAŻENIA     LECZENIE
[o4] [o5] [o6]                           32 366      18 204        4 120     15 333   (złota plakietka, tylko gdy zdobyta)
ZAKLĘCIA
 [duża okrągła ikona] [duża okrągła ikona]
Runy: … (tylko gdy tryb używa run)
```

- Zaklęcia w rozmiarze przedmiotów (siatka 4 kolumn jak wyposażenie, każde zajmuje jedną kolumnę).
- Dymek przedmiotu: sama nazwa; pierwszy wiersz kolumn dymków wyrównany do lewej krawędzi ikony,
  czwarty — do prawej, więc nie wychodzi poza panel.

### 7.6 „Koniec gry”

Bez zmian poza: „Zwycięstwo / Porażka”, zawsze widoczne przyciski w polu notatki („Zapisz” nieaktywny
przy pustym tekście) i — jak dotąd — „Usuń” przy nowym wpisie tylko czyści pole.

## 8. Projekt: tłumaczenia

### 8.1 Pliki i mechanizm

- `src/i18n/pl.json` i `src/i18n/en.json`, zbudowane z sekcji: `core` (zasobnik, okna dialogowe,
  komunikaty błędów), `ui.topbar`, `ui.now`, `ui.postgame`, `ui.history`, `ui.setup`, `ui.settings`,
  `ui.common`.
- Odmiana: klucze z końcówką `_one`, `_few`, `_many`, `_other` (po polsku) i `_one`, `_other`
  (po angielsku), wybierane przez bibliotekę według `Intl.PluralRules`. Przykład:
  `"matches_one": "{{count}} mecz"`, `"matches_few": "{{count}} mecze"`, `"matches_many": "{{count}} meczów"`.
- `src/i18n/index.ts` inicjuje bibliotekę; `src/main.tsx` przed pierwszym wyrenderowaniem pyta
  rdzeń o język z ustawień i ustawia go także w `document.documentElement.lang`.
- Funkcje pomocnicze (`src/lib/format.ts`, `src/components/ui/Chip.tsx`, `src/lib/errors.ts`)
  korzystają z instancji biblioteki bez haka. Liczby dziesiętne przez `Intl.NumberFormat`
  w bieżącym języku (przecinek po polsku, kropka po angielsku); liczby całkowite jak dotąd.
- Rdzeń: `src-tauri/src/texts.rs` czyta oba pliki przez `include_str!`, spłaszcza część `core`
  i udaje tekst w bieżącym języku (`text("core.tray.open")`). Bieżący język jest zapamiętywany
  przy starcie (konfiguracja, brak — rejestr) i zmieniany w `set_settings`. `Display` dla `AppError`
  używa tego języka; domyślnie polski, więc dotychczasowe asercje pozostają.
- Komunikaty błędów rdzenia: każdy tekst przekazywany do interfejsu (`Message`, `InvalidData`,
  `System`, `NotFound`, szablony w `error.rs`) przechodzi na klucz `core.errors.*` z wstawianiem
  wartości.

### 8.2 Skrypt i testy

- `scripts/i18n-sync.mjs`: bez argumentów sprawdza i kończy błędem przy rozbieżnościach;
  `--write` dopisuje brakujące klucze (wartość `TODO`) do obu plików, zachowując porządek kluczy
  pliku polskiego. Szuka kluczy w `src/**/*.{ts,tsx}` (`t("…")`) i `src-tauri/src/**/*.rs` (`text("core.…")`).
- `npm run i18n` → `--write`; `npm run check` → typecheck + skrypt w trybie sprawdzenia.
- Test `src/i18n/i18n.test.ts` wywołuje te same funkcje skryptu.

### 8.3 Przełącznik języka

- `Config.language: Option<Lang>`; `SettingsView.language` — język skuteczny.
- Grupa „Język” w ustawieniach: dwa przyciski w pastylkach (jak dotychczasowy wybór liczby meczów).

## 9. Projekt: repozytorium

### 9.1 Historia

- Odniesienie zapasowe `refs/backup/przed-przepisaniem` wskazuje `19fb798` (poza gałęziami, żeby
  przepisanie go nie dotknęło); usuwane po przyjęciu tury.
- `git tag -d v0.1.0` przed przepisaniem; nowy tag na końcowym commicie po przeglądzie.
- Angielskie tematy 23 commitów (treść każdego tłumaczona wierne, bez skrótów):

| Było | Będzie |
|---|---|
| docs: projekt aplikacji Déjà Queue | docs: app design |
| chore: szkielet Tauri 2 (React + TypeScript) | chore: Tauri 2 skeleton (React + TypeScript) |
| feat: model domenowy, konfiguracja i schemat bazy | feat: domain model, configuration and database schema |
| feat: odnajdowanie klienta League i odczyt poświadczeń | feat: finding the League client and reading its credentials |
| feat: klient HTTP lokalnego API klienta League | feat: HTTP client for the League client's local API |
| feat: strumień zdarzeń klienta League | feat: League client event stream |
| feat: filtry meczu i mapowanie danych klienta | feat: match filters and client data mapping |
| feat: automat stanów gry | feat: game state machine |
| refactor: spłaszczenie warunku w automacie stanów (ostrzeżenie clippy) | refactor: flatten a condition in the state machine (clippy warning) |
| feat: zapis meczów, graczy i podsumowań | feat: saving matches, players and summaries |
| feat: pętla pracy aplikacji i widok „Teraz” | feat: application loop and the "Now" view |
| feat: okno bez ramki, pasek okna i ekran „Teraz” | feat: frameless window, title bar and the "Now" screen |
| feat: tryb demo — scenariusz meczu zamiast klienta League | feat: demo mode — a scripted match instead of the League client |
| feat: notatki dla meczu i gracza | feat: notes for a match and a player |
| feat: ekran „Koniec gry” z szybkimi notatkami | feat: "Postgame" screen with quick notes |
| feat: ikony i nazwy z klienta League | feat: icons and names from the League client |
| feat: ekran „Historia” | feat: "History" screen |
| feat: zasobnik, autostart i pokazywanie okna | feat: tray icon, autostart and showing the window |
| feat: import historii i uzupełnianie braków | feat: history import and backfilling missing matches |
| feat: pierwsze uruchomienie i ustawienia | feat: first run and settings |
| feat: eksport i import danych do pliku ZIP | feat: exporting and importing data as a ZIP file |
| feat: aktualizacje z GitHub Releases i workflow wydania | feat: updates from GitHub Releases and the release workflow |
| chore: release 0.1.0 | chore: release 0.1.0 (bez zmian) |

- Filtr zawartości (tylko pliki tekstowe, bez ikon):
  - `src-tauri/src/lcu/finder.rs` — wartość stałej `TOKEN` zastąpiona tekstem zastępczym
    `TOKEN-Z-TESTOW-12345678` (testy w tym pliku odwołują się do stałej, więc przechodzą);
  - `docs/superpowers/plans/2026-12-22-deja-queue-app.md` — token w próbce wiersza poleceń
    zastąpiony tekstem `TOKEN-Z-TESTOW`; nick i fragment wyszukiwania jak w następnym punkcie;
  - nick użytkownika z League zastąpiony nazwą `Zębak#EUNE`, a fragmenty wyszukiwania w testach
    (cztery pierwsze litery nicku bez polskich liter) — fragmentem `zeba`, w siedmiu plikach:
    `src-tauri/src/db/players.rs` (komentarz o składaniu diakrytyków i test wyszukiwania, zapytania
    „zeba”, „ZEBA”, „Zębak”), `src-tauri/src/demo/mod.rs`,
    `src/lib/format.ts`, `src/lib/format.test.ts`, `src/components/Now.test.tsx`, plan budowy
    i `docs/odbior/0.1.0.md`;
  - identyfikatory meczów: sześć prawdziwych liczb z `src-tauri/tests/fixtures/*.json` i z testów,
    które je powtarzają (`src-tauri/tests/*.rs`, także w zapisie z podkreśleniami), zastąpione —
    w tej samej kolejności rosnącej — liczbami `3000000001` … `3000000006`.
- Sprawdzenie: liczba commitów, autorzy i daty bez zmian; dla każdego commita różnica drzewa
  ogranicza się do plików z tej listy; ponowne przeszukanie historii `main` i `feat/app` daje zero
  trafień dla wzorców tokenów, nicku, starego fragmentu wyszukiwania i któregoś ze starych
  identyfikatorów; testy (`cargo test`, `npm test`) przechodzą. Stary nick i stare identyfikatory
  nie występują w żadnym nowym dokumencie tury — skrypt czyszczący czyta je w czasie działania
  ze starego planu i ze starych fixture'ów.

### 9.2 CI

Plik `.github/workflows/ci.yml`: zadanie `ci` na `windows-latest` — checkout, Node 24 z pamięcią
podręczną npm, Rust stable z `rustfmt` i `clippy`, pamięć podręczna cargo, `npm ci`, `npm run check`,
`npm test`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test`, `npx tauri build --no-bundle`, przesłanie programu jako artefakt. Uruchamiany przy
pull requestach i wypchnięciach na `main`; powtarzone wypchnięcie przerywa poprzedni przebieg.
`.github/dependabot.yml`: npm, cargo i actions co tydzień.

### 9.3 Ochrona `main`

- `.github/ruleset-main.json`: cel `~DEFAULT_BRANCH`; reguły: zakaz usunięcia, zakaz wypychania
  siłowego, wymagany pull request z 1 zatwierdzeniem, wymagany stan `ci`; pominięcie: rola
  administratora repozytorium, tryb `always`. Stosowany jednokrotnie przez `gh api`.
- Ustawienia repozytorium przez `gh repo edit`: opis, tematy, zgłoszenia włączone, wiki i dyskusje
  wyłączone, scalanie tylko squash, usuwanie gałęzi po scaleniu.

### 9.4 Pliki publicznego repozytorium

`LICENSE` (MIT, „Copyright (c) 2026 TypowyPiteR”), `README.md` po angielsku (co to jest, zrzuty,
pobieranie i uruchomienie, funkcje, prywatność, gdzie są dane, aktualizacje, budowa ze źródeł,
struktura projektu, współpraca, licencja, zastrzeżenie o Riot Games), `CONTRIBUTING.md`,
`CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`, `.github/ISSUE_TEMPLATE/bug_report.yml`,
`.github/ISSUE_TEMPLATE/feature_request.yml`, `.github/ISSUE_TEMPLATE/config.yml`,
`.github/pull_request_template.md`. Zrzuty ekranu: cztery ekrany z trybu demo (`now.png`,
`postgame.png`, `history.png`, `settings.png`) w `docs/screenshots/`, 1400 × 860 px.

## 10. Dokumenty

- Projekt aplikacji: poprawki w miejscu, oznaczone „(zmienione 2026-12-22, tura napraw)”: [D7] bez
  tokena; [D11] nowy skład ustawień; [D14] pierwsze uruchomienie bez pytania o liczbę meczów, import
  20; [D19] ekran stanu z czterema wersjami; rozdz. 8.1 tego projektu — pasek okna; rozdz. 8.2 —
  kropka w trzech stanach; rozdz. 8.4 — „Historia” (kolejność listy, wiersz meczu, rozwinięty mecz);
  rozdz. 9 — reguły wyglądu („Zwycięstwo / Porażka”, znak); rozdz. 10 — aktualizacje bez tokena;
  rozdz. 11 i 15 — kryterium pamięci prywatnej poniżej 200 MB; rozdz. 15 pkt 5 i 7 zgodnie
  ze zmianami.
- `docs/release.md`: bez tokena; nowa uwaga o ikonie (po zmianie plików ikon lokalnie
  `cargo clean -p dejavu-queue --release`); nowy rozdział „Konfiguracja repozytorium” (GitHub CLI,
  sekrety, zestaw reguł, ustawienia); wydanie: tag na końcowym commicie.
- `docs/odbior/0.1.0.md`: zmienione kryteria, anonimowe nazwy, usunięte wzmianki o tokenie GitHuba
  i repozytorium prywatnym, wyniki ponownego sprawdzenia po turze
  (rozmiar paczki, pamięć prywatna, sprawdzenia na żywo w trybie demo i na buildzie wydaniowym),
  lista sprawdzeń wymagających prawdziwego meczu.
- `README.md` — nowy, po angielsku (rozdz. 9.4).

## 11. Wykaz zgłoszeń

| Zgłoszenie i punkt | Gdzie w projekcie |
|---|---|
| 1/2 i 3/6 — nazwa trybu nie mieści się w wierszu | 7.5 |
| 1/3a — token GitHuba zbędny | 6.1 |
| 1/3b — ochrona repozytorium | 9.3 |
| 1/3c — licencja | U1, 9.4 |
| 1/3d — README ze zrzutami | U5, R18, 9.4 |
| 1/3e — commity po angielsku | U2, 9.1 |
| 1/3f — CONTRIBUTING | 9.4 |
| 1/3g — CI przy pull requestach | 9.2 |
| 1/3h — inne pliki publicznego repo | 9.4 |
| 1/3i — sprawdzenie historii gita | 9.1 |
| 1/4 — import tylko przy pierwszym uruchomieniu | 6.2 |
| 1/5 — „Folder danych” w jednej grupie z „Usuń wszystkie dane” | 7.3 |
| 1/6 — słownictwo ustawień | 7.3, 8 |
| 1/7 — tłumaczenia i skrypt | 8 |
| 1/8 — kwadratowy „X” ustawień | 7.3 |
| 1/9 — zbędne podpowiedzi | 7.3, 7.4 |
| 2/1 — znak w pasku jak ikona aplikacji | 7.1 |
| 2/2 — pierwsze uruchomienie bez wyboru liczby meczów | 6.2, 7.4 |
| 3/1 — przyciski „Zapisz” i „Usuń” w polu notatki | 7.5, 7.6 |
| 3/2 — większa strzałka rozwijania | 7.5 |
| 3/3 — bez „Runy: ten tryb ich nie używa” | 7.5 |
| 3/4 — bez plakietki „Pierwszy mecz” | 7.5 |
| 3/5 — ikony zaklęć w rozmiarze przedmiotów | 7.5 |
| 3/7 — pola statystyk: cztery + „Pierwsza krew”, czas meczu w wierszu | 6.4, 7.5 |
| 3/8 — dymek przedmiotu bez ceny i nieucinany | 7.5 |
| 3/9 — „Historia” od ostatnich gier | 6.4 |
| 3/10 — ładniejszy ekran spoczynku, ukryte tytuły kolumn | 7.2 |
| 3/11 — okno ustawień z paskiem okna | 7.3 |
| 3/12 — „+” w rozmiarze pola notatki | 7.5 |
| 3/13 — proporcje pól podsumowania | 7.5 |
| 3/14 — plakietka postaci do trzech | 7.5 (potwierdzenie zrzutem) |
| 3/15 — „Historia” w pasku jako sama ikona | 7.1 |
| 3/16 — zębatka podświetlona przy otwartych ustawieniach | 7.1 |
| 3/17 — plakietki wyśrodkowane pionowo | 7.5 |
| 3/18 — „Zwycięstwo / Porażka” | U11, 7.5, 7.6 |
| 4/1 — ekrany stanu: czekanie, klient wyłączony, błąd | 6.3, 7.2 |
| znaleziska: pamięć | U3, 10 |
| znaleziska: ikona w zbudowanym programie | 10 |
| znaleziska: odbiór 0.1.0 i tag | 9.1, 10 |
| znaleziska: katalog `probe/` | R22 |
| znaleziska: jednokrotne ponowne pokazanie ukrytego okna | bez zadania — w powtórzonych próbach nie wystąpiło; pozostaje zapisane w odbiorze jako obserwacja niewyjaśniona, do zgłoszenia, gdy się powtórzy |
| znaleziska: odbiór wspomina token i prywatne repozytorium | 10 |

## 12. Weryfikacja

- Każde zadanie: najpierw test, który nie przechodzi, potem zmiana; na końcu zadania
  `npm test`, `npm run typecheck`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test` — wszystko czysto — i commit po angielsku.
- Wygląd: po każdym etapie interfejsu zrzuty ekranu z trybu demo (debug port 9222) na szerokościach
  okna 1400 i 760 px; pomiar pikselowy wyśrodkowania plakietek. Narzędzia pomocnicze (skrypty CDP
  do zrzutów i pomiarów, `memory.ps1` do pomiaru pamięci, zmiana rozmiaru okna) leżą poza
  repozytorium, w `%TEMP%\dq-tools` i `%TEMP%\dq-shots`; gdyby ich zabrakło, są odtwarzane
  przy pierwszym użyciu.
- Stan problemu: testy rdzenia na atrapie klienta; na żywo w trybie deweloperskim — zamknięcie klienta
  League (szara wersja) i zabicie klienta w trakcie (czerwona) — do sprawdzenia przez użytkownika.
- Tłumaczenia: test kompletności; ręczne przełączenie na angielski w demo i zrzut.
- Pamięć: `memory.ps1` na buildzie wydaniowym — suma bajtów prywatnych wszystkich procesów
  aplikacji poniżej 200 MB.
- Historia gita: rozdz. 9.1 „Sprawdzenie”.
- CI: pierwszy przebieg na GitHubie po wypchnięciu (na życzenie użytkownika).
- Na końcu: build wydaniowy (`cargo clean -p dejavu-queue --release` przed budową), odbiór
  użytkownika na skróconej liście, przegląd całej gałęzi przez świeżego recenzenta.

## 13. Co zostaje wykonawcy

- Dokładne angielskie brzmienie tekstów, dla których projekt podaje tylko polskie.
- Dokładne wartości pikselowe nowości (ikony stanów, wcięcie drugiej linii wiersza, odstępy w oknie
  ustawień), do sprawdzenia na zrzutach.
- Podział pracy interfejsu na zadania i kolejność kroków wewnątrz etapów.
- Treść formularzy zgłoszeń i szablonu pull requesta.
- Numer roli administratora w zestawie reguł — do odczytania z API GitHuba przed zastosowaniem.
- Nazwa stanu wymagającego sprawdzenia w zestawie reguł — do odczytania z pierwszego przebiegu CI.

## 14. Ryzyka

- Przepisanie historii zmienia wszystkie hasze; gałąź zapasowa pozwala wrócić. Przepisanie jest
  przed wszystkimi pozostałymi zadaniami, więc żadna praca nie powstaje na starych haszach.
- Zapytania kontenerowe wymagają WebView2 na Chromium 105+ — Windows 11 ma nowszą.
- `include_str!` wiąże rdzeń z plikami w `src/i18n/`; test kompletności pilnuje obecności kluczy
  w obu plikach.
- Koszt minut GitHub Actions na Windows: jeden przebieg CI to kilka minut; artefakt buildu wydaniowego
  jest potrzebny tylko do potwierdzenia, że program się buduje.
- Zestaw reguł może zablokować właściciela, gdyby rola nie została rozpoznana jako pominięcie —
  dlatego stosowany jest po pierwszym wypchnięciu i sprawdzany bezpośrednim wypchnięciem.
