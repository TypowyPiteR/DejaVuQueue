# Déjà Queue — projekt aplikacji

- **Status:** zatwierdzony przez użytkownika 2026-12-22 (brak kodu)
- **Data:** 2026-12-22
- **Repozytorium:** `TypowyPiteR/DejaVuQueue` (prywatne), folder lokalny `C:\repos\WhoDidIPlayLOL`
- **Nazwa:** „Déjà Queue” w interfejsie i dokumentacji; `DejaVuQueue` w nazwach technicznych (pakiety, pliki, identyfikatory)

W dokumencie rzeczy ustalone przez użytkownika są oznaczone **[U]**, a decyzje przyjęte przeze mnie podczas rozpoznania i bez wyraźnej zgody — **[D]**. Jeśli w opisie zachowania nie ma oznaczenia, jest to szczegół wykonawczy.

## 1. Cel

Lokalna aplikacja dla Windows, która sama wykrywa, że użytkownik wszedł do gry w League of Legends, i podczas ładowania pokazuje, z kim gra oraz czy już z tymi osobami grał: kiedy, na jakiej postaci, w jakim trybie, z jakim wynikiem i statystykami. Po meczu pozwala dopisać notatkę do każdego gracza. Całość służy temu, żeby poznawać powtarzających się graczy.

## 2. Zakres

### Cele

- Wykrywanie wejścia do gry bez udziału użytkownika **[U]**.
- Ekran „Teraz” z sojusznikami i przeciwnikami oraz historią wspólnych meczów **[U]**.
- Zapisywanie także wrogów: każdy wspólny mecz pamięta, czy gracz był sojusznikiem, czy przeciwnikiem **[U]**.
- Ekran „Koniec gry” z szybkim dodawaniem notatek; zapis klawiszem Enter albo przyciskiem **[U]**.
- Ekran „Historia”: wyszukiwarka graczy, strona gracza, wspólne mecze z rozwijanymi szczegółami z tego meczu **[U]**.
- Tylko dane z konkretnych meczów i rzeczy z nich policzone; bez aktualnego rankingu i mistrzostwa postaci **[U]**.
- Aplikacja lokalna, działa w tle od startu Windows, dane w lokalnej bazie **[U]**.
- Dystrybucja jako zip z GitHuba do uruchomienia bez instalatora **[U]**.
- Autoaktualizacja z GitHub Releases **[U]**.
- Budowa w Tauri (Rust + WebView2) **[U]**.

### Poza zakresem w pierwszej wersji

- Nakładka na grę (użytkownik: „może kiedyś”).
- Dostęp z telefonu i z innych komputerów.
- Hosting na Mikrusie i jakikolwiek serwer.
- Oś czasu meczu (wykres złota, kto kogo zabił, kolejność umiejętności).
- Aktualny ranking, mistrzostwo postaci, ostatnie mecze gracza spoza wspólnych meczów.
- Interfejs w innych językach niż polski.
- Systemy inne niż Windows.

### Anty-cele

- Wysyłanie danych o graczach gdziekolwiek poza komputer użytkownika **[U: „nie gromadzić danych”]**.
- Użycie oficjalnego API Riot i klucza deweloperskiego (klucz wygasa co 24 h, a biblioteka `lol-stats-api` opakowuje endpointy, których Riot już nie ma).
- Wpływ na grę: cokolwiek poza odczytem z klienta League (klikanie, zapisywanie, automatyzacja).
- Ręczne przełączanie „Teraz” / „Koniec gry”: te stany zmieniają się same **[U]**.

## 3. Użytkownik i sytuacja

Jeden użytkownik, własny komputer z Windows 11, klient League w wersji pl_PL, serwer EUNE. Gra m.in. w tryb „ARAM: Chaos”. Aplikacja stoi na dużym oknie obok gry albo zwinięta do zasobnika między meczami.

## 4. Ustalenia użytkownika i decyzje przyjęte

### Ustalone przez użytkownika **[U]**

- Widok podczas ładowania: osobne okno na tym samym komputerze, na dużym oknie.
- Wrogowie są zapisywani; słowa to „Sojusznik” i „Przeciwnik”.
- Praca w tle od startu Windows i lokalna baza danych.
- Interfejs ma wyglądać porządnie; trzy ekrany w makiety uznane za gotowe do produkcji.
- Wynik i bilans są z perspektywy użytkownika; K/D/A to statystyki danego gracza z tamtego meczu.
- Notatki zapisuje Enter albo przycisk „Zapisz”; kosz jest w każdym otwartym polu: przy nowym wpisie czyści pole i je zamyka, przy edycji usuwa zapisaną notatkę.
- W pasku okna nie ma zakładek: „Teraz” i „Koniec gry” przełączają się same po wykryciu gry, jedyny przycisk to „Historia”.
- W ciele okna nie ma pasków stanu, daty, nazwy aplikacji ani przycisku „Zamknij”.
- Znacznik „K/D/A” przy każdej wartości K/D/A.
- Przedmioty w układzie jak w grze: 3 przedmioty i slot dodatkowy, pod spodem 3 przedmioty; równe odstępy.
- Pola statystyk: duża liczba wyśrodkowana u góry, mały podpis pod nią.
- Zip bez instalatora; autoaktualizator z GitHuba; Tauri.
- Nasłuch ma nie floodować, nie powodować spadków płynności i nie narażać konta na bana.
- Import starej historii: aplikacja pyta, ile meczów pobrać (0, 50, 100, 200 albo wszystkie).
- Miejsce zapisu danych wybiera użytkownik; przenoszenie danych ma być możliwe przez spakowanie, bez wchodzenia w ukryte foldery.
- Szczegóły importu: do wyboru 0, 50, 100, 200 albo wszystkie mecze; domyślnie 50; pobieranie w tle z przerwą między zapytaniami; przycisk ponownego importu w ustawieniach. Liczby do wyboru i domyślna wartość są moją propozycją w ramach tej decyzji.
- Szczegóły folderu danych: przy pierwszym uruchomieniu aplikacja proponuje folder `dane` obok programu i pozwala wskazać inny, na przykład w OneDrive; zmiana folderu w ustawieniach przenosi istniejące dane; ustawienia mają też eksport i import wszystkich danych do jednego pliku ZIP. Proponowany folder domyślny i plik ZIP są moją propozycją w ramach tej decyzji.

