# Lokalne API klienta League (LCU) — notatki

Stan na 2026-12-22: klient League 16.24 (EUNE), Windows 11. Wszystko poniżej sprawdzone na tym komputerze;
„na żywo” oznacza test przeciwko prawdziwemu klientowi.

## Połączenie

- HTTP: `https://127.0.0.1:<port>`, WebSocket: `wss://127.0.0.1:<port>/`. Uwierzytelnianie: Basic `riot:<token>`.
- Poświadczenia są tylko w linii poleceń procesu `LeagueClientUx.exe` (`--app-port`, `--remoting-auth-token`).
  Plik `lockfile` bywa pusty. Token zmienia się przy każdym uruchomieniu klienta — odpowiedź 401 znaczy
  „szukaj poświadczeń od nowa”, nie „błąd”.
- Klient ma certyfikat self-signed. Akceptujemy go wyłącznie dlatego, że oba klienta (HTTP i WS) łączą się
  na sztywny adres `127.0.0.1`, a HTTP nie chodzi za przekierowaniami.
- W fazie `None` endpoint `/lol-gameflow/v1/session` odpowiada 404. Po grze, w `Lobby`, sesja nadal zawiera
  identyfikator poprzedniego meczu — nowy mecz rozpoznajemy po zmianie `gameId`.
- Lista meczów jest zagnieżdżona: `{ "games": { "gameCount", "gameIndexBegin", "gameIndexEnd", "games": […] } }`.
  Liczba zwróconych meczów **nie jest** gwarantowana przez `endIndex` (to samo zapytanie `0..5` dało raz 6,
  raz 20 meczów) — stronicować po długości faktycznie zwróconej listy.
- **Historia ładuje się w kliencie leniwie (sprawdzone na żywo 2026-12-22):** `gameCount` to liczba meczów
  *strony*, nie konta. Klient mający załadowane 20 meczów dla każdego dalszego zakresu (`begIndex=20`,
  `begIndex=40`, zakres `0..49`) oddaje **tę samą pierwszą stronę** z `gameIndexBegin = 0` — nie pustą stronę
  i nie doładowuje dalszych meczów. Ten sam mecz 20 razy bez pauzy między stronami doprowadził do ~26 tys.
  zapytań w 5 minut, po czym lista w kliencie była pusta (`games: []`) przez kilkanaście minut i wróciła
  sama. Wniosek dla importu: koniec na pierwszej stronie znanej w całości, powtórzonej (`gameIndexBegin`
  mniejszy niż proszono albo ten sam pierwszy mecz) albo pustej; przerwa także między zapytaniami o strony;
  pierwsza strona bywa pusta — kilka prób z przerwą. Starsze mecze niż załadowane w kliencie nie są przez
  to API dostępne (formy `current-summoner`, `{puuid}` dają to samo; `a1/{accountId}` odpowiada 404).
  Pomiar importu z przerwą 300 ms: 20 meczów = 23 zapytania (kolejki, 2× strona indeksu, 20 pełnych meczów)
  w 6,6 s; 166 nowych graczy. Ponowny `run_import(50)` w aplikacji: 0 pobranych, 20 znanych, 62 ms.
- Kolejki z opisami: `/lol-game-queues/v1/queues` (`id`, `description` w języku klienta, `mapId`).
- Wpis listy meczów zawiera tylko uczestnika-właściciela; pełne 10 osób daje `/lol-match-history/v1/games/{id}`.
- `gameDuration` — liczba całkowita sekund; `gameCreation` — milisekundy od epoki; kolejki mają klucz `id`.
- Boty nie mają `puuid` (puste pole), a w ARAM: Chaos perki są zerami — typy czytają to przez wartości domyślne.

## WebSocket (zweryfikowane na żywo)

- Handshake z nagłówkiem `Authorization: Basic …` i certyfikatem self-signed działa.
- Subskrypcja: wysłać tekst `[5,"OnJsonApiEvent"]`. Zaraz po niej przychodzi pusta wiadomość (ignorowana).
- Zdarzenia mają kopertę-tablicę: `[8,"OnJsonApiEvent",{"data":…,"eventType":"Update","uri":"/lol-…/…"}]`
  (`8` = zdarzenie; w środku nie ma `eventName`). Parser przyjmuje też goły obiekt `{uri, eventType, data}`.
- Przy bezczynnym kliencie przychodzi kilka zdarzeń na minutę (aktualizacje, sesja, czat), więc filtrowanie
  po `uri` jest konieczne, a `data` zdarzeń spoza `/lol-gameflow/` bywa osobiste (czat, lista znajomych).
- **Niezweryfikowane jeszcze:** zdarzenie o `uri` `/lol-gameflow/v1/gameflow-phase` przy zmianie fazy gry.
  Podczas dwuminutowej sondy faza się nie zmieniła (klient był w `None`). Endpoint `/help` wymienia
  `OnJsonApiEvent_lol-gameflow_v1_gameflow-phase`, więc zdarzenie najpewniej istnieje.
- Przełącznik: `WS_PHASE_EVENTS` w `src-tauri/src/lcu/ws.rs`. `false` oznacza, że fazę podaje odpytywanie co 5 s
  (zadanie 9 obsługuje oba tryby).
- Jak dokończyć sprawdzenie: `cargo run --example ws_probe -- 120`, a w tym czasie wejść do lobby
  (lub do wyboru postaci). Oczekiwany wynik: linia „rozpoznana zmiana fazy: Lobby”. Gdy jej nie ma,
  a faza się zmieniła — ustawić `WS_PHASE_EVENTS = false`.

## Próbki testowe

- `src-tauri/tests/fixtures/*.json` pochodzą z prawdziwego klienta i są anonimizowane przez
  `cargo run --example capture_fixtures` (nicki, `puuid`, identyfikatory konta zamienione na `fixture-*`).
  Ponowne uruchomienie przykładu nadpisuje próbki nowymi danymi — po nim sprawdzić `git diff`.
- `session.json` jest na razie napisany ręcznie ze struktury poznanej w rozpoznaniu (w fazie `None` endpoint
  daje 404). Zastąpić go próbką pobraną w lobby lub w wyborze postaci, gdy będzie taka okazja.

## Widziane identyfikatory (użytkownik, 2026-12-22)

- Mapy: `11` Summoner's Rift, `12` ARAM (Most Howling), `30` Arena, `22` TFT (pomijane [D17]).
- Kolejki: `420` Rankingowa solo/duet, `440` Rankingowa elastyczna, `430` Wybór w ciemno,
  `450` ARAM, `2400` ARAM: Chaos (`gameMode` `KIWI`, mapa 12), `1700` Arena (mapa 30), `900` URF.
- `queue.description` przychodzi w języku klienta (tu po polsku) — opis kolejki zapisujemy z sesji,
  bo pełny mecz go nie zawiera.
