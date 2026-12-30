// Zrzuty ekranów wydania: uruchamia zbudowany program w trybie demo, ustawia angielski i zapisuje
// sześć ekranów — „Game”, „Postgame”, „History”, „Settings”, „Arena”, „Lobby” (listę nazw i plików
// trzyma scripts/release-screens.mjs). Zrzuty są z tego właśnie programu, więc strona wydania
// i README pokazują dokładnie tę wersję.
//
// Bez klienta League demo nie ma ikon postaci, przedmiotów i zaklęć (pokazuje kafelki z literą),
// więc skrypt wstawia je do folderu danych demo z Data Dragon — publicznego zasobu Riota.
// Bez sieci skrypt robi zrzuty bez ikon i o tym informuje.
//
// Użycie: node scripts/release-shots.mjs <program.exe> <katalog-docelowy>

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { release, userInfo } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { SCREENSHOTS, screenshotFile } from "./release-screens.mjs";

const [, , programArg, outArg] = process.argv;
if (!programArg || !outArg) {
  console.error("Użycie: node scripts/release-shots.mjs <program.exe> <katalog-docelowy>");
  process.exit(2);
}
const program = resolve(programArg);
const outDir = resolve(outArg);
if (!existsSync(program)) {
  console.error(`Nie ma programu: ${program}`);
  process.exit(2);
}
mkdirSync(outDir, { recursive: true });
const repoRoot = fileURLToPath(new URL("..", import.meta.url));
const PORT = 9333;
const exeName = basename(program);

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// --- Ikony z Data Dragon -------------------------------------------------------------

const DATA_DRAGON = "https://ddragon.leagueoflegends.com";
const COMMUNITY_DRAGON = "https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default";
// Nazwy plików zaklęć przywoływacza w Data Dragon; id spoza tabeli są pomijane ze stosownym
// komunikatem.
const SPELL_IMAGES = {
  3: "SummonerExhaust",
  4: "SummonerFlash",
  6: "SummonerHaste",
  7: "SummonerHeal",
  11: "SummonerSmite",
  12: "SummonerTeleport",
  14: "SummonerDot",
  21: "SummonerBarrier",
};

// Co demo losuje: te same stałe co w rdzeniu, czytane z jego źródła, żeby nie dublować list.
function demoPools() {
  const path = join(repoRoot, "src-tauri", "src", "demo", "mod.rs");
  const source = readFileSync(path, "utf8");
  const pool = (name) => {
    const match = source.match(new RegExp(`const ${name}: \\[i64; \\d+\\] = \\[([\\d\\s,]+)\\]`));
    if (!match) throw new Error(`W ${path} nie ma puli ${name}.`);
    return match[1]
      .split(",")
      .map((id) => id.trim())
      .filter(Boolean)
      .map(Number);
  };
  return {
    champions: pool("CHAMPIONS"),
    spells: pool("SPELLS"),
    items: [...pool("ITEMS"), ...pool("TRINKETS")],
    perks: [...pool("KEYSTONES"), ...pool("ROW_RUNES")],
  };
}

async function fetchJson(url) {
  const response = await fetch(url, { signal: AbortSignal.timeout(20_000) });
  if (!response.ok) throw new Error(`HTTP ${response.status} dla ${url}`);
  return response.json();
}

async function inParallel(items, worker, width = 6) {
  let next = 0;
  const run = async () => {
    while (next < items.length) await worker(items[next++]);
  };
  await Promise.all(Array.from({ length: Math.min(width, items.length) }, run));
}

