# Déjà Queue — plan tury napraw

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Doprowadzić Déjà Queue do wersji produkcyjnej: wszystkie punkty z listy poprawek, interfejs w dwóch językach, aktualizacje bez tokena, repozytorium gotowe na publiczne (historia po angielsku, bez rzeczy wrażliwych, CI, ochrona `main`).

**Architecture:** Bez zmiany technologii: Tauri 2 (rdzeń w Ruście) i React 19 + TypeScript. Teksty użytkownika przechodzą do dwóch plików JSON (`src/i18n/pl.json`, `en.json`), czytanych przez interfejs (`i18next`) i przez rdzeń (`include_str!`). Rdzeń zaczyna zgłaszać problemy (klient niedostępny, nieudany zapis) w stanie aplikacji. Repozytorium dostaje CI, reguły gałęzi i pliki publicznego projektu.

**Tech Stack:** Rust (stable, MSVC), Tauri 2.13, React 19, TypeScript 6, Vite 8, Vitest 5 + React Testing Library, `i18next` + `react-i18next`, GitHub Actions, GitHub CLI.

**Spec:** `docs/superpowers/specs/2026-12-22-deja-queue-repairs-design.md` (projekt tury) i `docs/superpowers/specs/2026-12-22-deja-queue-design.md` (projekt aplikacji)

## Global Constraints

- Tylko Windows 11, 64-bit. Node i Rust są zainstalowane; `cargo` w powłokach w tle wymaga `export PATH="/c/Users/piotr/.cargo/bin:$PATH"`.
- Do klienta League wyłącznie odczyty. Każda nowa pętla zapytań do klienta musi mieć limit i przerwę — ten plan nie dodaje żadnych zapytań do klienta.
- Poświadczeń klienta League nigdzie nie zapisujemy ani nie wypisujemy. W szczególności: przy przepisywaniu historii stare wartości tokenów nie mogą pojawić się na ekranie, w planie ani w komunikatach commitów.
- Do repozytorium nie trafiają: `Development API Key.txt`, `.superpowers/`, `ci/`, `probe/`, `node_modules/`, `target/`.
- Commity po angielsku, po każdym zadaniu, na gałęzi `feat/app`. Wypchnięcie, publikacja, wydanie i zmiana widoczności repozytorium — tylko na osobne polecenie użytkownika.
- Każde zadanie kończy się czystym: `npm test`, `npm run typecheck`, `cargo fmt --manifest-path src-tauri/Cargo.toml --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml`. Poniżej zapisuję to jako **[pełny zestaw]**.
- Teksty interfejsu: krótkie, zawodowe, bez podpowiedzi. Liczba meczów: „1 mecz”, „2 mecze”, „5 meczów”. Znaczniki wersalikami ustawia styl.
- Pamięć: suma bajtów prywatnych procesów aplikacji poniżej 200 MB przy widocznym oknie. Paczka poniżej 15 MB.
- Instalacja narzędzi (GitHub CLI) wymaga potwierdzenia UAC użytkownika. Logowanie do GitHuba i sekrety repozytorium ustawia użytkownik.
- Dokumenty wewnętrzne (projekt, plany, notatki o API, instrukcja wydania, odbiór) zostają po polsku; pliki publicznego repozytorium są po angielsku.

## Review Focus

1. **Konfiguracja z nieznanym językiem** (`"language": "xx"` w `config.json`, np. ręcznie zmieniona albo z nowszej wersji) — aplikacja ma wystartować z językiem automatycznym, a nie odmówić uruchomienia. Test w zadaniu 16.
2. **Klient League odrzuca poświadczenia tuż po restarcie** (proces jest, token inny) — ekran ma mówić „Nie można połączyć się z klientem League”, a nie „nie jest uruchomiony”, i ma wrócić do normy bez restartu aplikacji. Test w zadaniu 4.
3. **Odmiana liczebników na granicach** (0, 1, 4, 5, 12, 14, 22 meczów; 1, 2, 5, 12 miesięcy; 1, 2, 5 lat) — w obu językach poprawna forma. Test w zadaniu 12.
4. **Brak klucza w jednym z plików tłumaczeń albo klucz użyty w rdzeniu, a nieobecny w JSON** — brak klucza jest widoczny w teście, a użytkownik widzi klucz, nie pusty tekst. Testy w zadaniach 12 i 16.
5. **Długie polskie słowa w plakietkach na wysokim oknie** (czcionka plakietki 15 px: ZWYCIĘSTWO, PRZECIWNIK) — nie wychodzą poza swoją kolumnę. Sprawdzenie na zrzucie w zadaniu 9.

---

## Etap 0 — Historia gita

### Task 1: Historia po angielsku i bez rzeczy wrażliwych

**Files:**
- Modify (historia): wszystkie 23 commity na `main` i `feat/app`
- Modify (zawartość w historii): `src-tauri/src/lcu/finder.rs`, `docs/superpowers/plans/2026-12-22-deja-queue-app.md`, `docs/odbior/0.1.0.md`, `src/lib/format.ts`, `src/lib/format.test.ts`, `src/components/Now.test.tsx`, `src-tauri/src/db/players.rs`, `src-tauri/src/demo/mod.rs`, `src-tauri/tests/fixtures/*.json`, `src-tauri/tests/lcu_http.rs`, `src-tauri/tests/supervisor.rs`
- Create (commit): `docs/superpowers/specs/2026-12-22-deja-queue-repairs-design.md`, `docs/superpowers/plans/2026-12-22-deja-queue-repairs.md`

**Interfaces:**
- Produces: gałęzie `main` (1 commit) i `feat/app` (22 commity) z angielskimi komunikatami i nowymi haszami; odniesienie zapasowe `refs/backup/przed-przepisaniem` do starego `19fb798`; brak tagu `v0.1.0`.

- [ ] **Step 1: Kopia zapasowa i spis stanu sprzed zmiany**

Run:
```bash
cd /c/repos/WhoDidIPlayLOL
git status --short
git update-ref refs/backup/przed-przepisaniem 19fb798
git log --format='%an|%ae|%ad|%s' --date=iso-strict feat/app > "$TEMP/dq-rewrite-before.txt"
git rev-list --count feat/app
```
Expected: status clean (new docs untracked is fine); count `23`.

- [ ] **Step 2: Angielskie komunikaty**

For each commit `git log --format=%H feat/app` write `$TEMP/dq-rewrite/msg/<sha>.txt` with the English message: the subject from the table in spec §9.1, the body translated 1:1 from `git log -1 --format=%B <sha>` (no omissions, no additions; `chore: release 0.1.0` keeps its message unchanged). Do not print any credential from old commits while reading.

Expected: 23 files; `ls "$TEMP/dq-rewrite/msg" | wc -l` → `23`.

- [ ] **Step 3: Skrypt czyszczący zawartość**

Create `$TEMP/dq-rewrite/scrub.sh` (UTF-8, LF). It must not contain the old nickname nor the old match identifiers: the nickname is read at run time from the old plan file (present in every commit), the identifiers from the fixtures.
```sh
#!/bin/sh
# Zastępuje w historii przykładowe tokeny klienta League, nick gracza i identyfikatory jego meczów.
edit() { expr="$1"; shift; for f in "$@"; do [ -f "$f" ] && perl -pi -e "$expr" "$f"; done; return 0; }

edit 's/(const TOKEN: &str = ")[^"]*"/$1TOKEN-Z-TESTOW-12345678"/' src-tauri/src/lcu/finder.rs
edit 's/(--remoting-auth-token=)[A-Za-z0-9_-]{16,}/$1TOKEN-Z-TESTOW/g' docs/superpowers/plans/2026-12-22-deja-queue-app.md

NICK=$(grep -oE '"[^"#]+#EUNE"' docs/superpowers/plans/2026-12-22-deja-queue-app.md | head -1 | sed -E 's/"([^"#]+)#EUNE"/\1/' | tr -d '\r\n')
FRAG=$(printf '%s' "$NICK" | perl -CS -Mutf8 -pe '$_ = substr($_, 0, 4); tr/ąćęłńóśźżĄĆĘŁŃÓŚŹŻ/acelnoszzacelnoszz/; $_ = lc($_)')
UP=$(printf '%s' "$FRAG" | tr a-z A-Z)
[ -n "$NICK" ] && edit "s/$NICK#EUNE/Zębak#EUNE/g; s/$FRAG[A-Za-ząćęłńóśźż]*#eune/zeba#eune/g; s/„$FRAG”/„zeba”/g; s/\"$FRAG\"/\"zeba\"/g; s/\"$UP\"/\"ZEBA\"/g; s/$NICK/Zębak/g" \
  docs/odbior/0.1.0.md docs/superpowers/plans/2026-12-22-deja-queue-app.md \
  src-tauri/src/db/players.rs src-tauri/src/demo/mod.rs src/lib/format.ts src/lib/format.test.ts src/components/Now.test.tsx

n=1
for id in $(grep -rhoE '"gameId": *[0-9]{10}' src-tauri/tests/fixtures 2>/dev/null | grep -oE '[0-9]{10}' | sort -u | tr -d '\r'); do
  us=$(printf '%s' "$id" | sed -E 's/^([0-9])([0-9]{3})([0-9]{3})([0-9]{3})$/\1_\2_\3_\4/')
  new=$(printf '3000000%03d' "$n")
  nus=$(printf '%s' "$new" | sed -E 's/^([0-9])([0-9]{3})([0-9]{3})([0-9]{3})$/\1_\2_\3_\4/')
  edit "s/\\b$us\\b/$nus/g; s/\\b$id\\b/$new/g" src-tauri/tests/fixtures/*.json src-tauri/tests/*.rs src-tauri/src/*.rs src-tauri/src/*/*.rs
  n=$((n + 1))
done
```
(The Rust sources write identifiers with digit groups `4_043_161_177`, hence the second form. Before touching the history, dry-run the script on a copy of the tree — `git archive HEAD | tar -x -C <dir>` — and diff it against a clean copy: exactly the files listed under Files may differ, and nothing of the old values may remain.)

- [ ] **Step 4: Przepisanie**

Run:
```bash
cd /c/repos/WhoDidIPlayLOL
git tag -d v0.1.0
DQ_MSG="$TEMP/dq-rewrite/msg" DQ_SCRUB="$TEMP/dq-rewrite/scrub.sh" FILTER_BRANCH_SQUELCH_WARNING=1 \
  git filter-branch --tree-filter 'sh "$DQ_SCRUB"' \
  --msg-filter 'if [ -f "$DQ_MSG/$GIT_COMMIT.txt" ]; then cat "$DQ_MSG/$GIT_COMMIT.txt"; else cat; fi' \
  -- main feat/app
git for-each-ref --format='%(refname)' refs/original | while read ref; do git update-ref -d "$ref"; done
```
Expected: `Rewrite <sha> (23/23)`, `Ref 'refs/heads/main' was rewritten`, `Ref 'refs/heads/feat/app' was rewritten`.

- [ ] **Step 5: Sprawdzenie**

Run (the old nickname and identifiers are read from the backup into variables and never printed):
```bash
cd /c/repos/WhoDidIPlayLOL
git rev-list --count feat/app
git log --format='%an|%ae|%ad|%s' --date=iso-strict feat/app | cut -d'|' -f1-3 > "$TEMP/dq-rewrite-after.txt"
cut -d'|' -f1-3 "$TEMP/dq-rewrite-before.txt" | diff - "$TEMP/dq-rewrite-after.txt" && echo SAME
paste <(git rev-list --reverse refs/backup/przed-przepisaniem) <(git rev-list --reverse feat/app) | while read old new; do git diff --name-only "$old" "$new"; done | sort -u
NICK=$(git show refs/backup/przed-przepisaniem:docs/superpowers/plans/2026-12-22-deja-queue-app.md | grep -oE '"[^"#]+#EUNE"' | head -1 | sed -E 's/"([^"#]+)#EUNE"/\1/')
IDS=$(for f in match-index session full-match; do git show "refs/backup/przed-przepisaniem:src-tauri/tests/fixtures/$f.json"; done | grep -oE '"gameId": *[0-9]{10}' | grep -oE '[0-9]{10}' | sort -u | tr -d '\r' | tr '\n' '|' | sed 's/|$//')
git log -p main feat/app | grep -c "$NICK"
git log -p main feat/app | grep -cE 'remoting-auth-token=[A-Za-z0-9_-]{16,}|const TOKEN: &str = "[^T]'
git log -p main feat/app | grep -cE "\b($IDS)\b"
git grep -c "Zębak" -- src src-tauri/src
git log --format='%s' feat/app
export PATH="/c/Users/piotr/.cargo/bin:$PATH"; cargo test --manifest-path src-tauri/Cargo.toml
npm test
```
Expected: count `23`; `SAME`; the list of differing files limited to `src-tauri/src/lcu/finder.rs`, `docs/superpowers/plans/2026-12-22-deja-queue-app.md`, `docs/odbior/0.1.0.md`, `src/lib/format.ts`, `src/lib/format.test.ts`, `src/components/Now.test.tsx`, `src-tauri/src/db/players.rs`, `src-tauri/src/demo/mod.rs`, `src-tauri/tests/fixtures/*.json`, `src-tauri/tests/lcu_http.rs`, `src-tauri/tests/supervisor.rs`; the three counts `0`; the new nickname present in the test and demo files; all subjects English; all tests pass.

- [ ] **Step 6: Commit dokumentów tury**

Run:
```bash
cd /c/repos/WhoDidIPlayLOL
git add docs/superpowers/specs/2026-12-22-deja-queue-repairs-design.md docs/superpowers/plans/2026-12-22-deja-queue-repairs.md
git commit -m "docs: repair tour design and plan"
```