### Przyjęte przeze mnie **[D]** — do potwierdzenia lub zmiany

- **[D1] Nasłuch:** połączenie WebSocket do klienta i reakcja na zmiany fazy push; odpytywanie co 5 s tylko jako awaria; gdy klienta nie ma, sprawdzanie co 5 s, czy proces istnieje.
- **[D2] Gra wykryta przy otwartej „Historia”:** aplikacja sama przechodzi na „Teraz”. Do „Historii” wraca się jednym kliknięciem.
- **[D3] Notatka** należy do konkretnego meczu i konkretnego gracza. Edycja zmienia treść; nie ma historii wersji.
- **[D6] Wiele kont:** każdy mecz jest przypisany do konta, na którym rozegrano grę. Widok dotyczy konta zalogowanego w kliencie.
- **[D7] Aktualizacje:** sprawdzanie przy starcie i co 6 h, z najnowszego Release na GitHubie; token GitHuba (repozytorium prywatne) tylko do odczytu, trzymany w Menedżerze poświadczeń Windows.
- **[D8] Przyciski okna:** krzyżyk chowa okno do zasobnika, kreska minimalizuje do paska zadań; zakończenie aplikacji jest w menu zasobnika.
- **[D9] Autostart:** klucz rejestru bieżącego użytkownika, domyślnie włączony; przełącznik w ustawieniach.
- **[D10] Zasobnik:** ikona z menu „Otwórz”, „Historia”, „Ustawienia”, „Zakończ”. Gdy gra zostanie wykryta, a okno jest schowane, okno samo się pokazuje.
- **[D11] Ustawienia:** mały panel z ikony zębatki w pasku okna: autostart, sprawdzanie aktualizacji, token GitHuba, „Importuj historię” (z wyborem liczby meczów), „Folder danych” (obecna ścieżka, zmiana z przeniesieniem danych, otwórz folder), „Eksportuj dane do pliku ZIP”, „Importuj dane z pliku ZIP”, „Usuń wszystkie dane”.
- **[D14] Pierwsze uruchomienie:** krótkie okienko z dwoma pytaniami wynikającymi z decyzji użytkownika — gdzie trzymać dane (proponowany folder `dane` obok programu, przycisk wyboru innego) i ile meczów pobrać z historii (0, 50, 100, 200, wszystkie; domyślnie 50).
- **[D12] Dane historyczne tylko z klienta League**, bez internetu; ikony i nazwy przedmiotów są pobierane z klienta i cache'owane na dysku.
- **[D13] Stan połączenia:** mała kropka przy nazwie w pasku okna — zielona, gdy klient League jest połączony, szara, gdy nie działa. To jedyna oznaka stanu w interfejsie; reszta pasków stanu została usunięta na życzenie użytkownika.
- **[D15] Uzupełnianie braków przy każdym połączeniu:** przy każdym połączeniu z klientem aplikacja porównuje najnowsze strony indeksu historii z bazą i pobiera brakujące mecze tym samym mechanizmem co import. Zabezpiecza to mecze, których nie udało się zapisać od razu: klient zamknięty zaraz po grze, aplikacja nie działała w trakcie meczu.
- **[D16] Zapis meczu zaczyna się przy wykryciu gry:** przy starcie meczu zapisywany jest szkielet meczu (`game_id`, konto, kolejka, data, gracze z drużynami i postaciami z `gameflow/session`), a statystyki są dokładane później. Notatka wpisana zaraz po grze zawsze wskazuje istniejący mecz.
- **[D17] Zakres zapisywanych gier** (potwierdzone 2026-12-22): zapisywane są wszystkie mecze League of Legends zalogowanego konta, w których oprócz użytkownika gra choć jeden człowiek: rankingowe, normalne, ARAM, co-op vs AI (ludzie tak, boty nie), Arena i inne tryby z większą liczbą drużyn, gry własne. Pomijane: uczestnicy bez `puuid` (boty), TFT, powtórki (faza `Replay`), oglądanie (`Watching`), samotny trening. Import stosuje te same filtry.
- **[D18] Sojusznik / przeciwnik** znaczy „ta sama drużyna co użytkownik” / „inna drużyna”, także przy więcej niż dwóch drużynach. Ekran „Teraz” pokazuje kolumnę sojuszników i kolumnę przeciwników o liczbie kart zgodnej z trybem.
- **[D19] „Teraz” w spoczynku** (potwierdzone 2026-12-22): między grami ekran „Teraz” ma tytuły kolumn „Sojusznicy” i „Przeciwnicy” oraz jedną wyśrodkowaną linijkę: „Czekam na rozpoczęcie gry”, a gdy klient nie działa, „Klient League nie jest uruchomiony”. Nic poza tym.
- **[D20] „Koniec gry” zostaje do początku następnej gry** albo do otwarcia „Historia”. Wpisany, niezapisany tekst nie przepada: gdy ekran ma zostać zastąpiony, tekst z pól jest zapisywany automatycznie.
- **[D21] Okno pokazuje się samo** (patrz [D10]) tylko przy meczu, który będzie zapisany według [D17]; powtórka i TFT go nie wywołują.