// Wstawia ikony do pamięci podręcznej demo (`ikony/<rodzaj>/<id>.png` obok bazy), skąd program
// bierze je w pierwszej kolejności. Zwraca liczbę ikon, których nie udało się pobrać.
async function putIcons(dataDir) {
  const pools = demoPools();
  const version = (await fetchJson(`${DATA_DRAGON}/api/versions.json`))[0];
  const championList = await fetchJson(`${DATA_DRAGON}/cdn/${version}/data/en_US/champion.json`);
  const fileOf = new Map(Object.values(championList.data).map((entry) => [Number(entry.key), entry.image.full]));
  const images = `${DATA_DRAGON}/cdn/${version}/img`;
  const jobs = [];
  // Rzeczy, których źródło nie ma (np. przedmiot usunięty z gry) — tylko zgłaszane.
  const notes = [];
  // Ikony, których nie udało się pobrać.
  const failed = [];
  for (const id of pools.champions) {
    const file = fileOf.get(id);
    if (file) jobs.push([join("champion", `${id}.png`), `${images}/champion/${file}`]);
    else notes.push(`champion ${id}: brak na Data Dragon`);
  }
  for (const id of pools.spells) {
    const name = SPELL_IMAGES[id];
    if (name) jobs.push([join("spell", `${id}.png`), `${images}/spell/${name}.png`]);
    else notes.push(`spell ${id}: nieznana nazwa pliku`);
  }
  for (const id of pools.items) {
    jobs.push([join("item", `${id}.png`), `${images}/item/${id}.png`]);
  }
  // Ikony przywoływaczy kart lobby demo (niskie numery, jak w `Demo::set_lobby`). Klient daje je
  // jako JPEG, tu są PNG — program bierze każdą z tych dwóch postaci pliku.
  for (const id of [0, 1, 2, 3, 4]) {
    jobs.push([join("profile", `${id}.png`), `${images}/profileicon/${id}.png`]);
  }
  // Runy: Data Dragon ich nie udostępnia, więc idą z CommunityDragon — lustra danych gry.
  // Ścieżka bierze się z jego listy run, tylko całkowicie małymi literami (w liście jest
  // „Styles/Domination/…”, w magazynie „styles/domination/…”). Gdy ich nie uda się pobrać, kółka
  // run w demo pokazują literę nazwy — tak działa program bez ikony.
  // Niedostępna lista run nie kosztuje ikon z Data Dragon.
  let perkIcon = new Map();
  try {
    const perkList = await fetchJson(`${COMMUNITY_DRAGON}/v1/perks.json`);
    perkIcon = new Map(perkList.map((perk) => [perk.id, perk.iconPath]));
  } catch (problem) {
    notes.push(`lista run: ${problem.message}`);
  }
  for (const id of pools.perks) {
    const path = perkIcon.get(id);
    if (!path) {
      if (perkIcon.size > 0) notes.push(`perk ${id}: brak na liście run`);
      continue;
    }
    const relative = path.replace("/lol-game-data/assets/", "").toLowerCase();
    jobs.push([join("perk", `${id}.png`), `${COMMUNITY_DRAGON}/${relative}`]);
  }
  const pending = jobs.filter(([relative]) => !existsSync(join(dataDir, "ikony", relative)));
  await inParallel(pending, async ([relative, url]) => {
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(20_000) });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      const target = join(dataDir, "ikony", relative);
      mkdirSync(dirname(target), { recursive: true });
      writeFileSync(target, Buffer.from(await response.arrayBuffer()));
    } catch (problem) {
      failed.push(`${relative.replace(/\\/g, "/")}: ${problem.message}`);
    }
  });
  console.log(`ikony: ${pending.length - failed.length} z ${pending.length} pobrane, wstawione do ${join(dataDir, "ikony")}`);
  for (const line of notes) console.warn(`  brak: ${line}`);
  for (const line of failed) console.warn(`  nie pobrano: ${line}`);
  return failed.length;
}

// --- Program i okno -------------------------------------------------------------------

let child = null;
let exited = null;
let output = "";