---

## Etap A — Rdzeń

### Task 2: Aktualizacje bez tokena GitHuba

**Files:**
- Modify: `src-tauri/src/update.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/model.rs`, `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml`
- Modify: `src/components/Settings.tsx`, `src/styles/settings.css`, `src/api.ts`, `src/types.ts`, `src/test/setup.ts`, `src/components/Settings.test.tsx`, `src/components/Setup.test.tsx`
- Test: tests in `src-tauri/src/update.rs`, `src/components/Settings.test.tsx`

**Interfaces:**
- Produces: `update::update_headers() -> Vec<(String, String)>`; `update::check(source: &ReleaseSource, current: &str) -> AppResult<Option<Update>>`; `update::download(source: &ReleaseSource, update: &Update, progress: &(dyn Fn(u32) + Send + Sync)) -> AppResult<Vec<u8>>`; `SettingsView` without `github_token_set`.

- [ ] **Step 1: Testy rdzenia**

In `src-tauri/src/update.rs` replace `no_token_means_no_authorization_header` and delete `token_becomes_bearer_header` and `github_sources_are_recognised_by_their_manifest_address`:
```rust
    #[test]
    fn requests_identify_the_app_and_accept_json() {
        assert_eq!(
            update_headers(),
            vec![
                ("User-Agent".to_string(), "DejaVuQueue".to_string()),
                ("Accept".to_string(), "application/vnd.github+json".to_string()),
            ]
        );
    }
```
In `check_with_unreachable_endpoint_returns_error_not_panic` call `check(&source, "0.1.0")`.

- [ ] **Step 2: Run: `cargo test --manifest-path src-tauri/Cargo.toml --lib update`** — Expected: compile error (`update_headers` takes 0 arguments, `check` 2).

- [ ] **Step 3: Rdzeń bez tokena**

`update.rs`: remove `credential`, `entry`, `load_github_token`, `set_github_token`, `clear_github_token`, `locate`, `github_api_base`, `file_name`, `asset_url` and the `token` parameter everywhere; `check` fetches `get_bytes(&source.manifest_url, &update_headers())`; `download` calls `http()?.get(&update.url)` with `update_headers()`; `run_checks` calls `check(&source, crate::VERSION)`. `commands.rs`: remove both token commands, drop the token arguments in `check_update`, `install_checked` and `settings_view`. `model.rs`: remove `github_token_set`. `lib.rs`: remove both registrations. `Cargo.toml`: remove `keyring`.

- [ ] **Step 4: Interfejs bez tokena**

`Settings.tsx`: remove `token` state, `saveToken`, `removeToken`, the token row and its hint. `settings.css`: remove `.token` rules. `api.ts`: remove `setGithubToken`, `clearGithubToken`. `types.ts`, `src/test/setup.ts`, `Settings.test.tsx` (also the test „token GitHuba da się zapisać i usunąć”), `Setup.test.tsx`: remove `githubTokenSet` and the two mocks.

- [ ] **Step 5: [pełny zestaw]** — Expected: all green; `npm test` one test fewer than before.

- [ ] **Step 6: Commit** — `git add -A && git commit -m "refactor: drop the GitHub token from update checks"`

### Task 3: Import historii tylko przy pierwszym uruchomieniu

**Files:**
- Modify: `src-tauri/src/sync/mod.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`
- Modify: `src/components/Setup.tsx`, `src/components/Settings.tsx`, `src/api.ts`, `src/types.ts`, `src/lib/format.ts`, `src/test/setup.ts`, `src/components/Setup.test.tsx`, `src/components/Settings.test.tsx`, `src/lib/format.test.ts`
- Test: `src/components/Setup.test.tsx`

**Interfaces:**
- Produces: `pub const FIRST_IMPORT: u32 = 20` in `sync`; command `complete_setup(data_dir: Option<String>)` (no `import_count`); frontend `api.completeSetup(dataDir: string | null)`. The command `run_import`, `api.runImport`, `api.onImportProgress`, the constant `NO_CLIENT`, the events `import-progress`, `import-done`, `import-failed` and the frontend types `ImportCount`, `ImportProgress`, `ImportReport` no longer exist.

- [ ] **Step 1: Test ekranu pierwszego uruchomienia**

Rewrite `src/components/Setup.test.tsx`: drop the three tests about match counts; keep and adjust these three:
```ts
  it("pyta tylko o folder danych", async () => {
    render(<Setup onComplete={completeSetup} />);

    expect(await screen.findByText(PROPOSED)).toBeInTheDocument();
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.queryByRole("heading", { name: "Gdzie trzymać dane?" })).toBeInTheDocument();
    expect(screen.queryByText(/dwie decyzje|Zaimportuj|Klient League udostępnia/)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("zapisz zostawia proponowany folder", async () => {
    render(<Setup onComplete={completeSetup} />);
    await screen.findByText(PROPOSED);

    await userEvent.click(save());

    expect(completeSetup).toHaveBeenCalledWith(null);
  });
```
and in „wybrany folder idzie do zapisu…” expect `completeSetup` toHaveBeenCalledWith(`chosen`). In `Settings.test.tsx` delete the tests „import historii pokazuje wynik” and „bez klienta League import pokazuje jego komunikat” and assert in „pokazuje ustawienia…”:
```ts
    expect(screen.queryByRole("button", { name: /Importuj historię/ })).toBeNull();
```
In `src/lib/format.test.ts` delete the `formatImportReport` tests.

- [ ] **Step 2: Run: `npm test -- Setup Settings format`** — Expected: FAIL (radios still rendered, `completeSetup` called with two arguments).

- [ ] **Step 3: Rdzeń**

`sync/mod.rs`: add `/// Ile najnowszych meczów pobiera pierwsze uruchomienie.` `pub const FIRST_IMPORT: u32 = 20;`. `commands.rs`: `complete_setup` loses `import_count` and starts the import with `start_import(&app, &db, Some(FIRST_IMPORT))` (still only outside demo); remove `run_import` and `NO_CLIENT`; `start_import` no longer emits `import-progress` / `import-done` / `import-failed` — it passes an empty progress callback and reports a failure with `eprintln!("Import historii: {error}")`. `flow/supervisor.rs` `start_backfill`: the same empty callback instead of emitting `import-progress`. `lib.rs`: remove `commands::run_import`.

- [ ] **Step 4: Interfejs**

`Setup.tsx`: remove `COUNTS`, `count`, the radiogroup section, the lead paragraph (`Zanim zaczniemy…`) and the hint; `onComplete: (dataDir: string | null) => Promise<void>`; `onComplete(dir === proposed ? null : dir)`. `Settings.tsx`: remove `IMPORT_COUNTS`, the states `count`, `progress`, `report`, `importing`, `runImport`, the `onImportProgress` effect and the whole „Historia” section. `api.ts`: `completeSetup: (dataDir: string | null) => invoke<void>("complete_setup", { dataDir })`; remove `runImport`, `onImportProgress`. `types.ts`: remove `ImportCount`, `ImportProgress`, `ImportReport`. `format.ts`: remove `formatImportReport`. `src/test/setup.ts`: remove `runImport`, `onImportProgress`.

- [ ] **Step 5: [pełny zestaw]**

- [ ] **Step 6: Commit** — `git add -A && git commit -m "refactor: import history only on first run, always 20 matches"`

### Task 4: Klient niedostępny i nieudane zapisy zgłaszane w stanie aplikacji

**Files:**
- Modify: `src-tauri/src/model.rs`, `src-tauri/src/flow/state.rs`, `src-tauri/src/flow/supervisor.rs`, `src-tauri/src/events.rs` (jeśli zostaje nieużywana gałąź)
- Modify: `src/types.ts`
- Test: `src-tauri/tests/supervisor.rs`

**Interfaces:**
- Produces: `pub struct Problem { pub kind: ProblemKind, pub text: String }`, `pub enum ProblemKind { Unreachable, Failure }` (serialised `"unreachable"` / `"failure"`), `AppState.problem: Option<Problem>` (JSON `problem: { kind, text } | null`); `Input::Problem(String)`; frontend `AppState.problem: Problem | null`.

- [ ] **Step 1: Testy rdzenia**

In `src-tauri/tests/supervisor.rs` add a helper next to `start` (same body, but the token comes from the caller):
```rust
/// Jak [`start`], ale z podanym tokenem — do zasymulowania klienta, który odrzuca poświadczenia.
async fn start_with_token(token: &str) -> Harness { /* creds: Credentials { port: mock.port, token: token.into() }; no wait for clientConnected */ }
```
and two tests:
```rust
#[tokio::test]
async fn client_rejecting_credentials_is_unreachable_until_it_recovers() {
    let harness = start_with_token("zly-token").await;

    let state = harness.events.first("app-state", |state| state["problem"]["kind"] == json!("unreachable")).await;
    assert_eq!(state["clientConnected"], json!(false));
    assert_eq!(state["problem"]["text"], json!("Klient League odrzucił poświadczenia"));
    assert_eq!(harness.events.count("now"), 0);

    *harness.creds.lock().unwrap() = Some(Credentials { port: harness.mock.port, token: harness.mock.token.clone() });
    harness.events.first("app-state", |state| state["clientConnected"] == json!(true) && state["problem"].is_null()).await;
    harness.task.abort();
}

#[tokio::test]
async fn failed_save_is_reported_and_clears_after_a_successful_write() {
    let harness = start(true).await;
    reach_postgame(&harness).await;
    harness.db.lock().unwrap().execute_batch("PRAGMA query_only = ON").unwrap();
    harness.mock.set(FULL_MATCH_PATH, full_match_for(NEW_GAME)).await;

    let state = harness.events.first("app-state", |state| state["problem"]["kind"] == json!("failure")).await;
    assert!(state["problem"]["text"].as_str().unwrap().contains("readonly"));

    harness.db.lock().unwrap().execute_batch("PRAGMA query_only = OFF").unwrap();
    let seen = harness.events.count("app-state");
    let mut session: serde_json::Value = serde_json::from_slice(&fixture("session.json")).unwrap();
    session["phase"] = json!("ChampSelect");
    session["gameData"]["gameId"] = json!(NEW_GAME + 1);
    harness.mock.set(SESSION_PATH, serde_json::to_vec(&session).unwrap()).await;
    harness.mock.set_phase("ChampSelect").await;

    // Stan „bez problemu” dopiero po zgłoszonym błędzie — wcześniejsze też go nie miały.
    harness.events.wait("app-state", seen, |state| state["problem"].is_null()).await;
    wait_saved(&harness.db, NEW_GAME + 1, |record| !record.stats_fetched).await;
    assert_eq!(harness.events.count("error"), 0);
    harness.task.abort();
}
```
`let mut next` twice is a slip — write `let session_bytes` for the second binding.

- [ ] **Step 2: Run: `cargo test --manifest-path src-tauri/Cargo.toml --test supervisor`** — Expected: compile error (no `problem` field).

- [ ] **Step 3: Stan problemu**

`model.rs`: add `Problem`/`ProblemKind` (`#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]`, kind `#[serde(rename_all = "lowercase")]`) and `pub problem: Option<Problem>` in `AppState`. `flow/state.rs`: add `Input::Problem(String)` and a `Input::Problem(_) => vec![]` arm in `step`. `supervisor.rs`:
- `Live` gets `problem: Option<Problem>`;
- `fn set_problem(&self, live: &mut Live<S>, problem: Option<Problem>)` — sets the field and calls `emit_state` when it changed;
- `fn clear_failure(&self, live: &mut Live<S>)` — clears a `Failure` (not `Unreachable`);
- in `run`: a failed `S::open` sets `Unreachable` with the error text, idles and continues; the first `source.phase()` happens before `Connected`: `Err` of the gone-client kind (`client_gone`) sets `Unreachable`, idles and continues; otherwise an existing `Unreachable` is cleared and the flow continues as before (`Connected`, then `Phase` with the already fetched phase);
- `apply`: `Input::Problem(text)` only sets `Failure` and returns (never reaches the machine); `SkeletonSaved`, `FullMatchSaved` and `BackfillDone` clear a `Failure` before stepping the machine;
- `Effect::SaveSkeleton` and the direct skeleton save in `load_session`: on error `set_problem(Failure)` instead of `emit("error")`, on success `clear_failure`;
- `start_backfill`: send `BackfillDone` first, then on error `Input::Problem(text)`; no `emit("error")`;
- `start_stats`: pass a small `Emitter` adapter to `wait_for_stats_with` whose `emit("error", payload)` sends `Input::Problem` with the decoded JSON string; other events go to the real emitter.
`emit_state` fills `problem: live.problem.clone()`.

- [ ] **Step 4: Run: `cargo test --manifest-path src-tauri/Cargo.toml`** — Expected: PASS (the two new tests included; existing tests unchanged).

- [ ] **Step 5: Interfejs — typ** — `src/types.ts`: `export interface Problem { kind: "unreachable" | "failure"; text: string }`, `AppState.problem: Problem | null`.

- [ ] **Step 6: [pełny zestaw]**

- [ ] **Step 7: Commit** — `git add -A && git commit -m "feat: report an unreachable client and failed saves in the app state"`

### Task 5: „Historia” od ostatnich gier i czas meczu w danych wiersza

**Files:**
- Modify: `src-tauri/src/db/players.rs`, `src-tauri/src/model.rs`
- Modify: `src/types.ts`, `src/components/History.test.tsx`, `src/components/Now.test.tsx`, `src/components/Postgame.test.tsx`
- Test: tests in `src-tauri/src/db/players.rs`

**Interfaces:**
- Produces: `MatchLine.duration_s: Option<i64>` (JSON `durationS: number | null`); player list ordered by the last match.