## 5. Odkrycia techniczne (klient League 16.24, EUNE, Windows 11; stan na 2026-12-21/22)

Wszystko poniżej sprawdzone odczytami na uruchomionym kliencie, o ile nie napisano inaczej.

### 5.1 Połączenie z klientem (LCU)

- Działa tylko przy uruchomionym `LeagueClient.exe` / `LeagueClientUx.exe`. Klient zostaje uruchomiony także w trakcie meczu.
- Poświadczenia są w wierszu poleceń procesu `LeagueClientUx.exe`: `--app-port=<port>` i `--remoting-auth-token=<token>`. Na tym komputerze plik `lockfile` (`C:\ProgramData\Riot Games\Metadata\league_of_legends.live\league_of_legends.live.lockfile`) czyta się jako pusty, więc nie jest źródłem poświadczeń.
- Token kończy się cudzysłowem albo spacją. Wyrażenie `\S+` łapie o jeden znak za dużo i każde zapytanie zwraca `401 CREDENTIALS_INVALID`; trzeba ograniczyć znaki do `[^"\s]+`.
- Wiersz poleceń zawiera też inne lokalne tokeny (`--riotclient-auth-token`, blob `--riotgamesapi-settings`). Nie wolno ich logować ani nigdzie zapisywać.
- Zapytania: `https://127.0.0.1:<port><ścieżka>`, autoryzacja Basic `riot:<token>`, certyfikat self-signed.
- WebSocket: `wss://127.0.0.1:<port>/` z tą samą autoryzacją. Klient udostępnia 881 zdarzeń, w tym `OnJsonApiEvent_lol-gameflow_v1_gameflow-phase` (zmiana `/lol-gameflow/v1/gameflow-phase`); lista zdarzeń ma pustą czarną listę. Nie sprawdzone na żywo: dokładny format ramki i to, czy zdarzenia przychodzą bez subskrypcji. Do potwierdzenia w pierwszym kroku budowy.

### 5.2 Endpointy i kształty danych

| Zastosowanie | Endpoint | Co zwraca |
|---|---|---|
| Faza gry | `GET /lol-gameflow/v1/gameflow-phase` | tekst: `Lobby`, `Matchmaking`, `ReadyCheck`, `ChampSelect`, `GameStart`, `InProgress`, `WaitingForStats`, `EndOfGame`, `None`, `Replay` |
| Bieżący mecz | `GET /lol-gameflow/v1/session` | `phase`; `gameData.gameId`; `gameData.queue.{id,description,mapId}`; `gameData.teamOne[]` i `gameData.teamTwo[]` po 5 graczy: `puuid`, `summonerId`, `championId`; `gameData.playerChampionSelections[]` (10 × `championId`, `puuid`). `teamOne` to drużyna zalogowanego gracza. Uwaga: w `Lobby` zwraca dane poprzedniego meczu, więc zawsze porównywać `gameId`. |
| Zalogowane konto | `GET /lol-summoner/v1/current-summoner` | `puuid`, `gameName`, `tagLine`, `summonerId`, `summonerLevel` |
| Nazwa gracza | `GET /lol-summoner/v1/summoners/{summonerId}` | `gameName`, `tagLine`, `puuid`. Wariant seryjny `GET /lol-summoner/v2/summoners?ids=[...]` oczekuje `summonerId` (uint64), nie `puuid`; z `puuid` zwraca 400. |
| Historia — indeks | `GET /lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=20` | `games.gameCount`, `games.games[]`: `gameId`, `gameCreation` (ms), `gameDuration` (s), `gameMode`, `gameType`, `queueId`, `mapId`, `gameVersion`. Parametry `start`/`count` dają 400. Indeks zawiera tylko wiersz zalogowanego gracza. |
| Historia — pełny mecz | `GET /lol-match-history/v1/games/{gameId}` | `participantIdentities[]` (10): `participantId`, `player.{puuid, gameName, tagLine, summonerId}`; `participants[]` (10): `participantId`, `championId`, `spell1Id`, `spell2Id`, `teamId` (100/200), `timeline.{lane,role}`, `stats` (118 pól); `teams[]`: `teamId`, `win` (`"Win"` / `"Fail"`), wieże, inhibitory, smoki, barony; `queueId`, `mapId`, `gameDuration`, `gameCreation`, `gameVersion`, `gameModeMutators` |
| Ostatnio grani | `GET /lol-match-history/v1/recently-played-summoners` | lista: `puuid`, `gameName`, `tagLine`, `championId`, `gameId`, `teamId`, `gameCreationDate` (użytkownik miał 176 pozycji) |
| Oś czasu | `GET /lol-match-history/v1/game-timelines/{gameId}` | `frames[]` co minutę: `timestamp`, `events[]` (`CHAMPION_KILL`, …), `participantFrames` (gold, xp, cs, position). Poza zakresem v1. |
| Kolejki | `GET /lol-game-queues/v1/queues` | 105 kolejek: `id`, `description`, `shortName`, `mapId`. Np. 2400 „ARAM: Chaos” (mapa 12), 450 „ARAM”, 420 „Rankingowa solo/duet”, 430 „Wybór w ciemno”, 440 „Rankingowa elastyczna”, 490 „Szybka Gra”. |
| Statyczne dane | `GET /lol-game-data/assets/v1/items.json`, `summoner-spells.json`, `perks.json`, `champion-summary.json`, `champions/{id}.json` | polskie nazwy, ceny, `iconPath`. 863 przedmiotów, 39 zaklęć, 103 runy, 262 postacie. |