async function startApp() {
  // Port zajęty przez coś innego (np. zostawione demo z portem) oznaczałoby sterowanie cudzym oknem.
  try {
    await fetch(`http://127.0.0.1:${PORT}/json`, { signal: AbortSignal.timeout(1000) });
    throw new Error(`port ${PORT} już odpowiada — coś innego go używa (zostawione demo z portem?).`);
  } catch (problem) {
    if (/już odpowiada/.test(problem.message)) throw problem;
  }
  output = "";
  // Portu nie przekazuje zmienna środowiskowa WebView2 (na runnerze GitHuba jest pomijana), tylko
  // sam program: w trybie demo rozumie `--demo-debug-port=<liczba>`, dodaje go do argumentów
  // swojej przeglądarki i daje jej wtedy własny profil (w folderze danych demo).
  child = spawn(program, ["--demo", `--demo-debug-port=${PORT}`], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  // Wyjście programu (ostatnie 4 KB) — do diagnozy, gdy okno nie wstanie.
  for (const stream of [child.stdout, child.stderr]) {
    stream.on("data", (chunk) => {
      output = (output + chunk.toString()).slice(-4000);
    });
  }
  exited = new Promise((done) => child.once("exit", () => done(true)));
  child.once("error", (problem) => {
    output += `\nnie udało się uruchomić programu: ${problem.message}`;
  });
}

// Zabija program z całym drzewem procesów (WebView2) — także przy przerwaniu przebiegu.
function killChild() {
  if (!child || child.exitCode !== null) return;
  try {
    execFileSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore", timeout: 20_000 });
  } catch {
    /* już nie działa */
  }
}
for (const signal of ["SIGINT", "SIGBREAK", "SIGHUP", "SIGTERM"]) {
  process.on(signal, () => {
    killChild();
    process.exit(130);
  });
}
process.on("exit", killChild);

// Co wiadomo o programie, który nie wystawił okna: czy żyje, co wypisał, czy słucha portu.
async function diagnose(lastError) {
  const lines = [];
  try {
    lines.push(`program: pid ${child?.pid}, kod wyjścia ${child?.exitCode ?? "brak (działa)"}`);
  } catch {
    /* brak procesu */
  }
  lines.push(`pobieranie strony: ${lastError ?? "brak odpowiedzi"}`);
  for (const [label, command, args, pattern] of [
    ["procesy", "tasklist", ["/FO", "CSV", "/NH"], /dejavu-queue|msedgewebview2/i],
    ["port", "netstat", ["-ano"], new RegExp(`:${PORT}\\b`)],
  ]) {
    try {
      const text = execFileSync(command, args, { encoding: "utf8", timeout: 20_000 });
      const hits = text.split(/\r?\n/).filter((line) => pattern.test(line));
      lines.push(`${label}: ${hits.length === 0 ? "brak" : hits.slice(0, 8).join(" | ")}`);
    } catch (problem) {
      lines.push(`${label}: nie udało się odczytać (${problem.message.split("\n")[0]})`);
    }
  }
  for (const host of ["localhost", "[::1]"]) {
    try {
      const response = await fetch(`http://${host}:${PORT}/json`, { signal: AbortSignal.timeout(2000) });
      lines.push(`${host}: HTTP ${response.status}`);
    } catch (problem) {
      lines.push(`${host}: ${problem.cause?.code ?? problem.message}`);
    }
  }
  // Wiersz poleceń przeglądarki programu: czy przełącznik portu i nasz profil w ogóle do niej trafiły.
  try {
    const text = execFileSync(
      "powershell",
      ["-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | ForEach-Object { $_.CommandLine }"],
      { encoding: "utf8" },
    );
    const ours = text
      .split(/\r?\n/)
      .filter((line) => line.includes(`--webview-exe-name=${exeName}`));
    lines.push(`przeglądarka programu: ${ours.length} procesy`);
    for (const line of ours.slice(0, 2)) lines.push(`  ${line.trim().slice(0, 700)}`);
  } catch (problem) {
    lines.push(`przeglądarka programu: nie udało się odczytać (${problem.message.split("\n")[0]})`);
  }
  lines.push(`sesja: ${process.env.SESSIONNAME ?? "?"}, użytkownik ${userInfo().username}, Windows ${release()}`);
  // Polityki Edge i WebView2 z rejestru — mogą wyjaśniać zignorowany przełącznik.
  for (const key of [
    "HKLM\\SOFTWARE\\Policies\\Microsoft\\Edge",
    "HKCU\\SOFTWARE\\Policies\\Microsoft\\Edge",
    "HKLM\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2",
    "HKCU\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2",
  ]) {
    try {
      const text = execFileSync("reg", ["query", key], { encoding: "utf8", timeout: 20_000 }).trim();
      lines.push(`polityki ${key}:\n${text.split(/\r?\n/).slice(0, 16).join("\n")}`);
    } catch {
      lines.push(`polityki ${key}: brak`);
    }
  }
  lines.push(`wyjście programu (koniec):\n${output.trim() || "(nic nie wypisał)"}`);
  return lines.join("\n");
}

// Okno ma mieć rozmiar aplikacji, nie ekranu maszyny: ekran runnera GitHuba ma 1024 × 768, więc
// okno startuje zmniejszone i zrzuty wychodziły w układzie dla wąskiego okna. Prawdziwe okno
// programu ma trzy stałe rozmiary (src-tauri/src/window_size.rs: 1344×840, 1792×1120, 2688×1680),
// a `tauri.conf.json` ma `create: false` i tylko wartości początkowe. Bierzemy najmniejszy stały
// rozmiar — w nim układy mieszczą się bez pasków przewijania, a interfejs skaluje się tak samo na
// każdym. Win32 pozwala zrobić okno większe niż ekran, a rysowane programowo renderuje się także
// poza nim.
const windowSize = (() => {
  const path = join(repoRoot, "src-tauri", "src", "window_size.rs");
  const source = readFileSync(path, "utf8");
  const match = source.match(/width:\s*(\d+),\s*height:\s*(\d+)/);
  if (!match) throw new Error(`W ${path} nie ma stałego rozmiaru okna.`);
  return { width: Number(match[1]), height: Number(match[2]) };
})();

// Wspólny skrypt PowerShell dla obu wywołań okna: typy Win32, uchwyt okna programu i jego prostokąt.
function windowScript(body) {
  return `Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WinSize {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
}
"@
$p = Get-Process -Id ${child.pid}
$h = $p.MainWindowHandle
if ($h -eq [IntPtr]::Zero) { exit 1 }
$r = New-Object WinSize+RECT
[void][WinSize]::GetWindowRect($h, [ref]$r)
${body}`;
}

// Prostokąt okna z ramką: [lewa, góra, szerokość, wysokość].
function windowRect() {
  const script = windowScript(
    '"$($r.Left),$($r.Top),$($r.Right - $r.Left),$($r.Bottom - $r.Top)"',
  );
  return execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8", timeout: 20_000 })
    .trim()
    .split(",")
    .map(Number);
}

function moveWindow(left, top, width, height) {
  const script = windowScript(
    `[void][WinSize]::MoveWindow($h, ${left}, ${top}, ${width}, ${height}, $true)`,
  );
  execFileSync("powershell", ["-NoProfile", "-Command", script], { stdio: "ignore", timeout: 20_000 });
}

// Rozciąga okno, gdy jego zawartość jest mniejsza niż stały rozmiar aplikacji. Ten rozmiar to
// rozmiar zawartości, MoveWindow ustawia okno z ramką — ramka (przezroczyste pola zmiany rozmiaru)
// jest liczona z bieżącego okna. Czeka, aż strona obejmie nowy rozmiar.
async function fitWindow() {
  const inner = () => run(() => [window.innerWidth, window.innerHeight]);
  const [width, height] = await inner();
  if (width >= windowSize.width - 1 && height >= windowSize.height - 1) return;
  try {
    const [left, top, outerWidth, outerHeight] = windowRect();
    moveWindow(
      left,
      top,
      outerWidth - width + windowSize.width,
      outerHeight - height + windowSize.height,
    );
  } catch {
    console.warn(`okno: nie udało się rozciągnąć do ${windowSize.width} × ${windowSize.height} — zrzuty w rozmiarze, jaki jest`);
    return;
  }
  for (let i = 0; i < 25 && (await inner())[0] < windowSize.width - 1; i++) await sleep(200);
  const [nowWidth, nowHeight] = await inner();
  console.log(`okno: rozciągnięte z ${width} × ${height} do ${nowWidth} × ${nowHeight} px strony`);
}

async function stopApp() {
  if (child) {
    // Zamknięcie przez sam program; gdy okno nie odpowiada, zostaje zabite.
    await Promise.race([
      run(() => window.__TAURI_INTERNALS__?.invoke("quit") ?? true, undefined, 5000).catch(() => {}),
      sleep(5000),
    ]);
    if (!(await Promise.race([exited, sleep(5000).then(() => false)]))) killChild();
    await Promise.race([exited, sleep(5000)]);
  }
  child = null;
  if (ws) {
    try {
      ws.close();
    } catch {
      /* połączenie już zerwane */
    }
    ws = null;
  }
}
// Czeka, aż okno wystawi stronę do sterowania (port debugowania WebView2). Gdy nie wstaje,
// błąd niesie diagnozę: co z programem, co z portem i co wypisał.
async function waitForPage(limitMs) {
  const deadline = Date.now() + limitMs;
  let last = null;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(`http://127.0.0.1:${PORT}/json`, { signal: AbortSignal.timeout(2000) });
      const targets = await response.json();
      if (targets.some((target) => target.type === "page")) return;
      last = `HTTP ${response.status} bez strony`;
    } catch (problem) {
      last = problem.cause?.code ?? problem.message;
    }
    await sleep(300);
  }
  throw new Error(
    `Okno programu nie wystawiło strony do sterowania w ${Math.round(limitMs / 1000)} s.\n${await diagnose(last)}`,
  );
}