- [ ] **Step 1: Testy**

In `src-tauri/src/db/players.rs` tests add:
```rust
    #[test]
    fn player_list_puts_the_most_recent_player_first() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &five_vs_five())).unwrap();
        upsert_full(&conn, &record(2, 2000, Some(true), &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)])).unwrap();
        upsert_full(&conn, &record(3, 3000, Some(true), &[spec(OWNER, 100, true, 1), spec("p3", 100, false, 2)])).unwrap();

        let rows = player_list(&conn, OWNER, 20).unwrap();

        assert_eq!((rows[0].puuid.as_str(), rows[0].matches), ("p3", 1));
        assert_eq!(rows[1].puuid, "p1");
        let searched = search_players(&conn, OWNER, "gracz", 20).unwrap();
        assert_eq!(searched[0].puuid, "p3");
    }

    #[test]
    fn player_page_matches_carry_the_match_duration() {
        let db = open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        upsert_full(&conn, &record(1, 1000, Some(true), &[spec(OWNER, 100, true, 1), spec("p1", 100, false, 2)])).unwrap();

        let page = player_page(&conn, OWNER, "p1").unwrap();

        assert_eq!(page.matches[0].line.duration_s, Some(1500));
        let lines = shared_matches(&conn, OWNER, "p1", 0, 5).unwrap();

        assert_eq!(lines[0].duration_s, Some(1500));
    }
```
Rename the two existing ordering tests to `…_by_last_seen_then_matches` (their assertions stay valid: `p1` is both the most recent and the most played there). In the frontend tests add `durationS: 1200` to every `MatchLine` literal (`History.test.tsx` `line()`, `Now.test.tsx` `lastMatch`).

- [ ] **Step 2: Run: `cargo test --manifest-path src-tauri/Cargo.toml --lib players` and `npm run typecheck`** — Expected: first test FAIL (`p1` first); typecheck FAIL (`durationS` missing).

- [ ] **Step 3: Implementacja**

`players.rs`: `ORDER BY last_at_ms DESC, matches DESC, p.game_name` in the player-list query (update the doc comments of `player_list` and of `commands::search_players`: „ostatni mecz na początku”); both queries that build a `MatchLine` — `shared_matches` and `player_page` — select `m.duration_s` as the last column of the line. `model.rs`: `pub duration_s: Option<i64>` at the end of `MatchLine`. `src/types.ts`: `durationS: number | null` in `MatchLine`.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: order History by the last game and carry the match duration"`

---

## Etap B — Interfejs

Teksty w tym etapie zostają polskimi literałami; etap C przenosi je do plików tłumaczeń.

### Task 6: Pasek okna — znak, „Historia” jako ikona, zębatka podświetlona

**Files:**
- Create: `src/components/ui/Mark.tsx`
- Modify: `src/components/TopBar.tsx`, `src/styles/base.css`, `src/styles/settings.css`, `src/App.tsx`
- Test: `src/components/TopBar.test.tsx`

**Interfaces:**
- Produces: `Mark({ className }: { className?: string })` — SVG `viewBox="0 0 1024 1024"`, `<circle cx="512" cy="492" r="300">` i `<path d="M668 668L812 812">`, `stroke="currentColor"`, `stroke-width="104"`. `TopBar` gets props `settingsOpen?: boolean` and `problem?: Problem | null`; the connection dot gets `data-problem="unreachable"` when the client is unreachable.

- [ ] **Step 1: Testy**

In `src/components/TopBar.test.tsx` add:
```tsx
  it("znak w pasku to SVG o geometrii ikony aplikacji", () => {
    render(<TopBar view="now" clientConnected {...noActions} />);
    const mark = document.querySelector(".dqmark");
    expect(mark?.tagName.toLowerCase()).toBe("svg");
    expect(mark).toHaveAttribute("viewBox", "0 0 1024 1024");
    expect(mark?.querySelector("circle")).toHaveAttribute("r", "300");
    expect(mark?.querySelector("path")).toHaveAttribute("d", "M668 668L812 812");
  });

  it("„Historia” to sama ikona z etykietą dostępną", () => {
    renderBar("now", true);
    const button = screen.getByRole("button", { name: "Historia" });
    expect(button).toHaveTextContent("");
    expect(button).toHaveClass("dqctl");
    expect(button.querySelector("svg")).not.toBeNull();
  });

  it("zębatka jest podświetlona, gdy ustawienia są otwarte", () => {
    render(<TopBar view="now" clientConnected settingsOpen {...noActions} />);
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveClass("on");
  });

  it("kropka stanu ma stan klienta niedostępnego", () => {
    render(<TopBar view="now" clientConnected={false} problem={{ kind: "unreachable", text: "x" }} {...noActions} />);
    expect(screen.getByRole("status")).toHaveAttribute("data-problem", "unreachable");
  });
```

- [ ] **Step 2: Run: `npm test -- TopBar`** — Expected: the four new tests FAIL.

- [ ] **Step 3: Implementacja**

`Mark.tsx`:
```tsx
// Znak aplikacji — ta sama geometria co ikona: gruby pierścień z ogonkiem, w kolorze tekstu.

export function Mark({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 1024 1024" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="104" strokeLinecap="round">
      <circle cx="512" cy="492" r="300" />
      <path d="M668 668L812 812" />
    </svg>
  );
}
```
`TopBar.tsx`: `<Mark className="dqmark" />` instead of the empty `span`; the History button becomes `className={`dqctl dqtab${view === "history" ? " on" : ""}`}` with `aria-label="Historia"`, `title="Historia"` and only `<IconHistory />`; the gear gets `className={`dqctl dqgear${settingsOpen ? " on" : ""}`}`; the dot gets `data-problem={problem?.kind ?? undefined}`.
`base.css`: replace `.dqmark` + `.dqmark::after` and all `.dqhist*` rules with:
```css
.dqmark {
  flex: none;
  width: 18px;
  height: 18px;
  color: var(--gold);
}

.dqctl.dqtab svg,
.dqctl.dqgear svg {
  width: 15px;
  height: 15px;
}

.dqctl.dqtab.on,
.dqctl.dqgear.on {
  color: #e6c57a;
  border-bottom: 2px solid var(--gold);
}

.dqdot[data-problem="unreachable"] {
  background: var(--red);
  box-shadow: 0 0 6px rgba(227, 85, 106, 0.55);
}
```
`settings.css`: remove `.dqctl.dqgear svg` size rule (now in base.css). `App.tsx`: pass `settingsOpen={settingsOpen}` and `problem={appState?.problem ?? null}` to `TopBar`.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: top bar with the app mark, icon-only History button and active gear"`

### Task 7: Ekran stanu „Teraz” — czekanie, klient wyłączony, klient niedostępny, błąd

**Files:**
- Modify: `src/components/Now.tsx`, `src/styles/now.css`, `src/components/ui/Mark.tsx`, `src/components/ui/Icons.tsx`, `src/components/ui/Chip.tsx`, `src/App.tsx`
- Test: `src/components/Now.test.tsx`, `src/components/Postgame.test.tsx`, `src/components/History.test.tsx`

**Interfaces:**
- Produces: `Mark({ className, strike }: { className?: string; strike?: boolean })`; `IconAlert`; `Now` requires `problem: Problem | null`; DOM `.status.<waiting|off|unreachable|failure>` with `.status-caption` and optional `.status-detail`. Chip labels: „Zwycięstwo”, „Porażka”.

- [ ] **Step 1: Testy**

Replace the first two tests of `src/components/Now.test.tsx` with:
```tsx
  it("w spoczynku pokazuje ekran czekania bez tytułów kolumn", () => {
    render(<Now view={null} clientConnected problem={null} />);

    expect(screen.getByText("Czekam na rozpoczęcie gry")).toBeInTheDocument();
    expect(screen.queryByText("Sojusznicy")).toBeNull();
    expect(screen.queryByText("Przeciwnicy")).toBeNull();
    expect(document.querySelector(".status.waiting")).not.toBeNull();
  });

  it("gdy klient nie działa, ekran stanu mówi o tym", () => {
    render(<Now view={null} clientConnected={false} problem={null} />);

    expect(screen.getByText("Klient League nie jest uruchomiony")).toBeInTheDocument();
    expect(screen.queryByText("Czekam na rozpoczęcie gry")).toBeNull();
    expect(document.querySelector(".status.off")).not.toBeNull();
  });

  it("klient niedostępny: napis i powód", () => {
    render(<Now view={null} clientConnected={false} problem={{ kind: "unreachable", text: "Klient League odrzucił poświadczenia" }} />);

    expect(screen.getByText("Nie można połączyć się z klientem League")).toBeInTheDocument();
    expect(screen.getByText("Klient League odrzucił poświadczenia")).toBeInTheDocument();
    expect(document.querySelector(".status.unreachable")).not.toBeNull();
  });

  it("błąd działania: napis i komunikat, ważniejszy niż stan klienta", () => {
    render(<Now view={null} clientConnected={false} problem={{ kind: "failure", text: "Błąd bazy danych: database is locked" }} />);

    expect(screen.getByText("Coś poszło nie tak")).toBeInTheDocument();
    expect(screen.getByText("Błąd bazy danych: database is locked")).toBeInTheDocument();
    expect(screen.queryByText("Klient League nie jest uruchomiony")).toBeNull();
    expect(document.querySelector(".status.failure")).not.toBeNull();
  });
```
and in every test file replace `"Przegrana"` → `"Porażka"`, `"Wygrana"` → `"Zwycięstwo"` (`Now.test.tsx`, `Postgame.test.tsx`, `History.test.tsx`).

- [ ] **Step 2: Run: `npm test -- Now Postgame History`** — Expected: FAIL (`.idleline`, titles still shown, old chip labels).

- [ ] **Step 3: Implementacja**

`Chip.tsx`: `resultChip` labels → `"Zwycięstwo"` / `"Porażka"` (update the header comment). `Icons.tsx`: add
```tsx
/** Trójkąt z wykrzyknikiem — błąd działania. */
export function IconAlert({ className }: IconProps) {
  return (
    <svg className={className} viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M12 3.5L22 20.5H2z" />
      <path d="M12 10v4.5M12 17.5v.01" />
    </svg>
  );
}
```
`Mark.tsx`: optional `strike` prop rendering `<path d="M300 704L724 280" />` after the tail.
`Now.tsx`:
```tsx
type Idle = "waiting" | "off" | "unreachable" | "failure";

const CAPTION: Record<Idle, string> = {
  waiting: "Czekam na rozpoczęcie gry",
  off: "Klient League nie jest uruchomiony",
  unreachable: "Nie można połączyć się z klientem League",
  failure: "Coś poszło nie tak",
};

/** Który ekran stanu pokazać: błąd działania, klient niedostępny, klient wyłączony, czekanie. */
function idleState(problem: Problem | null, clientConnected: boolean): Idle {
  if (problem?.kind === "failure") return "failure";
  if (problem?.kind === "unreachable") return "unreachable";
  return clientConnected ? "waiting" : "off";
}
```
and a local `Status` component (`role="status"`, class `status ${state}`): `IconAlert` for `failure`, otherwise `Mark` with `strike` for `off` and `unreachable`; caption from `CAPTION`; `problem.text` as detail for `unreachable` and `failure`. The `.cols` block with titles is rendered only when `view` is set; `.idleline` is removed. `App.tsx`: `problem={appState?.problem ?? null}` to `Now`.
`now.css`: replace `.now .idleline` with:
```css
.now .status {
  position: absolute;
  left: 0;
  right: 0;
  top: 50%;
  transform: translateY(-50%);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 14px;
  padding: 0 24px;
  text-align: center;
  pointer-events: none;
}

.now .status-mark,
.now .status-icon {
  width: 48px;
  height: 48px;
  color: var(--gold);
}

.now .status.off .status-mark {
  color: var(--muted);
  opacity: 0.45;
}

.now .status.unreachable .status-mark {
  color: var(--red);
}

.now .status-icon {
  color: var(--red);
}

.now .status-caption {
  font-size: 20px;
  font-weight: 600;
  color: var(--text);
}

.now .status-detail {
  max-width: 560px;
  font-size: 13px;
  line-height: 1.45;
  color: var(--muted);
  overflow-wrap: anywhere;
}
```

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: status screens for the idle Now view"`

### Task 8: Okno ustawień z paskiem okna

> Zastąpione koncepcyjnie przez zadanie 8b (ustawienia jako zakładka) — pozostaje w planie jako wykonany commit 50e115a.

**Files:**
- Modify: `src/components/Settings.tsx`, `src/styles/settings.css`
- Test: `src/components/Settings.test.tsx`

**Interfaces:**
- Produces: DOM `.dqoverlay > .settings[role=dialog] > (.dqtopbar + .settings-body)`; the only control in the bar is `button.dqctl.dqclose[aria-label="Zamknij ustawienia"]`; groups are `<section>` with `<h3>`: „Uruchamianie”, „Dane”, „Aktualizacje”. Labels: „Uruchamiaj przy starcie systemu”, „Automatyczne sprawdzanie aktualizacji”, „Eksportuj do pliku ZIP”, „Importuj z pliku ZIP”.

- [ ] **Step 1: Testy**