`stats` uczestnika zawiera m.in.: `item0`–`item6` (identyfikatory; `item6` to przedmiot dodatkowy), `champLevel`, `kills`, `deaths`, `assists`, `win`, `goldEarned`, `goldSpent`, `totalDamageDealtToChampions`, `magicDamageDealtToChampions`, `physicalDamageDealtToChampions`, `trueDamageDealtToChampions`, `totalDamageTaken`, `damageSelfMitigated`, `totalHeal`, `timeCCingOthers`, `visionScore`, `wardsPlaced`, `wardsKilled`, `totalMinionsKilled`, `turretKills`, `inhibitorKills`, `doubleKills`…`pentaKills`, `largestKillingSpree`, `longestTimeSpentLiving`, `firstBloodKill`, `firstTowerKill`, `perk0`–`perk5`, `perkPrimaryStyle`, `perkSubStyle`.

### 5.3 Ikony i nazwy bez internetu

- Portret postaci: `GET /lol-game-data/assets/v1/champion-icons/{championId}.png` (sprawdzone: 200, `image/png`; Jinx = 222).
- Ikona przedmiotu: pole `iconPath` z `items.json`, np. `/lol-game-data/assets/ASSETS/Items/Icons2D/3031_Marksman_T3_InfinityEdge.png`. Ścieżka `/lol-game-data/assets/v1/item-icons/{id}.png` nie istnieje (400).
- Ikona zaklęcia: `iconPath` z `summoner-spells.json`, np. `/lol-game-data/assets/DATA/Spells/Icons2D/Summoner_flash.png`.
- Ścieżki serwowane są przez klienta z tą samą autoryzacją. Nazwa przedmiotu 3031 po polsku w kliencie to „Ostrze Nieskończoności” — nazwy w aplikacji mają pochodzić z klienta, nie z makiety.

### 5.4 Ograniczenia

- LCU to interfejs nieoficjalny: Riot go nie dokumentuje i może zmienić bez zapowiedzi. Stąd mapowanie odpowiedzi ma być odizolowane i pokryte testami na zapisanych próbkach.
- W „ARAM: Chaos” (2400) runy (`perk*`) i delty na minutę w `timeline` są puste — ten tryb ich nie używa.
- Rankingu sprzed meczu nie da się uzyskać.
- W rankedowym champ select drużyna przeciwna bywa ukryta do startu gry. Kolumna „Przeciwnicy” wypełnia się, gdy dane się pojawią.
- Statystyki meczu pojawiają się w historii z opóźnieniem po zakończeniu gry (najpewniej sekundy do minut; do zmierzenia).
- Głębokość historii dostępnej z klienta nieznana; konto testowe miało 21 meczów.

## 6. Rozważane podejścia

### 6.1 Technologia