// --- Sterowanie oknem ----------------------------------------------------------------

let ws = null;
let nextId = 1;
const pending = new Map();

async function connect() {
  const targets = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
  const page = targets.find((target) => target.type === "page");
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, fail) => {
    ws.onopen = ok;
    ws.onerror = fail;
  });
  // Zerwane połączenie kończy wszystkie oczekiwania — przebieg nie może wisieć.
  const drop = (reason) => {
    for (const [id, settle] of pending) {
      pending.delete(id);
      settle.reject(new Error(reason));
    }
    pending.clear();
  };
  ws.addEventListener("close", () => drop("połączenie z oknem zerwane"));
  ws.addEventListener("error", () => drop("połączenie z oknem: błąd"));
  ws.addEventListener("message", (event) => {
    const message = JSON.parse(event.data);
    const settle = pending.get(message.id);
    if (settle) {
      pending.delete(message.id);
      clearTimeout(settle.timer);
      settle.resolve(message);
    }
  });
}

// Jedno zapytanie do okna z limitem czasu: okno, które nie odpowiada, kończy przebieg błędem.
function call(method, params, timeoutMs = 30_000) {
  return new Promise((resolve, reject) => {
    if (!ws || ws.readyState !== 1) return reject(new Error("połączenie z oknem zamknięte"));
    const id = nextId++;
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(new Error(`okno nie odpowiedziało w ${Math.round(timeoutMs / 1000)} s (${method})`));
    }, timeoutMs);
    pending.set(id, { resolve, reject, timer });
    ws.send(JSON.stringify({ id, method, params }));
  });
}