In `src/components/Settings.test.tsx` replace every `name: "Uruchamiaj z Windows"` with `name: "Uruchamiaj przy starcie systemu"`, `"Sprawdzaj aktualizacje"` with `"Automatyczne sprawdzanie aktualizacji"`, `"Eksportuj dane do pliku ZIP"` with `"Eksportuj do pliku ZIP"`, `"Importuj dane z pliku ZIP"` with `"Importuj z pliku ZIP"`, and add:
```tsx
  it("pasek okna ustawień jest stały, przewija się tylko treść", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj przy starcie systemu" });

    const bar = panel().querySelector(":scope > .dqtopbar");
    expect(bar).not.toBeNull();
    expect(within(bar as HTMLElement).getByRole("button", { name: "Zamknij ustawienia" })).toHaveClass("dqclose");
    expect(panel().querySelector(":scope > .settings-body")).not.toBeNull();
  });

  it("kliknięcie w tło zamyka, kliknięcie w okno nie", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj przy starcie systemu" });

    await userEvent.click(panel());
    expect(onClose).not.toHaveBeenCalled();
    await userEvent.click(document.querySelector(".dqoverlay") as HTMLElement);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("Esc zamyka ustawienia", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj przy starcie systemu" });

    await userEvent.keyboard("{Escape}");

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("grupy ustawień i brak zbędnych podpowiedzi", async () => {
    render(<Settings onClose={onClose} />);
    await screen.findByRole("switch", { name: "Uruchamiaj przy starcie systemu" });

    const headings = within(panel()).getAllByRole("heading", { level: 3 }).map((heading) => heading.textContent);
    expect(headings).toEqual(["Uruchamianie", "Dane", "Aktualizacje"]);
    const data = within(panel()).getByRole("heading", { name: "Dane" }).closest("section");
    expect(within(data as HTMLElement).getByRole("button", { name: "Zmień…" })).toBeInTheDocument();
    expect(within(data as HTMLElement).getByRole("button", { name: "Usuń wszystkie dane" })).toBeInTheDocument();
    expect(panel()).not.toHaveTextContent("Jednym plikiem");
    expect(panel()).not.toHaveTextContent("Sprawdzanie przy starcie i co 6 godzin");
  });
```

- [ ] **Step 2: Run: `npm test -- Settings`** — Expected: FAIL (old labels, no bar).

- [ ] **Step 3: Implementacja**

`Settings.tsx` structure: `.dqoverlay` with `onClick` closing only when `event.target === event.currentTarget`; inside, `.settings` (`role="dialog"`, `aria-modal="true"`) containing `.dqtopbar` (`.dqbrand` with `Mark` + „Déjà Queue”; `.dqright` with the single `button.dqctl.dqclose`) and `.settings-body` with the groups as `<section><h3>…`. Groups: **Uruchamianie** (the two switches with the new labels), **Dane** (path, „Zmień…”, „Otwórz folder”, the synced-folder warning shortened to „Folder synchronizowany w chmurze — nie uruchamiaj aplikacji na dwóch komputerach naraz.”, „Eksportuj do pliku ZIP”, „Importuj z pliku ZIP” + status, „Usuń wszystkie dane” with the inline confirmation), **Aktualizacje** (version, check/install, progress text). Remove the ZIP hint and the hint under the version row. `Esc` closes: a `keydown` listener on `document` added in an effect with `[onClose]` dependencies calling a `close` that also resets `confirmDelete` (keep the current `close` through a ref so the listener uses the latest one).
`settings.css`: `.settings` becomes a flex column with `overflow: hidden`; add
```css
.settings > .dqtopbar {
  flex: none;
  height: 40px;
  border-radius: 12px 12px 0 0;
}

.settings > .dqtopbar .dqbrand {
  padding-left: 16px;
}

.settings > .settings-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px 22px 22px;
  scrollbar-width: thin;
  scrollbar-color: #2a3b52 transparent;
}
```
remove `.settings` own `padding` and `overflow-y`, and the `.settings header` / `.settings h2` rules.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: settings window with the app title bar"`

### Task 9: „Historia” — wiersz meczu, przyciski notatki, plakietki, pola podsumowania

**Files:**
- Modify: `src/components/History.tsx`, `src/styles/history.css`, `src/components/Postgame.tsx`, `src/components/ui/Icons.tsx`
- Test: `src/components/History.test.tsx`, `src/components/Postgame.test.tsx`

**Interfaces:**
- Produces: `IconChevron`; grid items of `.m-row` have classes `.chev`, `.m-when`, `.m-queue`, `.m-rel`, `.m-res`, `.m-kda` and the portrait `.mini`; `Chip` in the row wrapped in `.m-rel` / `.m-res`.

- [ ] **Step 1: Testy**

In `src/components/History.test.tsx`:
```tsx
  it("wiersz meczu pokazuje tryb z czasem meczu, a szkielet bez czasu", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1", [defaultMatches[0], defaultMatches[3], {
      line: line(10, { statsFetched: false, durationS: null, ownerWin: false, kills: 0, deaths: 0, assists: 0 }),
      note: null,
      myChampionId: 1,
    }]));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    const row = await screen.findByRole("button", { name: /14\/5\/9/ });
    expect(within(row).getByText("ARAM: Chaos (20:00)")).toBeInTheDocument();
    expect(row.querySelector(".chev svg")).not.toBeNull();
    expect(within(screen.getByTestId("match-10")).getByText("ARAM: Chaos")).toBeInTheDocument();
    expect(screen.queryByText(/Pierwszy mecz/)).toBeNull();
  });

  it("otwarte pole notatki ma od razu „Zapisz” (nieaktywny przy pustym tekście) i „Usuń” zamykające pole", async () => {
    searchPlayers.mockResolvedValue(rows);
    playerPage.mockResolvedValue(pageFor("p1"));
    render(<History saveNote={saveNote} deleteNote={deleteNote} />);

    await user.click(within(await screen.findByTestId("match-9")).getByRole("button", { name: "Dodaj notatkę do tego meczu" }));
    expect(within(field(9)).getByRole("button", { name: "Zapisz" })).toBeDisabled();
    await user.type(within(field(9)).getByRole("textbox"), "tekst");
    expect(within(field(9)).getByRole("button", { name: "Zapisz" })).toBeEnabled();
    await user.click(within(field(9)).getByRole("button", { name: "Usuń" }));

    expect(await within(field(9)).findByRole("button", { name: "Dodaj notatkę do tego meczu" })).toBeInTheDocument();
    expect(saveNote).not.toHaveBeenCalled();
  });
```
In the test „strona gracza pokazuje plakietki i pięć pól podsumowania” remove the line asserting „Pierwszy mecz 20 dni temu”. In `src/components/Postgame.test.tsx` rename „przyciski pojawiają się po wpisaniu tekstu…” to „przyciski są zawsze widoczne; Zapisz staje się aktywny po wpisaniu tekstu” and replace its first assertion with:
```tsx
    expect(within(field("p1")).getByRole("button", { name: "Zapisz" })).toBeDisabled();
    expect(within(field("p1")).getByRole("button", { name: "Usuń" })).toBeEnabled();
```

- [ ] **Step 2: Run: `npm test -- History Postgame`** — Expected: FAIL.

- [ ] **Step 3: Implementacja**

`Icons.tsx`: add `IconChevron` (`viewBox="0 0 24 24"`, path `M9 5l7 7-7 7`, stroke width 2.2, round caps and joins).
`History.tsx`: the queue cell text is a single string — `line.durationS === null ? line.queueName : `${line.queueName} (${formatDuration(line.durationS)})`` — with `title` of the same text; the chevron is `<IconChevron />` inside `.chev`; chips are wrapped in `<span className="m-rel">` / `<span className="m-res">`; the „Pierwszy mecz” chip is removed; the open note field always renders both buttons, „Zapisz” with `disabled={draft.trim() === ""}`. `Postgame.tsx`: its note field renders both buttons the same way; the behaviour of „Usuń” stays as it is (it clears a new entry, deletes a saved note) and the fields stay permanently open.
`history.css`:
```css
.history .m-row {
  width: 100%;
  text-align: left;
  display: grid;
  grid-template-columns: 24px 108px minmax(0, 1fr) 124px 124px 116px 36px;
  align-items: center;
  justify-items: center;
  gap: 8px;
  font-size: 14px;
}

.history .chev {
  display: inline-flex;
  color: var(--muted);
  transition: transform 0.15s ease, color 0.15s ease;
}

.history .chev svg {
  width: 16px;
  height: 16px;
}

.history .match.open .chev {
  transform: rotate(90deg);
  color: var(--gold);
}

.history .chip {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 26px;
  padding: 0 8px;
  line-height: 1;
  white-space: nowrap;
  font-size: clamp(12px, 1.2vh, 15px);
  font-weight: 700;
  border-radius: 5px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.history .cells {
  grid-template-columns: 0.7fr 0.9fr 0.8fr 1.8fr 1.4fr;
}

.history .iconbtn.add {
  width: 34px;
  height: 34px;
  margin-top: 8px;
  border: 1px solid var(--gold);
  border-radius: 7px;
  background: rgba(200, 155, 60, 0.14);
  color: #e6c57a;
}

.history .iconbtn.add svg {
  width: 16px;
  height: 16px;
}

.history .saved {
  min-height: 34px;
}
```
plus the two-line layout driven by the panel width:
```css
.history .detail {
  container-type: inline-size;
}

@container (max-width: 849px) {
  .history .m-row {
    grid-template-columns: 24px 108px 124px 124px 116px 36px;
    grid-template-areas:
      "chev queue queue queue queue champ"
      ".    when  rel   res   kda   .";
    row-gap: 6px;
  }

  .history .chev { grid-area: chev; }
  .history .m-when { grid-area: when; }
  .history .m-row > span:nth-child(3) { grid-area: queue; }
  .history .m-rel { grid-area: rel; }
  .history .m-res { grid-area: res; }
  .history .m-kda { grid-area: kda; }
  .history .m-row > .mini { grid-area: champ; }
}
```
Remove the old `.chev` font rules.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: History match row, always-visible note buttons and proportional summary cells"`

### Task 10: „Historia” — rozwinięty mecz

**Files:**
- Modify: `src/components/MatchDetail.tsx`, `src/components/ItemIcon.tsx`, `src/styles/history.css`, `src/lib/stats.ts`, `src/lib/stats.test.ts`
- Test: `src/components/MatchDetail.test.tsx`, `src/lib/stats.test.ts`

**Interfaces:**
- Produces: `stats.ts` exports only `formatDuration` (re-export), `decimal`, `averageKda`; item tooltip `data-tip` is the item name alone.

- [ ] **Step 1: Testy**

Rewrite the first test of `src/components/MatchDetail.test.tsx`:
```tsx
  it("pokazuje wyposażenie, zaklęcia i cztery pola; runy tylko gdy tryb ich używa", async () => {
    itemMeta.mockImplementation(async (id) =>
      id === 3006 ? { id, name: "Buty berserkera", iconPath: "", priceTotal: 1100 } : null,
    );
    const container = setup();

    expect(screen.getByText("Wczytywanie szczegółów…")).toBeInTheDocument();
    await screen.findByText("Wyposażenie");

    const items = container.querySelectorAll(".items .it");
    expect(items).toHaveLength(7);
    // Dymek przedmiotu to sama nazwa — bez ceny.
    expect(items[0]).toHaveAttribute("data-tip", "Buty berserkera");
    expect(items[1]).toHaveAttribute("data-tip", "Przedmiot");
    expect(items[3]).toHaveAttribute("data-tip", "Przedmiot dodatkowy");
    expect(container.querySelectorAll(".spells .it")).toHaveLength(2);
    expect(screen.queryByText(/Runy:/)).toBeNull();
    expect(container.querySelectorAll(".mts .mt")).toHaveLength(4);
    for (const label of ["Zadane obrażenia", "Otrzymane obrażenia", "Leczenie", "Złoto"]) {
      expect(screen.getByText(label)).toBeInTheDocument();
    }
    for (const value of ["32 366", "20 000", "4 000", "15 333"]) {
      expect(screen.getByText(value)).toBeInTheDocument();
    }
    expect(screen.getByText("Pierwsza krew")).toBeInTheDocument();
    expect(screen.queryByText("Walka")).toBeNull();
  });

  it("bez pierwszej krwi nie ma plakietki", async () => {
    setup({ ...detail, stats: { ...stats, firstBloodKill: false } });

    await screen.findByText("Wyposażenie");
    expect(screen.queryByText("Pierwsza krew")).not.toBeInTheDocument();
  });
```
Delete the test „bez zabójstw drużyny, bez złota drużyny i bez czasu meczu są myślniki” and the three tests of `killParticipation`, `goldPerMinute`, `goldShare` in `src/lib/stats.test.ts`.

- [ ] **Step 2: Run: `npm test -- MatchDetail stats`** — Expected: FAIL (price in the tooltip, three groups, runes line).

- [ ] **Step 3: Implementacja**

`ItemIcon.tsx`: `const tip = meta?.name ?? (trinket ? "Przedmiot dodatkowy" : "Przedmiot")`; drop the price and the `formatNumber` import; spells use `className="ic"` (drop `sm`); update the header comment („z nazwą”). `MatchDetail.tsx`: remove `Tile` helpers `percent`, `yesNo`, `seconds`, the group headers and every tile but the four; add `{s.firstBloodKill === true && <div className="mt badge">Pierwsza krew</div>}` after the tiles; the runes line only when `runes !== null`; remove the `stats` import except `decimal` is not needed here (keep nothing). `stats.ts`: remove the three functions.
`history.css`:
```css
.history .spells {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 6px;
}

.history .spells .it .ic {
  border-radius: 50%;
}

.history .mts {
  grid-template-columns: repeat(auto-fit, minmax(130px, 1fr));
}

.history .mt.badge {
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid rgba(200, 155, 60, 0.55);
  background: rgba(200, 155, 60, 0.08);
  color: #e6c57a;
}

/* Dymki skrajnych kolumn wyposażenia nie wychodzą poza panel */
.history .items .it:nth-child(4n+1)::after {
  left: 0;
  transform: none;
}

.history .items .it:nth-child(4n)::after {
  left: auto;
  right: 0;
  transform: none;
}
```
Remove the `.history .it .ic.sm` rule.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: compact match details with the First Blood badge"`

