# Wydanie Déjà Queue

## Która droga aktualizacji jest aktywna

**Własna, w `src-tauri/src/update.rs` — nie wtyczka Tauri.** Wersja przenośna to sam program bez
instalatora, a aktualizator wtyczki w Windows nigdy nie podmienia działającego pliku: wyciąga
z paczki plik `.exe` i uruchamia go jak instalator NSIS z argumentami `/UPDATE`, po czym kończy
aplikację (źródło `tauri-plugin-updater`, funkcja `install` dla Windows). Dlatego aplikacja robi to
sama, w formacie zgodnym z manifestem aktualizatora Tauri i z kluczami narzędzia `tauri signer`:

1. **Sprawdzenie** — przy starcie i co 6 godzin [D7], tylko gdy w ustawieniach włączone jest
   sprawdzanie. Manifest to pierwszy adres z `plugins.updater.endpoints` w `tauri.conf.json`.
2. **Token GitHuba** — repozytorium jest prywatne, więc pliki wydania pobiera się przez API z
   nagłówkiem `Authorization: Bearer …`. Token (uprawnienie tylko do odczytu zawartości) użytkownik
   podaje w ustawieniach; aplikacja trzyma go w Menedżerze poświadczeń Windows pod
   `DejaVuQueue / github-token`. Bez tokena pytanie idzie pod sam adres manifestu — to wystarcza
   dla repozytorium publicznego i dla własnego serwera.
3. **Pobranie** — na żądanie użytkownika (przycisk „Pobierz i zainstaluj”), z postępem w procentach.
4. **Weryfikacja podpisu** — podpis z manifestu jest sprawdzany kluczem publicznym z
   `plugins.updater.pubkey` (`minisign-verify`). Plik, którego podpis nie pasuje, nie jest
   instalowany.
5. **Podmiana** — z paczki brany jest plik o nazwie działającego programu; trafia obok pod
   tymczasową nazwą, stary program zmienia nazwę na `dejavu-queue.exe.old`, nowy zajmuje jego miejsce.
   Gdyby druga zmiana nazwy się nie udała, stary program wraca na miejsce.
6. **Restart** — nowy program startuje z `--after-pid <numer starego procesu>`, czeka, aż stary się
   zakończy (single instance), i dopiero wtedy działa. Przy każdym starcie aplikacja usuwa
   `.old` i niedokończone pobieranie obok programu.

Folder danych (`dane` obok programu albo wybrany w ustawieniach) nie jest ruszany. Nieudana
aktualizacja nie psuje działającej wersji: nowy plik jest pobierany i weryfikowany przed podmianą,
a bez internetu aplikacja działa normalnie.

## Klucze podpisu aktualizacji

Para kluczy z `npx tauri signer generate`:

- klucz **publiczny** jest w repozytorium: `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`;
- klucz **prywatny** i jego hasło leżą tylko na komputerze, w katalogu `ci/` (ignorowanym przez git):
  `ci/dejavu-queue.key` i `ci/dejavu-queue.key.password`.

Do sekretów repozytorium na GitHubie trzeba raz wkleić (noworazowo, ręcznie):

| Sekret | Treść |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | cała treść pliku `ci/dejavu-queue.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | hasło z `ci/dejavu-queue.key.password` |

Kto ma klucz prywatny, może wypuścić aktualizację, którą aplikacja przyjmie. Utrata klucza
prywatnego oznacza, że trzeba wygenerować nową parę i wydać wersję z nowym kluczem publicznym
— starsze wersje nie zaktualizują się do niej same.

## Wydanie nowej wersji

1. Podbij wersję w czterech miejscach, do tej samej wartości `x.y.z`:
   `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` (pakiet `dejavu-queue`)
   i `package.json`.
2. Zatwierdź zmianę i wypchnij gałąź.
3. Wystaw tag i wypchnij go: `git tag v0.1.1 && git push origin v0.1.1`.

Workflow `.github/workflows/release.yml` przy tagu `v*` sprawdza, czy wersja w tagu zgadza się
z `tauri.conf.json`, uruchamia testy, buduje program bez instalatora, pakuje go do
`DejaVuQueue_<wersja>_x64.zip`, podpisuje paczkę (`tauri signer sign` z sekretów), składa
`latest.json` (`scripts/make-latest-json.mjs`) i publikuje trzy pliki w Release. Aplikacje
użytkowników zobaczą nową wersję przy najbliższym sprawdzeniu.

## Sprawdzenie aktualizacji na własnym komputerze

Zanim się wyda, warto przejść całą drogę lokalnie:

1. Zbuduj aktualną wersję i odłóż program: `npx tauri build --no-bundle`, skopiuj
   `src-tauri/target/release/dejavu-queue.exe` do pustego katalogu, np. `probe\v0.1.0\`.
2. Podbij wersję (jak wyżej), zbuduj ponownie i spakuj program:
   `Compress-Archive -Path src-tauri/target/release/dejavu-queue.exe -DestinationPath DejaVuQueue_<nowa>_x64.zip`.
3. Podpisz paczkę:
   `npx tauri signer sign -f ci/dejavu-queue.key -p <hasło> DejaVuQueue_<nowa>_x64.zip`
   (powstaje plik `.zip.sig`).
4. Złóż manifest z adresem na własnym serwerze:
   `node scripts/make-latest-json.mjs <nowa> DejaVuQueue_<nowa>_x64.zip.sig http://127.0.0.1:8787/DejaVuQueue_<nowa>_x64.zip`
5. Serwuj katalog z paczką i manifestem: `node scripts/serve-manifest.mjs <katalog>`.
6. Uruchom odłożoną starszą wersję ze zmienną środowiskową wskazującą na ten manifest:
   `DEJAVU_QUEUE_UPDATE_MANIFEST=http://127.0.0.1:8787/latest.json`. W ustawieniach zębatka
   pokaże nową wersję; „Pobierz i zainstaluj” ma podmienić plik i uruchomić nową wersję.

`DEJAVU_QUEUE_UPDATE_MANIFEST` służy tylko do takich prób; bez niej aplikacja czyta adres
z `tauri.conf.json`.