| | A. Tauri 2 (Rust + WebView2) — **wybrane [U]** | B. Electron (Node.js + Chromium) | C. .NET + WebView2 (C#) |
|---|---|---|---|
| Rozmiar zipa | kilka MB | ok. 70–100 MB | 100–150 MB (samodzielny pakiet) |
| Narzędzia na komputerze dewelopera | do zainstalowania: Rust (rustup, MSVC) i Build Tools Visual Studio, łącznie kilka GB | już są (Node 26) | SDK .NET do zainstalowania |
| Języki | Rust + TypeScript | TypeScript | C# + TypeScript |
| Okno bez ramki, zasobnik, autostart | wbudowane | wbudowane | do złożenia ręcznie |
| Aktualizator | oficjalna wtyczka | do zrobienia lub pakiet firmowy | do zrobienia |
| Zużycie pamięci | ok. 60–150 MB przy widocznym oknie | ok. 150–250 MB | zbliżone do Tauri |
| Nakładka w przyszłości | możliwa (okno przezroczyste, zawsze na wierzchu) | możliwa, najbardziej dojrzała | możliwa |

Wybrano A: najmniejszy zip pasujący do „pobierz i uruchom”, wbudowany aktualizator oraz zainteresowanie użytkownika Rustem. Kosztem jest jednorazowa instalacja narzędzi i praca w dwóch językach.

### 6.2 Sposób nasłuchu klienta

- **WebSocket jako podstawa, odpytywanie co 5 s jako awaria [D1]** — wybrane. Zapytania lecą tylko przy zmianie stanu (kilkanaście na mecz), brak stałego ruchu.
- Odpytywanie co 1–2 s: prostsze, stosowane przez część nakładek, koszt lokalnego zapytania jest znikomy, ale generuje stały ruch i wykrywa zmianę z opóźnieniem do interwału. Odrzucone na rzecz WebSocketu ze względu na wymaganie użytkownika o brak floodu.
- Wyłącznie WebSocket bez awaryjnego odpytywania: ryzyko utknięcia po zerwaniu połączenia. Odrzucone.

### 6.3 Dystrybucja i aktualizacje

- **Zip + wbudowany aktualizator Tauri** — wybrane [U]. Aktualizator Tauri wymaga własnego podpisu aktualizacji (para kluczy narzędzia `tauri signer`), niezależnego od podpisu Windows.
- Sam zip bez aktualizatora: mniej części, ale ręczna podmiana folderu. Odrzucone po pytaniu użytkownika o autoaktualizator.
- Instalator: odrzucony przez użytkownika (wymagałby podpisu, by Windows mu ufał).

Fakt do przekazania: niepodpisany `.exe` rozpakowany z pobranego zipa pokazuje przy pierwszym uruchomieniu ostrzeżenie Windows SmartScreen; pomija się je przez „Więcej informacji → Uruchom mimo to”. Pliki pobrane przez samą aplikację nie dostają tego znacznika, więc po aktualizacji ostrzeżenie nie wraca.

## 7. Architektura

### 7.1 Złożenie

Aplikacja Tauri 2 z dwiema częściami:

- **Rdzeń w Ruście**: pilnuje procesu klienta League, trzyma połączenie LCU, prowadzi stan gry, zapisuje i czyta SQLite, cache'uje ikony, obsługuje aktualizacje, autostart i zasobnik.
- **Interfejs w TypeScript w WebView2**: trzy ekrany, pasek okna, ustawienia; rozmawia z rdzeniem wyłącznie przez komendy i zdarzenia Tauri. Interfejs sam nie odpytuje klienta League.

### 7.2 Moduły rdzenia

| Moduł | Odpowiedzialność |
|---|---|
| `client_finder` | znajduje proces `LeagueClientUx.exe`, wyciąga port i token, pilnuje cyklu życia klienta |
| `lcu` | klient HTTPS (self-signed, Basic) i WebSocket; ponawianie z rosnącym odstępem |
| `gameflow` | automat stanów wg fazy; wykrywa nowy `gameId`; emituje zdarzenia „mecz rozpoczęty”, „statystyki dostępne”, „mecz zapisany” |
| `matches` | pobiera indeks i pełne mecze, mapuje odpowiedzi LCU na model aplikacji |
| `store` | SQLite: schemat, migracje, zapytania |
| `notes` | tworzenie, edycja, usuwanie notatek |
| `assets` | nazwy i ikony z klienta; pamięć podręczna na dysku |
| `updater` | sprawdzanie i instalacja aktualizacji |
| `app` | okno, zasobnik, autostart, ustawienia, IPC |

### 7.3 Automat stanów gry

1. **Klient nie działa** — sprawdzanie co 5 s, czy proces istnieje.
2. **Klient działa, brak gry** (`Lobby`, `Matchmaking`, `ReadyCheck`, `None`) — interfejs pokazuje „Teraz” w spoczynku [D19] albo „Historia”, jeśli użytkownik ją otworzył. Po każdym nawiązaniu połączenia z klientem uruchamiane jest uzupełnianie braków [D15]: porównanie indeksu historii z bazą i pobranie brakujących meczów.
3. **Mecz rozpoczęty** (`ChampSelect` albo nowy `gameId`): pobierz `gameflow/session` i zalogowane konto; oceń wg [D17], czy mecz jest zapisywany; jeśli tak, zapisz szkielet meczu [D16] i nazwy graczy, zbuduj ekran „Teraz”, pokaż okno, gdy było schowane [D10] [D21], przełącz z „Historia” na „Teraz” [D2]. Dopisuj dane, gdy się zmieniają (postacie, drużyna przeciwna).
4. **W trakcie gry** (`GameStart`, `InProgress`) — „Teraz” bez zmian.
5. **Koniec gry** (`WaitingForStats`, `EndOfGame`): pokaż „Koniec gry” z polami notatek od razu; równolegle pytaj o pełny mecz (`/lol-match-history/v1/games/{gameId}`) z rosnącym odstępem do 10 minut; po sukcesie uzupełnij szkielet o statystyki i wylicz podsumowania. Gdy 10 minut minie bez sukcesu, mecz zostaje w bazie jako szkielet i dokończy go uzupełnianie braków [D15].
6. **Fazy ignorowane:** `Replay` i `Watching` nie zmieniają ekranu i niczego nie zapisują; mecz, który według [D17] nie jest zapisywany (np. TFT), też nie zmienia ekranu.
7. „Koniec gry” zostaje do początku następnego zapisywanego meczu albo do otwarcia „Historia” [D20]; powrót do punktu 2 następuje po nim.

Mecz jest identyfikowany przez `gameId`. Ten sam `gameId` widziany ponownie nie może zostać zapisany drugi raz. Zapis szkieletu i uzupełnianie braków są idempotentne.

### 7.4 Model danych (SQLite)

Tabela może ulec szczegółowym zmianom wykonawczym; relacje są ustalone.

- **`account`** — konta, na których grano (`puuid` PK, `game_name`, `tag_line`, `last_seen_at`). [D6]
- **`player`** — każdy gracz, z którym było wspólnego meczu (`puuid` PK, `game_name`, `tag_line` z ostatniego spotkania, `first_seen_at`, `last_seen_at`). Identyfikatorem jest `puuid`, nie nazwa, bo nazwę można zmienić.
- **`match`** — mecz (`game_id` PK, `account_puuid`, `created_at`, `duration_s`, `queue_id`, `queue_name`, `map_id`, `game_mode`, `owner_team`, `owner_win`, `game_version`, `stats_fetched_at` puste, dopóki nie pobrano pełnego meczu, `imported_at`). Mecz może istnieć jako szkielet bez statystyk [D16].
- **`match_player`** — występ gracza w meczu (`game_id`, `puuid`, `team`, `is_owner`, `champion_id`, `kills`, `deaths`, `assists`, `win`, `spell1_id`, `spell2_id`, `perk0`–`perk5`, `perk_primary_style`, `perk_sub_style`, `stats_json` z resztą pól statystyk). Klucz (`game_id`, `puuid`). Tylko uczestnicy z `puuid`; boty nie trafiają do bazy [D17].
- **`note`** — notatka (`id`, `puuid`, `game_id`, `text`, `created_at`, `updated_at`); unikalność (`puuid`, `game_id`). [D3]

Pojęcia wyliczane: „sojusznik / przeciwnik” = równość `team` gracza z `owner_team` [D18]; „ostatni wspólny mecz” = najnowszy `match` przed bieżącym; „mecze razem”, „sojusznik / przeciwnik”, „bilans”, „ostatnio”, „średnie K/D/A”, „postacie” — z wierszy `match_player` danego gracza w meczach danego konta. Wyliczenia K/D/A i bilansu pomijają mecze-szkielety bez statystyk.

### 7.5 Komendy i zdarzenia interfejsu

Nazwy mogą się zmienić; zakres jest ustalony.

- Interfejs → rdzeń: stan aplikacji i połączenia; dane „Teraz”; dane „Koniec gry”; lista graczy z frazą wyszukiwania; strona gracza; szczegóły meczu dla gracza; zapisz / usuń notatkę; odczyt i zapis ustawień; import historii; sprawdź i zainstaluj aktualizację; schow okno; zakończ.
- Rdzeń → interfejs: zmiana stanu połączenia lub fazy; aktualizacja „Teraz”; aktualizacja „Koniec gry”; postęp importu; postęp aktualizacji.

## 8. Zachowania ekranów

### 8.0 Pierwsze uruchomienie

Okienko startowe z dwoma pytaniami [D14]: folder danych i liczba meczów do zaimportowania. Odpowiedzi zapisują się w konfiguracji, a okienko nie wraca; obie rzeczy da się później zmienić w ustawieniach.

### 8.1 Pasek okna

Własny pasek bez ramki systemowej: po lewej znak i nazwa „DÉJÀ QUEUE”, po prawej przycisk „Historia” (zegar) oraz ikony: minimalizuj, maksymalizuj, zamknij. Stan połączenia z klientem pokazuje mała kropka przy nazwie: zielona — połączony, szara — klient nie działa [D13]. Krzyżyk chowa do zasobnika [D8]. Ikona zębatki otwiera ustawienia [D11].

### 8.2 „Teraz”

Dwie kolumny: „Sojusznicy” i „Przeciwnicy”. Karta gracza: portret bieżącej postaci i nick; notatka z ostatniego wspólnego meczu w linii z nickiem; dwa rzędy pól ze znacznikami-ikonami po lewej (szary wykres — łączne, złoty zegar — ostatni wspólny mecz):

- rząd 1: liczba wspólnych meczów; sojusznik / przeciwnik; bilans zwycięstw i porażek; czas od ostatniego meczu;
- rząd 2: relacja w ostatnim meczu; wynik użytkownika w tym meczu (WYGRANA / PRZEGRANA); K/D/A gracza ze znacznikiem; postać z tamtego meczu i tryb.

Dymek po najechaniu na kartę: „Wspólne mecze” — po jednym wierszu na mecz. Wszystkie karty tej samej wysokości; ekran mieści się w oknie bez przewijania; poniżej 1320 px szerokości jedna kolumna. Własna karta: nick z plakietką „Ty”. Gracz bez wspólnych meczów: sam portret i nick.

W spoczynku [D19] ekran ma same tytuły kolumn i jedną wyśrodkowaną linijkę: „Czekam na rozpoczęcie gry”, a gdy klient nie działa, „Klient League nie jest uruchomiony”. Liczba kart w kolumnach wynika z trybu [D18].

### 8.3 „Koniec gry”

Pojawia się sam po meczu. Nad sojusznikami karta podsumowania użytkownika (wynik, własne K/D/A, czas meczu). Karta każdego gracza: portret, nick, informacja o starszych notatkach; pola: wynik użytkownika, K/D/A gracza, liczba wspólnych meczów; pod nimi pole notatki. Kursor od razu w pierwszym polu. Enter zapisuje i przechodzi do następnego gracza, Tab pomija, Esc zamyka pole. Ikony: haczyk — zapisz, kosz — czyści nowe pole albo usuwa zapisaną notatkę, ołówek — edytuj. Edycja istniejącej notatki ma złote pole. Pole jest puste, dopóki statystyki nie będą dostępne; wtedy uzupełnia się bez odświeżania. Ekran zostaje do początku następnego zapisywanego meczu albo do otwarcia „Historia”; gdy ma zostać zastąpiony, a w polach jest niezapisany tekst, tekst jest zapisywany automatycznie [D20].

### 8.4 „Historia”

Otwierana przyciskiem z pasku; wraca się tym samym przyciskiem. U góry wyszukiwarka gracza. Po lewej lista graczy (portret z ostatniego wspólnego meczu, nick, liczba meczów, czas ostatniego meczu), po prawej strona gracza: nick, plakietki (postacie z liczbą meczów, pierwszy wspólny mecz, liczba notatek), pięć pól (mecze, sojusznik / przeciwnik, bilans, średnie K/D/A, ostatnio), lista wspólnych meczów jako bloki rozwijane po kliknięciu. Rozwinięty mecz: wyposażenie (3 + slot dodatkowy, potem 3 przedmioty; dwa zaklęcia; runy albo informacja, że tryb ich nie używa), grupy pól „Walka”, „Obrażenia”, „Ekonomia” z danymi tego gracza z tego meczu; pod spodem notatka albo przycisk „+”. Wszystkie wartości statystyk pochodzą z `match_player`.

## 9. Wygląd

Referencją są zaakceptowane makiety (pliki `win-teraz.html`, `win-koniec.html`, `win-historia.html` i ich źródła w `.superpowers/brainstorm/1301-1797878485/content/`: `now-layout-v23.html`, `postgame-notes-v11.html`, `people-list-v16.html`). Są one wzorem układu, kolorów i tekstów; dane w nich są przykładowe.

Ustalone reguły wyglądu:

- ciemny motyw: tło `#0b1119`, karta `#16222f`, pole `#0f1823`, linia `#22324a`, tekst `#e9edf3`, przygaszony `#8c9bb0`, złoty akcent `#c89b3c`, niebieski (sojusznik) `#4aa3f0`, czerwony (przeciwnik, przegrana) `#e3556a`, zielony (wygrana) `#4ecb71`;
- teksty zawodowe i spójne, podpisy dymków: „Liczba wspólnych meczów”, „Mecze jako sojusznik / przeciwnik”, „Twój bilans zwycięstw i porażek”, „Czas od ostatniego meczu”, „Relacja w ostatnim meczu”, „Twój wynik w ostatnim meczu”, „Statystyki gracza w ostatnim meczu”, „Postać i tryb w ostatnim meczu”, „Średnie K/D/A gracza w meczach z Tobą”;
- znaczniki wersalikami (SOJUSZNIK, PRZECIWNIK, WYGRANA, PRZEGRANA); liczba meczów jako „1 mecz / 2 mecze / 5 meczów”;
- portret w okręgu ze zdjęciem powiększonym o 8%, by okrąg wycinał w zdjęciu;
- najechane pole jest jaśniejsze od pola, ale ciemniejsze od najechanej karty;
- wiersze z podświetleniem mają własną ramkę i wewnętrzny odstęp; tekst znaczników wyśrodkowany wewnątrz własnego tła;
- przyciski notatek to ikony z nazwą w dymku otwieranym do góry; w panelu, który się przewija, dymki przy krawędziach są wyrównane do ikony od wnętrza panelu.

## 10. Aktualizacje

- Przy starcie i co 6 h [D7] aplikacja pyta GitHub Releases o najnowsze wydanie (`GET /repos/TypowyPiteR/DejaVuQueue/releases/latest` lub plik manifestu aktualizatora w assetach).
- Repozytorium jest prywatne: bez tokena zapytanie zwróci 404. Token (uprawnienie tylko do odczytu zawartości) podaje się w ustawieniach i trzymana w Menedżerze poświadczeń Windows [D7].
- Artefakt: zip z kompletnym folderem aplikacji dla `windows-x86_64` oraz manifest aktualizatora (`version`, `pub_date`, `platforms.windows-x86_64.{url, signature}`).
- Podpis aktualizacji: para kluczy `tauri signer`; klucz publiczny w aplikacji, prywatny w sekretach GitHub Actions.
- Aktualizacja podmienia tylko pliki programu i nie dotyka folderu danych.
- Nieudana aktualizacja nie może zepsuć działającej wersji: nowa wersja jest pobierana i weryfikowana przed podmianą; przy braku internetu aplikacja działa normalnie.

## 11. Wydajność, zużycie i bezpieczeństwo konta

- Ruch do klienta League tylko przy zmianie stanu; WebSocket z ponawianiem połączenia z rosnącym odstępem (1 s → 30 s); odpytywanie co 5 s wyłącznie, gdy WebSocket nie działa.
- Jedna gra = mniej niż 100 zapytań do klienta (fazy, sesja, nazwy, statyczne dane, pełny mecz).
- Aplikacja nie wykonuje żadnych zapisów do klienta League; wyłącznie `GET` i subskrypcja zdarzeń.
- Pamięć: cel poniżej 150 MB przy widocznym oknie i istotnie mniej przy schowanym; procesor w spoczynku bliski zera. Ikony są cache'owane na dysku i nie są pobierane ponownie.
- Import historii działa w tle. Koszt: jedno zapytanie o stronę indeksu na 20 meczów i jedno zapytanie o pełny mecz. 50 meczów to około 53 zapytania (przy przerwie 300 ms mniej niż pół minuty), 200 meczów to około 210 zapytań (około minuty i pół). Klient League wykonuje podobne zapytania, gdy użytkownik przewija własną historię meczów. Riot nie publikuje limitu ani progu dla takiego odczytu i nie znam jego wewnętrznych reguł, dlatego domyślna wartość jest niska (50), a pobieranie odbywa się z przerwami; większy zakres wybiera świadomie użytkownik.
- Eksport i import danych oraz zmiana folderu danych odbywają się lokalnie; aplikacja sama nie wysyła danych nigdzie.
- Konto: aplikacja nie używa oficjalnego API Riot ani klucza, niczego nie automatyzuje. Ryzyko bana za odczyt własnego klienta oceniam jako niskie, ale interfejs jest nieoficjalny i nie da się go zagwarantować.

## 12. Prywatność

- Dane o graczach (identyfikator `puuid`, nazwa, mecze, statystyki, notatki) leżą wyłącznie w folderze danych wybranym przez użytkownika: domyślnie `dane` obok programu. Zawartość folderu: baza, pamięć podręczna ikon, konfiguracja, logi.
- Folder danych można wskazać w folderze synchronizowanym (np. OneDrive). Aplikacja nie ma wtedy nic wspólnego z synchronizacją: to usługa użytkownika przenosi pliki. Ostrzeżenie pokazywane przy wyborze takiego folderu: nie uruchamiać aplikacji na dwóch komputerach naraz na tym samym folderze, bo drugi egzemplarz nie otworzy bazy albo usługa synchronizacji utworzy kopię konfliktu. Do jednorazowego przeniesienia danych służy eksport do pliku ZIP.
- Jedyny ruch wychodzący to GitHub przy sprawdzaniu i pobieraniu aktualizacji. Brak telemetrii.
- „Usuń wszystkie dane” w ustawieniach kasuje bazę i pamięć podręczną po potwierdzeniu.

## 13. Kwestie do potwierdzenia w pierwszym kroku budowy

1. Format zdarzeń WebSocket LCU i to, czy zmiany fazy przychodzą bez osobnej subskrypcji; w razie czego pozostaje odpytywanie co 5 s.
2. Czy aktualizator Tauri podmienia wersję przenośną bez instalatora. Plan awaryjny: aplikacja pobiera zip, weryfikuje podpis, rozpakowuje do folderu obok, przenosi stary plik i uruchamia nowy.
3. Wariant seryjny pobierania nazw (`summoner/v2/summoners?ids=` z `summonerId`).
4. Czas między końcem gry a dostępnością pełnego meczu w historii.
5. Obecność WebView2 na komputerze bez niej (wykrycie i komunikat).
6. Głębokość historii dostępnej z klienta i realny czas importu 200 meczów oraz całej historii.
7. Czy boty w danych meczu nie mają `puuid` (próbka meczu co-op vs AI) i jak poznać mecz TFT albo trening w `gameflow/session` oraz w historii (pole `queueId`, `mapId`, `gameMode`), żeby filtry z [D17] były pewne.

## 14. Co zostaje wykonawcy

- Struktura projektu, wybór i wersje skrzynek Rust (m.in. klient HTTPS z self-signed, SQLite, odczyt procesów), system budowania frontendu i ewentualny lekki framework.
- Szczegóły schematu SQL, indeksy i migracje.
- Podział na pliki w interfejsie, sposób przenosienia stylów z makiet, dokładne wartości odstępów.
- Format fixture'ów zapisanych z tego klienta (z anonimizacją danych osobowych) i zakres testów.
- Ikony zasobnika i znak aplikacji.
- Przebieg GitHub Actions: budowanie wersji przy tagu, podpis aktualizacji, publikacja zipa i manifestu.

Testy co najmniej: analiza wiersza poleceń (token zakończony cudzysłowem i spacją), automat stanów, mapowanie odpowiedzi LCU na fixture'ach, zapis meczu dokładnie raz, notatki, wyliczenia podsumowań, tryb awaryjny odpytywania.

## 15. Kryteria gotowości

1. Przy uruchomionym kliencie wejście do gry zmienia ekran na „Teraz” w ciągu 2 s od zmiany fazy; widać do 9 graczy z portretami, nazwami i historią.
2. Po meczu „Koniec gry” pojawia się sam; notatki zapisane Enterem i przyciskiem przetrwają restart.
3. Mecz z statystykami wszystkich 10 graczy jest zapisany najpóźniej 10 minut po zakończeniu, bez duplikatów.
4. „Historia” znajduje gracza po fragmencie nazwy i pokazuje wspólne mecze ze szczegółami.
5. Import wybranej liczby meczów zakończy się w tle bez zauważalnego obciążenia klienta; wybór 0 nie wysyła żadnego zapytania.
6. Zip rozpakowany do dowolnego folderu działa po dwukliku; zamykanie krzyżykiem chowa do zasobnika; autostart można wyłączyć.
7. Sprawdzenie aktualizacji działa z tokenem i bez internetu nie przeszkadza w pracy.
8. Rozmiar pakietu poniżej 15 MB; pamięć przy widocznym oknie poniżej 150 MB.
9. Zmiana folderu danych przenosi bazę bez utraty notatek; eksport do pliku ZIP i import z niego na drugim komputerze odtwarza wszystkie mecze i notatki; aktualizacja aplikacji nie rusza folderu danych.
10. Mecz, którego statystyk nie udało się pobrać zaraz po grze, jest uzupełniony po następnym uruchomieniu klienta; notatka z tego meczu jest widoczna od początku.
11. Mecz z botami zapisuje tylko ludzi; powtórka, oglądanie i TFT nie zmieniają ekranu i nie trafiają do bazy.