### Task 8b: Ustawienia jako zakładka (zmiana koncepcji — zgłoszenie 5)

Zastępuje okno ustawień z zadania 8. Powód zgłoszony przez użytkownika: przy otwartych ustawieniach przycisk „Historia” przełączał ekran pod spodem, a zębatka nie zamykała ustawień. Zakładki są rozłączne, więc problem znika z konstrukcji.

**Files:**
- Modify: `src/components/TopBar.tsx`, `src/App.tsx`, `src/components/Settings.tsx`, `src/styles/settings.css`, `src/styles/base.css`, `src/components/ui/Icons.tsx`, `src/types.ts`, `src/test/setup.ts`, `src/components/TopBar.test.tsx`, `src/components/Settings.test.tsx`
- Create: `src/App.test.tsx`

**Interfaces:**
- Produces: `export type Tab = "game" | "history" | "settings"` in `src/types.ts`; `TopBar` props `tab: Tab`, `onTab: (tab: Tab) => void` (instead of `view`, `settingsOpen`, `onToggleHistory`, `onOpenSettings`); `IconSwords`; `Settings` renders a full screen `.app.settings[role=region][aria-label="Ustawienia"] > .settings-body` (no overlay, no bar, no close button; `onClose` still used after "Usuń wszystkie dane" and by Esc).
- Behaviour (rulings): the active tab is `settings` when the settings tab is open, else `history` when the core's view is history, else `game`; clicking the active tab does nothing; „Gra” calls `api.closeHistory()` and leaves the settings tab; „Historia” calls `api.openHistory()` and leaves the settings tab; a new game session or a just-ended game (the `now` payload appears or changes its `gameId`, the `postgame` payload gets a new `gameId`) switches to „Gra”; switching to settings saves unsaved note drafts like any other screen change [D20]; Esc in settings returns to „Gra”.

- [ ] **Step 1: Testy**

`src/test/setup.ts`: add to the mocked `api`: `getAppState`, `getNow`, `getPostgame`, `openHistory`, `closeHistory`, `hideWindow`, `quit` (async no-ops returning `null`/`undefined`), `onAppState`, `onNow`, `onPostgame`, `onOpenSettings` (async, returning an unlisten function).

`src/components/TopBar.test.tsx` — render with `tab` and `onTab`; keep the tests for the mark, the connection dot, demo badge, window buttons and the update marker; replace the History/gear tests with:
```tsx
  it("trzy zakładki z samymi ikonami i etykietami dostępnymi", async () => {
    const { onTab } = renderBar("game");
    const game = screen.getByRole("button", { name: "Gra" });
    const history = screen.getByRole("button", { name: "Historia" });
    const settings = screen.getByRole("button", { name: "Ustawienia" });
    for (const button of [game, history, settings]) {
      expect(button).toHaveTextContent("");
      expect(button.querySelector("svg")).not.toBeNull();
    }
    await userEvent.click(history);
    await userEvent.click(settings);
    await userEvent.click(game);
    expect(onTab.mock.calls).toEqual([["history"], ["settings"], ["game"]]);
  });

  it("aktywna jest dokładnie jedna zakładka", () => {
    const { rerender } = render(<TopBar tab="history" clientConnected {...noActions} />);
    expect(screen.getByRole("button", { name: "Historia" })).toHaveClass("on");
    expect(screen.getByRole("button", { name: "Gra" })).not.toHaveClass("on");
    rerender(<TopBar tab="settings" clientConnected {...noActions} />);
    expect(screen.getByRole("button", { name: "Ustawienia" })).toHaveClass("on");
    expect(screen.getByRole("button", { name: "Historia" })).not.toHaveClass("on");
  });
```

`src/components/Settings.test.tsx`: `panel()` is `screen.getByRole("region", { name: "Ustawienia" })`; delete the tests „pasek okna ustawień jest stały…”, „kliknięcie w tło zamyka…” and „zamknięcie panelu woła podaną akcję” (no bar, no backdrop, no X); keep „Esc zamyka ustawienia”.

`src/App.test.tsx` (new): the handlers passed to `api.on*` are captured into an `emit` object; state fixture `idle = { clientConnected: true, phase: "Lobby", view: "now", setupDone: true, demo: true, problem: null }`; tests:
```tsx
  it("pasek okna przełącza ekran gry i ustawienia")            // Ustawienia → region visible, status gone; Gra → status back
  it("zakładki są rozłączne: z ustawień „Historia” pokazuje historię, ponowne kliknięcie aktywnej nic nie robi")
  // openHistory called once; settings region gone; state event view "history" → History tab has "on";
  // clicking the active History tab: closeHistory not called, openHistory still once; „Gra” → closeHistory called
  it("start gry przy otwartych ustawieniach wraca do ekranu gry")  // emit.state(view "now") + emit.now(view with gameId) → region gone
  it("niezapisana notatka z „Koniec gry” jest zapisywana przy przejściu do ustawień")  // type in a note field, click Ustawienia → saveNote called with the text
  it("„Ustawienia” z zasobnika otwierają zakładkę ustawień")       // emit.settings() → region visible
```

- [ ] **Step 2: Run: `npm test -- TopBar Settings App`** — Expected: FAIL (props, role, missing App tests).

- [ ] **Step 3: Implementacja**

`types.ts`: `export type Tab = "game" | "history" | "settings"`. `Icons.tsx`: `IconSwords` (two crossed blades, `viewBox="0 0 24 24"`, stroke 2.2). `TopBar.tsx`: three `button.dqctl.dqtab` („Gra” `IconSwords`, „Historia” `IconHistory`, „Ustawienia” `IconGear` with class `dqgear` and `data-update`), `aria-pressed={tab === …}` and class `on` on the active one, `onClick={() => onTab(…)}`. `App.tsx`: `const [tab, setTab] = useState<"game" | "settings">("game")`; `const active: Tab = tab === "settings" ? "settings" : view === "history" ? "history" : "game"`; `onTab`: `game` → `api.closeHistory()`, `setTab("game")`; `history` → if `active !== "history"` then `api.openHistory()`, `setTab("game")`; `settings` → `setTab("settings")`; the screen shown is `tab === "settings" && view !== "setup" ? "settings" : view` fed into the existing draft-saving `shownView` effect; an effect on `[now, postgame]` compares `gameId`s with the previous ones through a ref and calls `setTab("game")` when a game session appeared or a game just ended; `api.onOpenSettings(() => setTab("settings"))`; `<Settings onClose={() => setTab("game")} …/>` without the overlay. `Settings.tsx`: return `<div className="app settings" role="region" aria-label="Ustawienia"><div className="settings-body">…</div></div>` (no `.dqoverlay`, no `.dqtopbar`). `settings.css`: `.settings { overflow-y: auto; padding: 24px 20px; }`, `.settings > .settings-body { width: min(640px, 100%); margin: 0 auto; }`; remove `.dqoverlay`, `.settings > .dqtopbar…` rules and the window-like `.settings` box (border, shadow, radius).

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: settings as a tab next to Game and History"`

### Task 8c: Kompaktowy układ niezależny od wysokości okna (zgłoszenie 5, pkt 3)

**Files:**
- Modify: `src/styles/cards.css`, `src/styles/postgame.css`, `src/styles/history.css`

**Interfaces:**
- Produces (CSS contract, measured live with `%TEMP%\dq-tools\measure-layout.js`): card sizes in fixed px (portrait 40, name 17, value 17 / 15 in the small row, chips 13; Postgame cells row 40, note field and buttons 32, small icon buttons 26; a row of cells on the Now card is 32 px high); a card grows with the window up to `--card-max: 172px`; when the columns have more space, the block of cards is centred between the column title and the bottom; when the window is shorter than the content, the whole screen scrolls (`.dqcontent`), nothing overlaps or is clipped; no `vh` units remain in the interface styles.

- [ ] **Step 1: Pomiar „czerwony”** — in the demo window at 1400 × 620 and 1400 × 1300 (Now screen with cards): `node act.mjs seq measure-layout.js - 0 -` reports overlapping rows at 620 and cards above `--card-max` at 1300 (seen before the change: card 98 px with the second row over the first; card 234 px at 1300).

- [ ] **Step 2: Implementacja (CSS)** — `cards.css`: `.now`/`.post` use `min-height: 100%` instead of `height: 100%`; `.dqcontent { overflow-y: auto }` always; `.cols { flex: 1 0 auto }`; `.pcard { flex: 1 0 auto; max-height: var(--card-max) }`; `.coltitle + .pcard { margin-top: auto }` and `.pcard:last-child { margin-bottom: auto }` (reset in the narrow single-column mode); fixed px for `.champ`, `.name`, `.val`, `.val.small`, `.chip`; the `max-width: 1320px` block keeps the single-column switch and drops the card `min-height` rules. `postgame.css`: fixed px for the cells row, the note field, the buttons and the saved note; the `max-width: 1200px` block removed. `history.css`: `.val` 17 px, `.chip` 13 px.

- [ ] **Step 3: Pomiar „zielony”** — at 1400 × 620, 1400 × 860, 1400 × 1300, 760 × 540: `measure-layout.js` reports no overlap, no clipping of the note field, cards ≤ 172 px, scrolling when the content is taller than the window; screenshots of each for an eye check (Now with cards, Postgame).

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "fix: compact layout that does not stretch or clip with the window height"`

### Task 8d: Równe karty i wyższe pola (zgłoszenie 5, pkt 4 i 5)

Poprawka do zadania 8c: karty mają wysokość z treści, więc karta „Ty” jest niska i lewa strona nie odpowiada prawej; rząd pól ma 32 px i ciasne tło.

**Files:**
- Modify: `src/styles/base.css`, `src/styles/cards.css`, `src/styles/now.css`, `src/components/Now.tsx`, `src/components/Postgame.tsx`

**Interfaces:**
- Produces (CSS contract, measured live with `measure-layout.js`): every card in both columns has the same height (`--card-min: 144px` minimum, equal share of the column); the block of cards grows only up to `--cards × --card-max` (`--cards` = the larger number of cards in a column, set inline by `Now` and `Postgame`) and is centred when the window is taller; a window shorter than the block scrolls; a row of cells on the Now card is 38 px high and cells keep a 3 px inner padding; cards have 6 px vertical padding.

- [ ] **Step 1: Pomiar „czerwony”** — `measure-layout.js` (extended with `unequalCards` and `cellHeight`) reports unequal cards on the Now screen (83 / 162 / 146 px) and rows of 32 px.

- [ ] **Step 2: Implementacja** — `base.css`: `--card-min: 144px`. `cards.css`: `.pcard { flex: 1 1 0; min-height: var(--card-min) }` (no per-card `max-height`), padding `6px 12px`, cells `padding: 3px 6px`; `.cols { flex: 1 0 auto; margin-block: auto; max-height: calc(var(--cards) * var(--card-max) + (var(--cards) - 1) * 6px + 29px) }`; the per-card auto margins removed; the narrow mode sets `.cols { flex: none; max-height: none; margin-block: 0 }`. `now.css`: `.now .row { height: 38px }`. `Now.tsx` and `Postgame.tsx`: `style={{ "--cards": … }}` on `.cols`.

- [ ] **Step 3: Pomiar „zielony”** — four sizes, Now and Postgame: all cards equal, cells 38 px, no overlap, no clipping, scrolling only below the content height.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "fix: equal player cards and taller cells in the game screens"`

### Task 8e: Wyśrodkowanie plakietek i znacznika „Demo” (zgłoszenie 5, pkt 6)

**Files:**
- Modify: `src/styles/cards.css`, `src/styles/now.css`, `src/styles/base.css`, `src/styles/history.css`

**Interfaces:**
- Produces (CSS contract, measured live with `measure-badges.js` and `measure-values.js`, ink of the letters without diacritics): the text in a chip has equal gaps above and below (6 / 6 px), the chip sits in the middle of its cell (8.7 / 8.7 px on Now, 9 / 9 px on Postgame), text-only cells and the `K/D/A` tag are within a quarter of a pixel, the „Demo” badge within a quarter of a pixel; the old optical paddings of the value cells (`.val.duo`, `.val.small.kda`, `.val.small` `padding-top`) — calibrated when the cells were 12 px shorter — are gone.

- [ ] **Step 1: Pomiar „czerwony”** — chips on the Now cards: text 0.7 px high in the chip, chip 1.3 px low in its cell; „2 / 6” values 1.8 px high; „Demo” text 1.4 px high.
- [ ] **Step 2: Implementacja** — chips (`:is(.now, .post) .chip`, `.history .chip`): `inline-flex`, centred, fixed height (22 px cards, 26 px History), `line-height: 1`, `padding: 0 8px 1px`; `.val.small` without the old `padding-top`; `.val.small:not(:has(.chip))` gets `padding-bottom: 1px`; the `K/D/A` tag as an inline-flex box of 14 px with `line-height: 1`; `.val.duo` and `.val.small.kda` without their paddings; `.dqdemo` an inline-flex box of 18 px with `line-height: 1`.
- [ ] **Step 3: Pomiar „zielony”** — the values above on Now, Postgame and History.
- [ ] **Step 4: [pełny zestaw]**
- [ ] **Step 5: Commit** — `git add -A && git commit -m "fix: centre badge text and badges in their cells"`

### Task 11: Sprawdzenie interfejsu na żywo

**Files:** none (screen only)

- [ ] **Step 1: Uruchomić tryb demo** — `npm run demo` in the background; wait until the window is up (debug port 9222).