async function run(body, arg, timeoutMs) {
  const reply = await call(
    "Runtime.evaluate",
    {
      expression: `(${body})(${JSON.stringify(arg) ?? ""})`,
      awaitPromise: true,
      returnByValue: true,
    },
    timeoutMs,
  );
  if (reply.result?.exceptionDetails) {
    throw new Error("Błąd w oknie: " + JSON.stringify(reply.result.exceptionDetails).slice(0, 300));
  }
  return reply.result?.result?.value;
}

async function waitFor(condition, what, limitMs = 150_000) {
  const ready = await run(
    async ([source, limit]) => {
      const ok = new Function("return (" + source + ")");
      const started = Date.now();
      while (Date.now() - started < limit) {
        try {
          if (await ok()) return true;
        } catch {
          /* ekran jeszcze nie jest gotowy */
        }
        await new Promise((resolve) => setTimeout(resolve, 200));
      }
      return false;
    },
    [condition, limitMs],
    limitMs + 15_000,
  );
  if (!ready) throw new Error(`Czas minął: ${what}.`);
}

// `screen` — nazwa ekranu z listy zrzutów, `expected` — selektor tego, co ma być na ekranie tuż
// przed zrzutem (cykl demo sam zmienia ekrany).
async function shot(screen, expected) {
  const name = screenshotFile(screen);
  // Kursor poza kartami: najechanie otwiera dymek „Games together” i podświetla kartę, a po
  // rozciągnięciu okna kursor systemowy maszyny potrafi trafić na kartę. Neutralne miejsce to
  // pustka paska okna między nazwą programu a zakładkami.
  const park = await run(() => {
    document.activeElement?.blur?.();
    const brand = document.querySelector(".dqbrand")?.getBoundingClientRect();
    const tabs = document.querySelector(".dqtabs")?.getBoundingClientRect();
    return {
      x: Math.round(((brand?.right ?? 0) + (tabs?.left ?? window.innerWidth)) / 2),
      y: 22,
    };
  });
  await call("Input.dispatchMouseEvent", { type: "mouseMoved", x: park.x, y: park.y });
  await sleep(350);
  // Znacznik „Demo” znika, a ścieżka folderu danych dostaje neutralny tekst — zrzut ma pokazać
  // program, a nie maszynę, na której go zrobiono.
  await run(() => {
    document.querySelector(".dqdemo")?.remove();
    const path = document.querySelector(".settings .dir code");
    if (path) path.textContent = "C:\\Games\\DejaVuQueue\\data";
    return true;
  });
  await sleep(250);
  const shown = await run((selector) => Boolean(document.querySelector(selector)), expected);
  if (!shown) throw new Error(`przed zrzutem nie ma na ekranie „${expected}” — ${name}`);
  const reply = await call("Page.captureScreenshot", { format: "png" }, 30_000);
  const file = join(outDir, name);
  writeFileSync(file, Buffer.from(reply.result.data, "base64"));
  console.log(`zrzut: ${file}`);
}