- [ ] **Step 2: Zrzuty** — with the CDP helper scripts (`%TEMP%\dq-tools\shot.mjs`, `cdp.mjs`, `resize.ps1`) capture at 1400 × 860 and at 760 × 600: „Teraz” with cards, the idle status (waiting), „Koniec gry”, „Historia” with an expanded match and an open note field, „Ustawienia”, the top bar. For the narrow window also the two-line match row. Check by eye: the X of the settings window is square and centred; the „+” button and the note field have the same height; chips are vertically centred (measure the top and bottom gap of the text inside a chip with `getBoundingClientRect` of a `Range` around the text node — difference ≤ 1 px, otherwise adjust the chip's `padding-top` by the measured amount and commit `fix: centre History chips vertically`); „ZWYCIĘSTWO” / „PRZECIWNIK” stay inside their columns at window height 1200; item tooltips of the first and fourth column are fully visible; spell icons are as large as items; the app mark in the bar matches the icon.

- [ ] **Step 3: Poprawki** — any deviation found in Step 2 is fixed in the owning task's files and committed as `fix: …` (Polish texts stay literals until Etap C).

- [ ] **Step 4: Zakończyć tryb demo.**

---

## Etap C — Tłumaczenia

### Task 12: Fundament tłumaczeń — `i18next`, pliki, skrypt, test

**Files:**
- Create: `src/i18n/pl.json`, `src/i18n/en.json`, `src/i18n/index.ts`, `src/i18n/i18n.test.ts`, `scripts/i18n-sync.mjs`, `scripts/i18n-sync.d.mts`
- Modify: `package.json`, `src/test/setup.ts`, `src/components/TopBar.tsx`, `src/components/TopBar.test.tsx`

**Interfaces:**
- Produces: `src/i18n/index.ts` — default export `i18n` (initialised with resources `{ pl: { translation: pl.ui }, en: { translation: en.ui } }`, `lng: "pl"`, `fallbackLng: "pl"`, `initAsync: false`, typed keys via `CustomTypeOptions`); `export type Lang = "pl" | "en"`.
- Produces: `scripts/i18n-sync.mjs` — `flattenKeys(object, prefix = "") -> Map<string, string>`, `usedKeys(sources) -> Set<string>` (`sources: Array<{ kind: "ts" | "rs"; path: string; text: string }>`, patterns `\bt\(\s*(["'\`])([\w.]+)\1` for `ts` and `\btext\(\s*(["'\`])(core\.[\w.]+)\1` for `rs`, plural suffix stripped), `hardcodedPolish(path, text) -> Array<{ line: number; text: string }>`, `analyse({ pl, en, sources, pending }) -> { missing: string[]; unused: string[]; todo: string[]; pluralGaps: string[]; hardcoded: Array<{ file: string; line: number; text: string }> }`, `withMissing(object, keys, value) -> object`; CLI: no arguments = check (exit 1 on any finding), `--write` = add missing keys with `"TODO"` to both files.
- Produces: npm scripts `"i18n": "node scripts/i18n-sync.mjs --write"`, `"check": "npm run typecheck && node scripts/i18n-sync.mjs"`.
- Conventions: sections `ui.common`, `ui.topbar`, `ui.now`, `ui.postgame`, `ui.history`, `ui.setup`, `ui.settings`, later `core.*`; plural keys end with `_one`, `_few`, `_many`, `_other` (Polish needs `_one`, `_few`, `_many`; English `_one`, `_other`); interpolated values `{{count}}`, `{{version}}`…

- [ ] **Step 1: Zależności** — `npm install i18next react-i18next` (network access; versions as resolved by npm).

- [ ] **Step 2: Test**

Create `src/i18n/i18n.test.ts`:
```ts
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { analyse } from "../../scripts/i18n-sync.mjs";
import i18n from "./index";
import en from "./en.json";
import pl from "./pl.json";

const root = join(import.meta.dirname, "../..");

/** Pliki interfejsu z tekstami; w miarę migracji lista maleje, na końcu jest pusta. */
const PENDING = new Set<string>([
  "src/App.tsx",
  "src/components/History.tsx",
  "src/components/ItemIcon.tsx",
  "src/components/MatchDetail.tsx",
  "src/components/Now.tsx",
  "src/components/PlayerCard.tsx",
  "src/components/Popover.tsx",
  "src/components/Postgame.tsx",
  "src/components/Setup.tsx",
  "src/components/Settings.tsx",
  "src/components/ui/Chip.tsx",
  "src/lib/errors.ts",
  "src/lib/format.ts",
]);

function sources() {
  const SKIP = new Set(["i18n", "test", "node_modules"]);
  const files = (dir: string, exts: string[]): string[] =>
    readdirSync(dir, { recursive: true, withFileTypes: true }).flatMap((entry) => {
      const path = join(entry.parentPath, entry.name);
      if (entry.isDirectory()) return SKIP.has(entry.name) ? [] : files(path, exts);
      return exts.some((ext) => entry.name.endsWith(ext)) ? [path] : [];
    });
  const relative = (path: string) => path.slice(root.length + 1).replaceAll("\\", "/");
  const ts = files(join(root, "src"), [".ts", ".tsx"]).map((path) => ({ kind: "ts" as const, path: relative(path), text: readFileSync(path, "utf8") }));
  const rs = files(join(root, "src-tauri/src"), [".rs"]).map((path) => ({ kind: "rs" as const, path: relative(path), text: readFileSync(path, "utf8") }));
  return [...ts, ...rs];
}

describe("tłumaczenia", () => {
  it("oba języki mają te same klucze, każdy jest użyty, żaden nie czeka na tłumaczenie", () => {
    expect(analyse({ pl, en, sources: sources(), pending: PENDING })).toEqual({
      missing: [],
      unused: [],
      todo: [],
      pluralGaps: [],
      hardcoded: [],
    });
  });

  it("odmiana liczebników w obu językach", () => {
    const plT = i18n.getFixedT("pl");
    expect([0, 1, 2, 5, 12, 14, 22].map((count) => plT("common.matches", { count }))).toEqual([
      "0 meczów", "1 mecz", "2 mecze", "5 meczów", "12 meczów", "14 meczów", "22 mecze",
    ]);
    expect([1, 2, 5, 12].map((count) => plT("ago.months", { count }))).toEqual(["1 miesiąc temu", "2 miesiące temu", "5 miesięcy temu", "12 miesięcy temu"]);
    expect([1, 2, 5].map((count) => plT("ago.years", { count }))).toEqual(["1 rok temu", "2 lata temu", "5 lat temu"]);
    const enT = i18n.getFixedT("en");
    expect([1, 2, 5].map((count) => enT("common.matches", { count }))).toEqual(["1 match", "2 matches", "5 matches"]);
    expect(enT("ago.days", { count: 3 })).toBe("3 days ago");
  });

  it("zmiana języka zmienia teksty", async () => {
    expect(i18n.t("topbar.history")).toBe("Historia");
    await i18n.changeLanguage("en");
    expect(i18n.t("topbar.history")).toBe("History");
    await i18n.changeLanguage("pl");
  });
});
```
In `src/test/setup.ts` add `import "../i18n";` at the top (tests run in Polish).

- [ ] **Step 3: Run: `npm test -- i18n`** — Expected: FAIL (module `./index` not found).

- [ ] **Step 4: Fundament**

`src/i18n/index.ts`:
```ts
import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import en from "./en.json";
import pl from "./pl.json";

export type Lang = "pl" | "en";

const resources = { pl: { translation: pl.ui }, en: { translation: en.ui } } as const;

declare module "i18next" {
  interface CustomTypeOptions {
    resources: typeof resources;
  }
}

void i18next.use(initReactI18next).init({
  resources,
  lng: "pl",
  fallbackLng: "pl",
  initAsync: false,
  interpolation: { escapeValue: false },
});

export default i18next;
```
`src/i18n/pl.json` — section `ui` with `common` (plural keys `matches`, `players`, `notes`, `olderNotes` with the current Polish forms) and `ago` (`today` „dziś”, `yesterday` „wczoraj”, plurals `days` „{{count}} dzień/dni temu”, `months`, `years` with the current forms) and `topbar` (`history` „Historia”, `settings` „Ustawienia”, `settingsUpdate` „Ustawienia — dostępna wersja {{version}}”, `clientConnected` „Klient League: połączony”, `clientOff` „Klient League nie jest uruchomiony”, `clientUnreachable` „Nie można połączyć się z klientem League”, `demo` „Demo”, `demoTitle` „Tryb demo — dane przykładowe, nie z prawdziwego klienta League”, `minimize` „Minimalizuj”, `maximize` „Maksymalizuj”, `close` „Zamknij”); `en.json` — the same keys with English values (`common.matches_one` „{{count}} match”, `common.matches_other` „{{count}} matches”, `ago.days_one` „{{count}} day ago”, `ago.days_other` „{{count}} days ago”, …).
`scripts/i18n-sync.mjs` with the interface above (guard the CLI entry with `import.meta.url === pathToFileURL(process.argv[1]).href`); `hardcodedPolish` skips lines that start with `//`, `*` or `/*` after trimming, strips `/* … */`, and reports Polish letters inside string literals (`, ', ") and between `>` and `<` outside braces; `analyse` treats `pending` paths as exempt from `hardcodedPolish`, compares flattened key sets of **all** top-level sections of both files, flags values equal to `"TODO"`, and lists plural gaps; `scripts/i18n-sync.d.mts` declares the exported functions. `package.json` scripts as in Interfaces.

- [ ] **Step 5: Pierwszy ekran — pasek okna**

`TopBar.tsx`: `const { t } = useTranslation();` and every literal through `t("topbar.…")`; the dot title is `clientConnected ? t("topbar.clientConnected") : problem?.kind === "unreachable" ? t("topbar.clientUnreachable") : t("topbar.clientOff")`.

- [ ] **Step 6: Run: `npm test` and `npm run check`** — Expected: PASS; `node scripts/i18n-sync.mjs` prints nothing and exits 0.

- [ ] **Step 7: [pełny zestaw]**

- [ ] **Step 8: Commit** — `git add -A && git commit -m "feat: interface translations foundation (i18next, sync script)"`

### Task 13: Tłumaczenia — „Teraz”, „Koniec gry”, plakietki, formatowanie

**Files:**
- Modify: `src/components/Now.tsx`, `src/components/PlayerCard.tsx`, `src/components/Popover.tsx`, `src/components/Postgame.tsx`, `src/components/ui/Chip.tsx`, `src/lib/format.ts`, `src/lib/errors.ts`, `src/lib/stats.ts`, `src/lib/format.test.ts`, `src/i18n/pl.json`, `src/i18n/en.json`, `src/i18n/i18n.test.ts`

**Interfaces:**
- Produces: `format.ts` keeps its exported names (`formatMatches`, `formatPlayers`, `formatNotes`, `formatNumber`, `formatRestore`, `formatAgo`, `formatKda`, `formatDuration`, `formatOlderNotes`, `fullName`), implemented through `i18n.t`; `plural` is removed; `stats.decimal` uses `Intl.NumberFormat` in the current language.

- [ ] **Step 1: Test**

In `src/i18n/i18n.test.ts` remove from `PENDING`: `src/components/Now.tsx`, `PlayerCard.tsx`, `Popover.tsx`, `Postgame.tsx`, `src/components/ui/Chip.tsx`, `src/lib/errors.ts`, `src/lib/format.ts`. In `src/lib/format.test.ts` add:
```ts
  it("liczba dziesiętna ma przecinek po polsku i kropkę po angielsku", async () => {
    const { decimal } = await import("./stats");
    const i18n = (await import("../i18n")).default;
    expect(decimal(9)).toBe("9,0");
    await i18n.changeLanguage("en");
    expect(decimal(9)).toBe("9.0");
    await i18n.changeLanguage("pl");
  });
```

- [ ] **Step 2: Run: `npm test`** — Expected: FAIL (`hardcodedPolish` findings in the files removed from `PENDING`).

- [ ] **Step 3: Migracja**

Components use `const { t } = useTranslation();` and `t("now.…")`, `t("postgame.…")`; every `data-tip`, `title`, `aria-label`, `placeholder` and text node goes through `t`. `Chip.tsx` uses `i18n.t("common.ally")` / `"common.opponent"` / `"common.victory"` / `"common.defeat"`. `errors.ts`: fallback `i18n.t("common.unknownError")`. `format.ts`: plurals through `i18n.t("common.matches", { count })` etc.; `formatAgo` through `ago.*`; `formatRestore` through `settings.restore` (plural) and `settings.restoreBackup` („Poprzednia baza: {{backup}}”). `stats.ts`: `decimal` through `Intl.NumberFormat(i18n.language === "pl" ? "pl-PL" : "en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 })`. New keys in both JSON files; Polish values are the current literals, English professional and terse.

- [ ] **Step 4: Run: `npm run i18n && npm test && npm run check`** — Expected: PASS.

- [ ] **Step 5: [pełny zestaw]**

- [ ] **Step 6: Commit** — `git add -A && git commit -m "feat: translate the Now, Postgame and shared texts"`

### Task 14: Tłumaczenia — „Historia”

**Files:**
- Modify: `src/components/History.tsx`, `src/components/MatchDetail.tsx`, `src/components/ItemIcon.tsx`, `src/i18n/pl.json`, `src/i18n/en.json`, `src/i18n/i18n.test.ts`

- [ ] **Step 1: Test** — in `src/i18n/i18n.test.ts` remove from `PENDING`: `src/components/History.tsx`, `src/components/ItemIcon.tsx`, `src/components/MatchDetail.tsx`. Run `npm test` → Expected: FAIL (`hardcoded` findings).

- [ ] **Step 2: Migracja** — keys `history.*` (list, player page, match row, details, note field, tooltips; an unknown rune is `t("history.rune", { id })` → „Runa {{id}}”). Polish values = current literals; English professional.

- [ ] **Step 3: Run: `npm run i18n && npm test && npm run check`** — Expected: PASS.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: translate the History screen"`

### Task 15: Tłumaczenia — pierwsze uruchomienie, ustawienia, aplikacja

**Files:**
- Modify: `src/components/Setup.tsx`, `src/components/Settings.tsx`, `src/App.tsx`, `src/i18n/pl.json`, `src/i18n/en.json`, `src/i18n/i18n.test.ts`

- [ ] **Step 1: Test** — empty `PENDING` (remove the constant and pass `new Set()`); run `npm test` → Expected: FAIL (`hardcoded` findings in the three files).

- [ ] **Step 2: Migracja** — keys `setup.*`, `settings.*`, `app.*`. The setup error text in `Setup.test.tsx` („Nieprawidłowe dane: wybrany folder zawiera już bazę Déjà Queue”) stays — it is a core message, translated in Task 16 with its Polish value unchanged.

- [ ] **Step 3: Run: `npm run i18n && npm test && npm run check`** — Expected: PASS, and `PENDING` gone.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: translate setup, settings and the app shell"`

### Task 16: Język w rdzeniu — teksty rdzenia, wykrycie języka, zasobnik i okna dialogowe

**Files:**
- Create: `src-tauri/src/texts.rs`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/src/config.rs`, `src-tauri/src/model.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/tray.rs`, `src-tauri/src/error.rs`, and every file with a user-facing error payload (`update.rs`, `backup.rs`, `sync/mod.rs`, `db/*.rs`, `flow/*.rs`, `lcu/*.rs` — find them with `grep -rn "AppError::\(Message\|InvalidData\|System\|NotFound\)(" src-tauri/src` and `invalid(`)
- Modify: `src/i18n/pl.json`, `src/i18n/en.json`, `src/types.ts`, `src/api.ts`
- Test: tests in `src-tauri/src/texts.rs`, `src-tauri/src/config.rs`, `src-tauri/src/error.rs`

**Interfaces:**
- Produces (`texts.rs`): `pub enum Lang { Pl, En }` (serialised lowercase), `pub fn lang() -> Lang`, `pub fn set_lang(lang: Lang)`, `pub fn lang_from_locale(locale: &str) -> Lang`, `pub fn system_lang() -> Lang`, `pub fn text_in(lang: Lang, key: &str) -> String`, `pub fn text(key: &str) -> String`, `pub fn fill(template: &str, args: &[&str]) -> String`, `pub fn keys(lang: Lang) -> &'static BTreeMap<String, String>`.
- Produces: `Config.language: Option<Lang>` (unknown value → `None`), `Config::lang(&self) -> Lang`; `SettingsView.language: Lang`; command `set_settings(app, autostart, check_updates, language: Option<String>)`; `AppError::user_message(&self, lang: Lang) -> String`; `tray::set_language(app: &AppHandle)`; managed state `tray::TrayMenu`.
- Consumes: the `core` section of the JSON files: `core.tray.{open,history,settings,quit}`, `core.dialog.{pickDataDir,saveBackup,pickBackup,zipFilter}`, `core.error.*` (templates with `{}` placeholders and one key per payload text).

- [ ] **Step 1: Testy rdzenia**

`src-tauri/src/texts.rs` tests:
```rust
    #[test]
    fn every_core_key_exists_in_both_languages() {
        let pl = keys(Lang::Pl);
        let en = keys(Lang::En);
        assert!(!pl.is_empty());
        assert_eq!(pl.keys().collect::<Vec<_>>(), en.keys().collect::<Vec<_>>());
        for (key, value) in pl.iter().chain(en.iter()) {
            assert!(!value.is_empty() && !value.contains("TODO"), "{key}");
        }
        for key in ["core.tray.open", "core.tray.quit", "core.dialog.pickDataDir", "core.error.db", "core.error.emptyNote"] {
            assert!(pl.contains_key(key) && en.contains_key(key), "{key}");
        }
    }

    #[test]
    fn text_follows_the_language_and_an_unknown_key_is_returned_verbatim() {
        assert_eq!(text_in(Lang::Pl, "core.tray.quit"), "Zakończ");
        assert_eq!(text_in(Lang::En, "core.tray.quit"), "Quit");
        assert_eq!(text_in(Lang::En, "core.error.nieMa"), "core.error.nieMa");
    }

    #[test]
    fn fill_replaces_placeholders_in_order() {
        assert_eq!(fill("Błąd bazy danych: {}", &["x"]), "Błąd bazy danych: x");
        assert_eq!(fill("{} i {}", &["a", "b"]), "a i b");
    }

    #[test]
    fn polish_locale_means_polish_everything_else_english() {
        assert_eq!(lang_from_locale("pl-PL"), Lang::Pl);
        assert_eq!(lang_from_locale("pl"), Lang::Pl);
        assert_eq!(lang_from_locale("PL-pl"), Lang::Pl);
        assert_eq!(lang_from_locale("en-US"), Lang::En);
        assert_eq!(lang_from_locale("de-DE"), Lang::En);
        assert_eq!(lang_from_locale(""), Lang::En);
    }
```
`src-tauri/src/config.rs` tests: in `config_roundtrip` use `language: Some(Lang::En)` for `changed`; add:
```rust
    #[test]
    fn unknown_language_in_config_falls_back_to_automatic() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("config.json"), r#"{"language":"xx"}"#).unwrap();

        assert_eq!(Config::load(dir.path()).unwrap().language, None);
        assert_eq!(Config::default().lang(), system_lang());
    }
```
`src-tauri/src/error.rs` tests: keep `messages_are_polish`; add
```rust
    #[test]
    fn messages_follow_the_language() {
        assert_eq!(AppError::EmptyNote.user_message(Lang::En), "The note is empty");
        assert_eq!(
            AppError::NotFound("x".into()).user_message(Lang::En),
            "Not found: x"
        );
        assert_eq!(AppError::EmptyNote.user_message(Lang::Pl), "Notatka jest pusta");
    }
```

- [ ] **Step 2: Run: `cargo test --manifest-path src-tauri/Cargo.toml --lib texts`** — Expected: FAIL (no module `texts`).

- [ ] **Step 3: Teksty rdzenia**

`texts.rs` reads both files with `include_str!("../../../src/i18n/pl.json")` / `en.json`, flattens the `core` section once per language (`OnceLock<BTreeMap<String, String>>`), keeps the current language in a private `AtomicU8` (default `Pl`); `text_in` falls back to the other language when a key is missing, then returns the key. `system_lang` reads `LocaleName` (REG_SZ) from `HKCU\Control Panel\International` with `winreg`; any failure → `En`.
JSON: add the `core` section to both files. Polish values are the current literals: tray „Otwórz”, „Historia”, „Ustawienia”, „Zakończ”; dialog titles „Wybierz folder danych Déjà Queue”, „Zapisz kopię danych Déjà Queue”, „Wybierz kopię danych Déjà Queue”, filter „Kopia danych”; error templates from `error.rs` (`db` „Błąd bazy danych: {}”, `io` „Błąd plików: {}”, `json` „Błąd formatu danych: {}”, `http` „Błąd połączenia: {}”, `emptyNote` „Notatka jest pusta”, `notFound` „Nie znaleziono: {}”, `invalidData` „Nieprawidłowe dane: {}”, `system` „Błąd systemu: {}”, `lcuUnauthorized`, `lcuNotFound`, `lcuTransport` „Brak połączenia z klientem League: {}”, `lcuProtocol` „Nieoczekiwana odpowiedź klienta League: {}”) and one `core.error.<name>` per payload literal found by the grep listed under Files (English: „Database error: {}”, „The note is empty”, „Not found: {}”, …).
`error.rs`: `Display` → `write!(f, "{}", self.user_message(lang()))`; `user_message` builds every variant from the templates. `update.rs::invalid` and every payload site: `text("core.error.<name>")` or `fill(&text("core.error.<template>"), &[&detail])`. Internal payloads that are only appended as detail (e.g. `LcuError::Transport(String)`) keep their content.

- [ ] **Step 4: Język w konfiguracji i polecenia**

`config.rs`: `pub language: Option<Lang>` with `#[serde(default, deserialize_with = "optional_lang")]` (unknown string → `None`), `pub fn lang(&self) -> Lang { self.language.unwrap_or_else(system_lang) }`. `model.rs`: `SettingsView.language: Lang`. `commands.rs`: `settings_view` fills `language: cfg.lang()`; `set_settings` takes `language: Option<String>`, maps `"pl"`/`"en"` to `Lang` (anything else → `AppError::InvalidData(text("core.error.unknownLanguage"))`), saves, then `texts::set_lang(cfg.lang())` and `tray::set_language(&app)` when the language changed; dialog titles and the ZIP filter through `text("core.dialog.…")`. `tray.rs`: `pub struct TrayMenu { open, history, settings, quit: MenuItem<tauri::Wry> }` built in `create` and managed with `app.manage`; `pub fn set_language(app: &AppHandle)` calls `set_text` on each item with `text("core.tray.…")`. `lib.rs`: `texts::set_lang(cfg.lang());` right after `Config::load`, before `tray::create`; `mod texts;`.
`src/types.ts`: `SettingsView.language: Lang`; `src/api.ts`: `setSettings(changes: { autostart?: boolean; checkUpdates?: boolean; language?: Lang })` passing `language: changes.language ?? null`; test mocks' `settings` objects get `language: "pl" as const`.

- [ ] **Step 5: Run: `cargo test --manifest-path src-tauri/Cargo.toml`, `npm run i18n`, `npm test`, `npm run check`** — Expected: PASS.

- [ ] **Step 6: [pełny zestaw]**

- [ ] **Step 7: Commit** — `git add -A && git commit -m "feat: core texts and language in the Rust core"`

### Task 17: Przełącznik języka i język przy starcie

**Files:**
- Modify: `src/components/Settings.tsx`, `src/main.tsx`, `src/i18n/index.ts`, `src/components/Settings.test.tsx`

**Interfaces:**
- Produces: `export async function applyLanguage(lang: Lang): Promise<void>` in `src/i18n/index.ts` (changes the library language and sets `document.documentElement.lang`); Settings group „Język” with radios `Polski` and `English` (names are not translated).

- [ ] **Step 1: Test**

In `src/components/Settings.test.tsx`: the group-order assertion becomes `["Uruchamianie", "Język", "Dane", "Aktualizacje"]`; add:
```tsx
  it("język da się przełączyć, a zmiana trafia do rdzenia i do dokumentu", async () => {
    const i18n = (await import("../i18n")).default;
    render(<Settings onClose={onClose} />);
    expect(await screen.findByRole("radio", { name: "Polski" })).toBeChecked();

    await userEvent.click(screen.getByRole("radio", { name: "English" }));

    expect(setSettings).toHaveBeenCalledWith({ language: "en" });
    await waitFor(() => expect(i18n.language).toBe("en"));
    expect(document.documentElement.lang).toBe("en");
    expect(screen.getByRole("heading", { name: "Data" })).toBeInTheDocument();
    await i18n.changeLanguage("pl");
    document.documentElement.lang = "pl";
  });
```
(the English heading for „Dane” is `Data`.) `setSettings` mock resolves `{ ...settings, ...changes }` → `language: "en"`.

- [ ] **Step 2: Run: `npm test -- Settings`** — Expected: FAIL.

- [ ] **Step 3: Implementacja**

`src/i18n/index.ts`: `applyLanguage(lang)` = `await i18next.changeLanguage(lang); document.documentElement.lang = lang;`. `Settings.tsx`: group „Język” (`h3`) with two `.opt` radios `name="settings-language"`; on change call `change({ language })`, and after the returned settings apply `applyLanguage(settings.language)`. `main.tsx`: before rendering — `const settings = await api.getSettings().catch(() => null); await applyLanguage(settings?.language ?? "pl");` then render.

- [ ] **Step 4: [pełny zestaw]**

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat: language switch in settings and startup language"`

### Task 18: Sprawdzenie tłumaczeń na żywo

- [ ] **Step 1:** `npm run demo` in the background; capture „Teraz”, „Koniec gry”, „Historia” (with expanded match), „Ustawienia” and the first-run card in Polish, then switch to English in settings and capture the same screens; check that no key name (text with a dot like `history.search`) is visible anywhere, plurals read correctly (list header, „X meczów”), and no text is cut off in the narrower English/Polish variants. Fix in the owning files; commit `fix: …`.

- [ ] **Step 2:** In the development build (not demo) with the League client closed: the idle screen shows the „off” variant in the right language and the tray menu is in the same language.

---

## Etap D — Repozytorium

### Task 19: CI i Dependabot

**Files:**
- Create: `.github/workflows/ci.yml`, `.github/dependabot.yml`

- [ ] **Step 1: Workflow**

`.github/workflows/ci.yml`:
```yaml
# Continuous integration for pull requests and pushes to main: frontend and core checks, then a
# build of the portable program (no installer).
name: CI

on:
  pull_request:
  push:
    branches: [main]

permissions:
  contents: read

concurrency:
  group: ci-${{ github.ref }}
  cancel-in-progress: true

jobs:
  ci:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4

      - uses: actions/setup-node@v4
        with:
          node-version: 24
          cache: npm

      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy

      - uses: Swatinem/rust-cache@v2
        with:
          workspaces: src-tauri

      - run: npm ci
      - run: npm run check
      - run: npm test
      - run: npm run build
      - run: cargo fmt --manifest-path src-tauri/Cargo.toml --check
      - run: cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
      - run: cargo test --manifest-path src-tauri/Cargo.toml
      - run: npx tauri build --no-bundle

      - uses: actions/upload-artifact@v4
        with:
          name: dejavu-queue-windows-x64
          path: src-tauri/target/release/dejavu-queue.exe
          if-no-files-found: error
```
`.github/dependabot.yml`:
```yaml
version: 2
updates:
  - package-ecosystem: npm
    directory: /
    schedule:
      interval: weekly
  - package-ecosystem: cargo
    directory: /src-tauri
    schedule:
      interval: weekly
  - package-ecosystem: github-actions
    directory: /
    schedule:
      interval: weekly
```

- [ ] **Step 2: Sprawdzenie** — Run: `npx --yes yaml .github/workflows/ci.yml > /dev/null && npx --yes yaml .github/dependabot.yml > /dev/null && npm run build` — Expected: both files parse; the frontend builds.

- [ ] **Step 3: Commit** — `git add -A && git commit -m "ci: add continuous integration and Dependabot"`

### Task 20: Licencja i pliki publicznego repozytorium

**Files:**
- Create: `LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`, `.github/ISSUE_TEMPLATE/bug_report.yml`, `.github/ISSUE_TEMPLATE/feature_request.yml`, `.github/ISSUE_TEMPLATE/config.yml`, `.github/pull_request_template.md`, `.github/ruleset-main.json`
- Modify: `package.json`, `src-tauri/Cargo.toml`

- [ ] **Step 1: Pliki**

- `LICENSE` — the standard MIT text, `Copyright (c) 2026 TypowyPiteR`. `package.json` gets `"license": "MIT"`; `Cargo.toml` gets `license = "MIT"`.
- `CONTRIBUTING.md` (English): prerequisites (Node 24+, Rust stable MSVC, Visual Studio Build Tools with C++, WebView2), commands (`npm install`, `npm run demo`, `npm test`, `npm run typecheck`, `npm run check`, `npm run build`, `cargo fmt/check/clippy/test` with `--manifest-path src-tauri/Cargo.toml`, `npx tauri dev`, `npx tauri build --no-bundle`), project layout (`src/`, `src-tauri/src/`, `src/i18n/`, `docs/`), conventions (Conventional Commits in English; code comments may stay Polish; every user-visible text through `src/i18n/*.json`, new keys added with `npm run i18n` and translated in both files; the League client is read-only; no player data or credentials in fixtures), pull-request flow (fork → branch → PR → CI green → owner reviews and squash-merges), bug reports through the issue form, security through `SECURITY.md`, licence of contributions (MIT).
- `CODE_OF_CONDUCT.md` — Contributor Covenant, version 2.1, full standard text, enforcement contact `https://github.com/TypowyPiteR`.
- `SECURITY.md` (English): supported versions (latest release only), how to report (GitHub's private vulnerability reporting "Report a vulnerability"; do not open a public issue), what is in scope (update signature verification, handling of the League client credentials, anything sending player data off the machine), what is not (the unofficial client API itself, SmartScreen warnings).
- `CHANGELOG.md` — Keep a Changelog header, `## [Unreleased]`, `## [0.1.0]` with `### Added`: the app's features as shipped after this tour (Now / Postgame / History screens, notes, history import and backfill, data folder choice with ZIP export and import, tray and autostart, portable zip with signed updates from GitHub Releases, Polish and English interface, demo mode).
- `.github/ISSUE_TEMPLATE/bug_report.yml` — form: version, Windows version, interface language, League client language, what happened, steps to reproduce, expected behaviour, screenshots, logs (with a warning not to paste credentials or other players' data); `feature_request.yml` — problem, proposed solution, alternatives; `config.yml` — `blank_issues_enabled: false`, one contact link „Security vulnerability” → `SECURITY.md`.
- `.github/pull_request_template.md` — what and why, how it was tested, screenshots for interface changes, checklist (tests and `npm run check` pass, texts added to both translation files, no player data or credentials included).
- `.github/ruleset-main.json`:
```json
{
  "name": "main",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    {
      "type": "pull_request",
      "parameters": {
        "required_approving_review_count": 1,
        "dismiss_stale_reviews_on_push": false,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "required_review_thread_resolution": false,
        "allowed_merge_methods": ["squash"]
      }
    },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": false,
        "do_not_enforce_on_create": true,
        "required_status_checks": [{ "context": "ci" }]
      }
    }
  ],
  "bypass_actors": [{ "actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always" }]
}
```

- [ ] **Step 2: Sprawdzenie** — Run: `node -e "JSON.parse(require('fs').readFileSync('.github/ruleset-main.json','utf8')); for (const f of ['bug_report','feature_request','config']) require('fs').accessSync('.github/ISSUE_TEMPLATE/'+f+'.yml'); console.log('ok')"` — Expected: `ok`.

- [ ] **Step 3: Commit** — `git add -A && git commit -m "docs: add license and community health files"`

### Task 21: README po angielsku ze zrzutami ekranu

**Files:**
- Create: `docs/screenshots/now.png`, `docs/screenshots/postgame.png`, `docs/screenshots/history.png`, `docs/screenshots/settings.png`
- Modify: `README.md` (full rewrite in English)

- [ ] **Step 1: Zrzuty** — `npm run demo` in the background; with the CDP scripts remove the `.dqdemo` badge (`document.querySelector(".dqdemo")?.remove()`), set the window to 1400 × 860 and capture: the „Now” screen with cards, „Postgame”, „History” with the first match expanded (click `.m-row`), and the settings window. Save as PNG under `docs/screenshots/`. Expected: four files, each 1400 × 860, sample names only.

- [ ] **Step 2: README** — sections: title and one-paragraph pitch; screenshot of „Now”; features (Now, Postgame, History, tray, updates); download and run (portable zip from Releases, SmartScreen note, WebView2 note); privacy (all data stays on the computer, read-only use of the client's local API, no Riot API, no telemetry, the only outgoing traffic is GitHub update checks); where the data lives; interface languages (Polish and English, follows Windows, switch in settings); build from source (link to CONTRIBUTING); project layout; contributing; licence (MIT); disclaimer (not endorsed by Riot Games; League of Legends and Riot Games are trademarks of Riot Games, Inc.; the app uses an unofficial client API and the risk of the account being flagged cannot be ruled out). Screenshots included with relative paths; a note that screenshots show sample data.

- [ ] **Step 3: Sprawdzenie** — all links in `README.md` resolve to existing files or valid URLs; no Polish text; `grep -c "[ąćęłńóśźż]" README.md` → `0` (the product name „Déjà Queue” has no such letters).

- [ ] **Step 4: Commit** — `git add -A && git commit -m "docs: English README with screenshots"`

### Task 22: Konfiguracja repozytorium na GitHubie

**Files:** none in the repository (settings on GitHub)

- [ ] **Step 1: GitHub CLI — wymaga potwierdzenia UAC użytkownika** — Run: `winget install --id GitHub.cli -e --accept-source-agreements --accept-package-agreements`; afterwards in a new shell `gh --version` prints a version.

- [ ] **Step 2: Logowanie — krok użytkownika** — the user runs in a terminal: `gh auth login --hostname github.com --git-protocol https --web` and completes the browser login. Check: `gh auth status` lists `github.com`.

- [ ] **Step 3: Sekrety — krok użytkownika** — the user runs (the files are read directly, nothing is printed):
```bash
gh secret set TAURI_SIGNING_PRIVATE_KEY --repo TypowyPiteR/DejaVuQueue < ci/dejavu-queue.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo TypowyPiteR/DejaVuQueue < ci/dejavu-queue.key.password
gh secret list --repo TypowyPiteR/DejaVuQueue
```
Expected: both names listed.

- [ ] **Step 4: Ustawienia repozytorium** — Run (after the first push requested by the user):
```bash
gh repo edit TypowyPiteR/DejaVuQueue \
  --description "Local Windows app that shows who you play League of Legends with: teammates and opponents at a glance, notes after each game and a searchable history of past encounters." \
  --add-topic league-of-legends --add-topic lol --add-topic tauri --add-topic rust --add-topic react --add-topic typescript --add-topic windows --add-topic desktop-app --add-topic lcu \
  --enable-issues --enable-wiki=false --enable-discussions=false \
  --enable-squash-merge --enable-merge-commit=false --enable-rebase-merge=false --delete-branch-on-merge
gh api -X PUT repos/TypowyPiteR/DejaVuQueue/private-vulnerability-reporting
```

- [ ] **Step 5: Zestaw reguł** — after the first CI run read the check context: `gh api repos/TypowyPiteR/DejaVuQueue/commits/main/check-runs --jq ".check_runs[].name"`; if it differs from `ci`, update `"context"` in `.github/ruleset-main.json` and commit `ci: required check name`. Then apply:
```bash
gh api repos/TypowyPiteR/DejaVuQueue/rulesets -X POST --input .github/ruleset-main.json
gh api repos/TypowyPiteR/DejaVuQueue/rulesets
```
Expected: the ruleset listed with `enforcement: active`. Verify the bypass: a direct push to `main` by the owner is accepted (it happens with the user's push anyway).

- [ ] **Step 6: Widoczność — krok użytkownika, na jego życzenie** — `gh repo edit TypowyPiteR/DejaVuQueue --visibility public --accept-visibility-change-consequences`.

---

## Etap E — Dokumenty, build wydaniowy, odbiór

### Task 23: Dokumentacja zgodna ze stanem po naprawach

**Files:**
- Modify: `docs/superpowers/specs/2026-12-22-deja-queue-design.md`, `docs/release.md`, `docs/odbior/0.1.0.md`

- [ ] **Step 1: Projekt aplikacji** — amend in place, each change marked „(zmienione 2026-12-22, tura napraw)”: [D7] without token; [D11] new settings contents; [D14] first run without the match-count question, import of 20; [D19] status screen with four variants; §8.1 top bar (mark as SVG, „Historia” as icon, gear highlighted); §8.2 the dot's third state and the status screens; §8.4 „Historia” (list order, match row with duration, expanded match); §9 look rules („Zwycięstwo / Porażka”); §10 updates without token; §11 and §15 memory criterion — private memory below 200 MB; §15 item 5 (import of 20 at first run, in the background) and item 7 (update check without a token); §2/§4 note that the interface is Polish and English.

- [ ] **Step 2: Instrukcja wydania** — `docs/release.md`: remove the token item; add the note about the icon in the built program (`cargo clean -p dejavu-queue --release` after changing icon files locally); add a chapter „Konfiguracja repozytorium” with the commands of Task 22; release steps: tag on the final commit, `git push origin main && git push origin v0.1.0` on the user's request.

- [ ] **Step 3: Odbiór** — `docs/odbior/0.1.0.md`: criteria table aligned with the amended spec (5, 7, 8); every statement about the GitHub token and the private repository removed (criterion 7 and the notes); the measured values re-filled after Task 24; the anonymised wording stays; the unexplained one-off re-show of the hidden window stays recorded as an observation; a list of checks that need a real game for the user to tick.

- [ ] **Step 4: Commit** — `git add -A && git commit -m "docs: align the design, release guide and acceptance record with the repairs"`

### Task 24: Build wydaniowy, pomiar pamięci, sprzątanie

**Files:** none in the repository

- [ ] **Step 1: Sprzątanie** — `rm -rf probe` (git-ignored test programs of the update probe); confirm `.superpowers/do-poprawy.md` has every item ticked.

- [ ] **Step 2: Build** — `export PATH="/c/Users/piotr/.cargo/bin:$PATH"; cd src-tauri && cargo clean -p dejavu-queue --release && cd .. && npx tauri build --no-bundle`; then `Compress-Archive -Path src-tauri/target/release/dejavu-queue.exe -DestinationPath "$TEMP/dq-final/DejaVuQueue_0.1.0_x64.zip"` in PowerShell. Expected: exe and zip built; zip below 15 MB.

- [ ] **Step 3: Pomiar pamięci** — unpack the zip into a fresh folder, start `dejavu-queue.exe` with the registry data folder pointing to a test folder (as in the previous acceptance), show the window on „Historia”, run `%TEMP%\dq-shots\memory.ps1`; record the sum of private bytes of all `dejavu-queue` and its WebView2 processes. Expected: below 200 MB. Record the zip size and the memory in `docs/odbior/0.1.0.md`; stop the test instance and restore the registry value and the autostart entry.

- [ ] **Step 4: Odbiór użytkownika** — start the release build for the user (`Start-Process`, it reads the registry data folder) with a short checklist: first-run card, „Teraz” status screens, „Koniec gry”, „Historia” (list order, match row, expanded match, notes with buttons), settings window (bar, scroll, click outside), language switch, tray menu language.

- [ ] **Step 5: Commit** — `git add -A && git commit -m "docs: acceptance record after the repair tour"`

### Task 25: Przegląd całej gałęzi i tag

- [ ] **Step 1: Przegląd** — dispatch a fresh reviewer (skill `superpowers:requesting-code-review`) over `main..feat/app` with the spec of the tour; fix findings task-by-task with commits `fix: …`; re-run **[pełny zestaw]**.

- [ ] **Step 2: Tag** — `git tag -a v0.1.0 -m "Déjà Queue 0.1.0"` on the final commit (local only).

- [ ] **Step 3: Po akceptacji użytkownika** — remove the backup reference: `git update-ref -d refs/backup/przed-przepisaniem; git reflog expire --expire=now --all && git gc --prune=now`.

- [ ] **Step 4: Publikacja — tylko na życzenie użytkownika** — `git push origin main`, `git push origin v0.1.0`, visibility change (Task 22 Step 6), then ruleset (Task 22 Step 5).