// --- Przebieg ----------------------------------------------------------------------------

async function attempt() {
  await startApp();
  await waitForPage(Number(process.env.DEJAVU_SHOTS_PAGE_WAIT_MS ?? 45_000));
  const dataDir = join(dirname(program), "dane-demo");
  for (let i = 0; i < 30 && !existsSync(dataDir); i++) await sleep(200);
  let withoutIcons = 0;
  try {
    withoutIcons = await putIcons(dataDir);
  } catch (problem) {
    console.warn(`ikony: pomijam (${problem.message}) — zrzuty będą bez ikon gry.`);
    withoutIcons = 1;
  }
  await connect();
  await fitWindow();
  await waitFor(`document.querySelector(".app .dqwin, .app, .dqwin .app")`, "pierwszy ekran aplikacji", 30_000);

  // Język: systemowy bywa polski, a zrzuty mają być po angielsku, jak README.
  await run(async () => {
    if (document.documentElement.lang === "en") return;
    document.querySelectorAll(".dqtab")[2].click();
    for (let i = 0; i < 60 && !document.querySelector("input[name=settings-language][value=en]"); i++) {
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
    const english = document.querySelector("input[name=settings-language][value=en]");
    if (!english) throw new Error("Brak przełącznika języka w ustawieniach.");
    english.click();
    for (let i = 0; i < 40 && document.documentElement.lang !== "en"; i++) {
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
    if (document.documentElement.lang !== "en") throw new Error("Język interfejsu nie przełączył się na angielski.");
  });
  await call("Page.reload");
  await sleep(1500);
  await waitFor(`document.querySelector(".app")`, "ekran po odświeżeniu", 20_000);

  // 1. „Game”: karty dziesięciu graczy pełnego meczu, gdy wszystkie postacie są już poznane.
  //    (Uniknięty wybór postaci z początku cyklu też pokazuje karty — bez postaci, po chwili znikają.)
  await run(async () => {
    document.querySelectorAll(".dqtab")[0].click();
    return true;
  });
  await waitFor(
    `(async () => {
      if (!document.querySelector(".app.now")) return false;
      const view = await window.__TAURI_INTERNALS__.invoke("get_now");
      if (!view) return false;
      const players = [view.me, ...view.allies, ...view.enemies];
      return players.length >= 8 && players.every((player) => player.championId !== 0);
    })()`,
    "ekran „Game” z poznanymi postaciami",
  );
  await sleep(2500);
  await shot("game", ".app.now .pcard");

  // 2. „Postgame”: ekran po meczu ze statystykami (K/D/A zamiast myślników).
  await waitFor(
    `document.querySelector(".app.post") && !document.querySelector(".app.post .pcard .val.kda")?.textContent.includes("—")`,
    "ekran „Postgame”",
  );
  await sleep(1200);
  await shot("postgame", ".app.post .pcard");

  // 3. „History”: strona gracza z rozwiniętym meczem (wyposażenie, zaklęcia, runy).
  await waitFor(`document.querySelector(".status")`, "stan spoczynku po meczu");
  const opened = await run(async () => {
    const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    const historyOpen = () => Boolean(document.querySelector(".app.history"));
    // Strona gracza ładuje się po kliknięciu: czekamy na nagłówek tego gracza, bo wiersze
    // poprzedniego zostają w dokumencie, dopóki nowa strona nie przyjdzie.
    const showPlayer = async (player) => {
      const name = player.querySelector(".n")?.textContent;
      player.click();
      for (let i = 0; i < 100 && document.querySelector(".history .dhead .name")?.textContent !== name; i++) {
        if (!historyOpen()) return false;
        await pause(100);
      }
      for (let i = 0; i < 100 && !document.querySelector(".history .match, .history .detail .empty"); i++) {
        if (!historyOpen()) return false;
        await pause(100);
      }
      return historyOpen();
    };
    const expand = async (row) => {
      row.click();
      for (let i = 0; i < 40 && row.isConnected && !row.closest(".match").querySelector(".mx-stats"); i++) {
        await pause(150);
      }
      return Boolean(row.closest(".match")?.querySelector(".mx-stats"));
    };
    // Do zrzutu mecz z kompletnym wyposażeniem, jeśli taki jest; inaczej dowolny.
    const suitable = (row) => {
      const match = row.closest(".match");
      return Boolean(match.querySelector(".mx-stats")) && !match.querySelector(".items .ic.vacant");
    };
    document.querySelectorAll(".dqtab")[1].click();
    for (let i = 0; i < 100 && !document.querySelector(".history .prow"); i++) await pause(200);
    const fallback = [];
    for (const player of Array.from(document.querySelectorAll(".history .prow")).slice(0, 40)) {
      if (!(await showPlayer(player))) return null;
      const rows = Array.from(document.querySelectorAll(".history button.m-row")).filter((row) =>
        /Solo|Blind/.test(row.querySelector(".m-queue")?.textContent ?? ""),
      );
      for (const row of rows) {
        if (!(await expand(row))) continue;
        if (suitable(row)) return { full: true };
        fallback.push({
          name: player.querySelector(".n")?.textContent,
          testId: row.closest(".match").dataset.testid,
        });
        row.click();
        await pause(150);
      }
    }
    if (fallback.length === 0) return null;
    // Meczu z kompletnym wyposażeniem nie było: pierwszy z rozwiniętych, otwarty od nowa
    // (po nazwie gracza i identyfikatorze meczu — stare wiersze już nie istnieją).
    const again = fallback[0];
    const player = Array.from(document.querySelectorAll(".history .prow")).find(
      (node) => node.querySelector(".n")?.textContent === again.name,
    );
    if (!player || !(await showPlayer(player))) return null;
    const row = document.querySelector(`.history .match[data-testid="${again.testId}"] button.m-row`);
    return row && (await expand(row)) ? { full: false } : null;
  });
  if (!opened) throw new Error("W „History” nie znalazł się gracz z meczem Solo/Duo albo Blind Pick do rozwinięcia.");
  if (!opened.full) console.warn("„History”: mecz z kompletnym wyposażeniem nie znaleziony, zrzut z pierwszym rozwiniętym.");
  await sleep(900);
  await shot("history", ".app.history .match.open .mx-stats");

  // 4. „Settings”.
  await run(async () => {
    document.querySelectorAll(".dqtab")[2].click();
    await new Promise((resolve) => setTimeout(resolve, 700));
    return true;
  });
  await shot("settings", ".app.settings");

  // 5. „Arena”: gra w Arenie rozsypana w dwóch kolumnach — wszyscy gracze z poznanymi postaciami
  //    (wybór postaci Areny też pokazuje karty, ale postacie jeszcze nie znane).
  await run(async () => {
    document.querySelectorAll(".dqtab")[0].click();
    return true;
  });
  await waitFor(
    `(async () => {
      if (!document.querySelector(".app.now .cols.arena")) return false;
      const view = await window.__TAURI_INTERNALS__.invoke("get_now");
      if (!view || !view.arena) return false;
      const players = [view.me, ...view.allies, ...view.enemies];
      return players.length >= 8 && players.every((player) => player.championId !== 0);
    })()`,
    "ekran „Arena” z poznanymi postaciami",
    330_000,
  );
  await sleep(2500);
  await shot("arena", ".app.now .cols.arena .pcard");

  // 6. „Lobby”: lobby przed grą w następnym cyklu demo (pod ustawieniami cykl szedł dalej) —
  //    cztery osoby, zanim „klient” zacznie szukać gry. To okno trwa kilka sekund, więc zrzut
  //    robi się zaraz po jego początku.
  await run(async () => {
    document.querySelectorAll(".dqtab")[0].click();
    return true;
  });
  await waitFor(
    `(() => {
      const lobby = document.querySelector(".app.now .lobby");
      return Boolean(lobby) && lobby.dataset.searching !== "true" && lobby.querySelectorAll(".pcard").length >= 4;
    })()`,
    "ekran „Lobby”",
    330_000,
  );
  await sleep(700);
  await shot("lobby", ".app.now .lobby .pcard");
  // Lista zrzutów jest jednym źródłem (release-screens.mjs): brak pliku znaczy, że skrypt
  // rozjechał się z listą i wydanie dostałoby niepełny komplet.
  const missing = SCREENSHOTS.map(({ name }) => screenshotFile(name)).filter(
    (file) => !existsSync(join(outDir, file)),
  );
  if (missing.length > 0) throw new Error(`Brakuje zrzutów: ${missing.join(", ")}`);
  return withoutIcons;
}

// Dwie próby: okno demo raz na jakiś czas nie wstaje od razu.
let failed = null;
let result = null;
for (const number of [1, 2]) {
  console.log(`próba ${number}`);
  try {
    result = await attempt();
    failed = null;
    break;
  } catch (problem) {
    failed = problem;
    console.error(`próba ${number}: ${problem.message}`);
    if (ws) {
      try {
        ws.close();
      } catch {
        /* połączenie już zerwane */
      }
      ws = null;
    }
  } finally {
    await stopApp();
  }
}
if (failed) {
  console.error(`Zrzuty się nie udały: ${failed.message}`);
  process.exit(1);
}
console.log(result === 0 ? "gotowe" : "gotowe (część ikon gry nie została pobrana)");
