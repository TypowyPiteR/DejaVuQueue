// Zgodność tłumaczeń z kodem: node scripts/i18n-sync.mjs [--write]
// Sprawdza, że pl.json i en.json mają te same klucze, że każdy użyty w kodzie klucz jest zdefiniowany,
// że żaden zdefiniowany nie jest zbędny, że żadna wartość nie czeka na tłumaczenie ("TODO" albo pusto)
// i że poza plikami tłumaczeń nie ma na stałe tekstów z polskimi literami.
// Bez argumentów tylko sprawdza (kod wyjścia 1 przy uwagach); --write dopisuje brakujące klucze
// do obu plików z wartością "TODO" i zachowuje porządek kluczy.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..");

/** Polskie litery — ich obecność w literale interfejsu oznacza tekst poza plikiem tłumaczeń. */
export const POLISH = /[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]/;
const PLURAL_SUFFIX = /_(one|few|many|other)$/;
/** Formy liczby mnogiej, jakie musi mieć każdy klucz z odmianą w danym języku. */
const REQUIRED_FORMS = { pl: ["one", "few", "many", "other"], en: ["one", "other"] };
/** Katalogi bez tekstów interfejsu albo bez polskich liter do zgłoszenia. */
const SKIPPED_DIRS = new Set(["i18n", "test", "node_modules"]);

/** Klucz bez końcówki formy liczby mnogiej: `common.matches_one` → `common.matches`. */
export function baseKey(key) {
  return key.replace(PLURAL_SUFFIX, "");
}

/** Płaska mapa „ścieżka.klucz → wartość” z zagnieżdżonego obiektu tłumaczeń. */
export function flattenKeys(object, prefix = "") {
  const flat = new Map();
  for (const [name, value] of Object.entries(object)) {
    const key = prefix ? `${prefix}.${name}` : name;
    if (value !== null && typeof value === "object") {
      for (const [nested, text] of flattenKeys(value, key)) flat.set(nested, text);
    } else {
      flat.set(key, String(value));
    }
  }
  return flat;
}

/** Kopia obiektu z dopisanymi brakującymi kluczami (na końcu swojej grupy) i podaną wartością. */
export function withMissing(object, keys, value) {
  const copy = JSON.parse(JSON.stringify(object));
  for (const key of keys) {
    const parts = key.split(".");
    let node = parts[0] === "core" ? (copy.core ??= {}) : (copy.ui ??= {});
    if (parts[0] === "core") parts.shift();
    for (const part of parts.slice(0, -1)) {
      if (node[part] === undefined || typeof node[part] !== "object") node[part] = {};
      node = node[part];
    }
    const last = parts.at(-1);
    if (node[last] === undefined) node[last] = value;
  }
  return copy;
}

/**
 * Polskie teksty zapisane na stałe w pliku Rust, poza komentarzami, modułem testów, danymi demo
 * i komunikatami diagnostycznymi (wyjście błędów, asercje) — tak jak w interfejsie, tekst, który
 * może trafić do użytkownika, ma pochodzić z plików tłumaczeń.
 */
export function hardcodedPolishRust(path, text) {
  if (path.replaceAll("\\", "/").endsWith("/demo/mod.rs")) return [];
  // Moduł testów jest ostatnim elementem pliku.
  const tests = text.indexOf("#[cfg(test)]");
  const code = withoutComments(tests === -1 ? text : text.slice(0, tests));
  const found = [];
  let number = 0;
  for (const line of code.split("\n")) {
    number += 1;
    if (/eprintln!|println!|dbg!|panic!|assert|\.expect\(|expect_err\(/.test(line)) continue;
    for (const match of line.matchAll(/"([^"]*)"/g)) {
      if (POLISH.test(match[1])) found.push({ line: number, text: match[1] });
    }
  }
  return found;
}

/** Klucze użyte w źródłach: `t("a.b")` w TypeScripcie, `text("core.a.b")` w Ruście. */
export function usedKeys(sources) {
  const used = new Set();
  for (const { kind, text } of sources) {
    const pattern =
      kind === "rs"
        ? /\b(?:text|text_in|core|core_args|core_invalid|core_invalid_args|core_system_args|core_not_found_args)\(\s*(?:[^,()]+,\s*)?["'`](core\.[\w.]+)["'`]/g
        : /\bt\(\s*["'`]([\w.]+)["'`]/g;
    for (const match of text.matchAll(pattern)) used.add(baseKey(match[1]));
  }
  return used;
}

/** Teksty, które wolno mieć na stałe: nazwa programu i znacznik niepodlegający tłumaczeniu. */
const ALLOWED_LITERALS = new Set(["Déjà Queue", "K/D/A", "Polski", "English"]);
/** Atrybuty, których wartość zawsze widzi użytkownik. */
const TEXT_ATTRIBUTES = ["title", "aria-label", "placeholder", "alt", "label", "data-tip"];

/** Kod bez komentarzy, z zachowanymi numerami linii (komentarze zastąpione spacjami). */
function withoutComments(text) {
  const noBlocks = text.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " "));
  return noBlocks
    .split("\n")
    .map((line) => {
      let quote = null;
      for (let i = 0; i < line.length; i++) {
        const char = line[i];
        if (quote) {
          if (char === "\\") i++;
          else if (char === quote) quote = null;
        } else if (char === '"' || char === "'" || char === "`") {
          quote = char;
        } else if (char === "/" && line[i + 1] === "/") {
          return line.slice(0, i);
        }
      }
      return line;
    })
    .join("\n");
}

const lineOf = (code, index) => code.slice(0, index).split("\n").length;
/** Znaki, których nie ma w tekście między znacznikami JSX (są w kodzie). */
const CODE_CHARS = /[=;{}|"'`()[\]\\]/;

/**
 * Teksty interfejsu zapisane na stałe w pliku, zamiast w plikach tłumaczeń: każdy tekst między
 * znacznikami JSX, wartość atrybutu widocznego dla użytkownika (title, aria-label, placeholder,
 * alt, label, data-tip) i każdy literał z polskimi literami. Tekst bez polskich liter przekazany
 * w inny sposób (np. w obiekcie) nie jest wykrywany — dlatego po migracji każdej grupy plików
 * listę literałów przegląda się ręcznie.
 */
export function hardcodedPolish(path, text) {
  const code = withoutComments(text);
  const found = [];
  const add = (index, value) => {
    const trimmed = value.replace(/\s+/g, " ").trim();
    if (trimmed === "" || ALLOWED_LITERALS.has(trimmed) || !/[A-Za-zĄĆĘŁŃÓŚŹŻąćęłńóśźż]/.test(trimmed)) return;
    found.push({ line: lineOf(code, index), text: trimmed });
  };
  for (const match of code.matchAll(/"([^"\n]*)"|'([^'\n]*)'|`([^`]*)`/g)) {
    const literal = match[1] ?? match[2] ?? match[3];
    if (POLISH.test(literal)) add(match.index, literal);
  }
  for (const name of TEXT_ATTRIBUTES) {
    const pattern = new RegExp(`\\b${name}="([^"\\n]*)"|\\b${name}=\\{("([^"\\n]*)"|'([^'\\n]*)')\\}`, "g");
    for (const match of code.matchAll(pattern)) add(match.index, match[1] ?? match[3] ?? match[4]);
  }
  // Tekst między znacznikami JSX nie zawiera znaków kodu — to odróżnia go od typów ogólnych TypeScriptu.
  for (const match of code.matchAll(/>([^<>{}]*)</g)) {
    // `=>` zamyka strzałkę funkcji, nie znacznik; typ ogólny z listą pól też nie jest tekstem.
    if (code[match.index - 1] === "=" || CODE_CHARS.test(match[1]) || /,\s*\w+\s*:/.test(match[1])) continue;
    add(match.index, match[1]);
  }
  const seen = new Set();
  return found
    .filter((hit) => {
      const id = `${hit.line}:${hit.text}`;
      if (seen.has(id)) return false;
      seen.add(id);
      return true;
    })
    .sort((a, b) => a.line - b.line);
}

function walk(dir, extensions, out) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!SKIPPED_DIRS.has(entry.name)) walk(path, extensions, out);
    } else if (extensions.some((extension) => entry.name.endsWith(extension))) {
      out.push(path);
    }
  }
  return out;
}

/** Źródła do przeanalizowania: interfejs (`ts`) i rdzeń (`rs`), ze ścieżkami względem korzenia. */
export function listSources(root = ROOT) {
  const sources = [];
  for (const path of walk(join(root, "src"), [".ts", ".tsx"], [])) {
    if (/\.test\.tsx?$/.test(path)) continue;
    sources.push({ kind: "ts", path: relative(root, path).replaceAll("\\", "/"), text: readFileSync(path, "utf8") });
  }
  for (const path of walk(join(root, "src-tauri/src"), [".rs"], [])) {
    sources.push({ kind: "rs", path: relative(root, path).replaceAll("\\", "/"), text: readFileSync(path, "utf8") });
  }
  return sources;
}

/** Raport zgodności; puste tablice oznaczają, że wszystko się zgadza. */
export function analyse({ pl, en, sources, pending }) {
  // Część `ui` zasila interfejs bez przedrostka; klucze rdzenia w kodzie mają przedrostek `core.`.
  const section = (file, name, prefix = "") =>
    file[name] && typeof file[name] === "object" ? flattenKeys(file[name], prefix) : new Map();
  const flat = {
    pl: new Map([...section(pl, "ui"), ...section(pl, "core", "core")]),
    en: new Map([...section(en, "ui"), ...section(en, "core", "core")]),
  };
  const defined = { pl: new Set([...flat.pl.keys()].map(baseKey)), en: new Set([...flat.en.keys()].map(baseKey)) };
  const used = usedKeys(sources);
  // Klucz może trafić do `t()` przez literał (np. tabela `CAPTION` w ekranie stanu) — literał
  // równy zdefiniowanemu kluczowi w kodzie interfejsu też liczy się jako użycie.
  for (const key of defined.pl) {
    const quoted = sources.some(
      ({ text }) => text.includes(`"${key}"`) || text.includes(`'${key}'`),
    );
    if (quoted) used.add(key);
  }
  const every = new Set([...used, ...defined.pl, ...defined.en]);
  const missing = [...every].filter((key) => !defined.pl.has(key) || !defined.en.has(key)).sort();
  const unused = [...defined.pl].filter((key) => !used.has(key)).sort();
  const todo = [...flat.pl, ...flat.en]
    .filter(([, value]) => value.trim() === "" || value.trim() === "TODO")
    .map(([key]) => key)
    .sort();
  const forms = (language, key) =>
    new Set([...flat[language].keys()].filter((other) => other !== key && baseKey(other) === key).map((other) => other.match(PLURAL_SUFFIX)[1]));
  const pluralGaps = [...defined.pl]
    .filter((key) => {
      if (forms("pl", key).size === 0 && forms("en", key).size === 0) return false;
      return REQUIRED_FORMS.pl.some((form) => !forms("pl", key).has(form)) || REQUIRED_FORMS.en.some((form) => !forms("en", key).has(form));
    })
    .sort();
  const hardcoded = [
    ...sources
      .filter(({ kind, path }) => kind === "ts" && !pending.has(path))
      .flatMap(({ path, text }) => hardcodedPolish(path, text).map((hit) => ({ file: path, ...hit }))),
    ...sources
      .filter(({ kind }) => kind === "rs")
      .flatMap(({ path, text }) => hardcodedPolishRust(path, text).map((hit) => ({ file: path, ...hit }))),
  ];
  return { missing, unused, todo, pluralGaps, hardcoded };
}

function printReport(report) {
  const rows = [
    ["brakujące klucze", report.missing],
    ["zbędne klucze", report.unused],
    ["bez tłumaczenia", report.todo],
    ["brakujące formy liczby mnogiej", report.pluralGaps],
    ["polskie teksty poza plikami tłumaczeń", report.hardcoded.map(({ file, line, text }) => `${file}:${line}  ${text}`)],
  ];
  let problems = 0;
  for (const [title, items] of rows) {
    if (items.length === 0) continue;
    problems += items.length;
    console.log(`${title} (${items.length}):`);
    for (const item of items) console.log(`  ${item}`);
  }
  return problems;
}

const isMain = process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (isMain) {
  const paths = { pl: join(ROOT, "src/i18n/pl.json"), en: join(ROOT, "src/i18n/en.json") };
  const load = () => ({ pl: JSON.parse(readFileSync(paths.pl, "utf8")), en: JSON.parse(readFileSync(paths.en, "utf8")) });
  let files = load();
  let report = analyse({ ...files, sources: listSources(), pending: new Set() });
  if (process.argv.includes("--write") && report.missing.length > 0) {
    files = { pl: withMissing(files.pl, report.missing, "TODO"), en: withMissing(files.en, report.missing, "TODO") };
    writeFileSync(paths.pl, `${JSON.stringify(files.pl, null, 2)}\n`);
    writeFileSync(paths.en, `${JSON.stringify(files.en, null, 2)}\n`);
    console.log(`dopisano ${report.missing.length} kluczy z wartością "TODO" do obu plików`);
    report = analyse({ ...files, sources: listSources(), pending: new Set() });
  }
  const problems = printReport(report);
  if (problems === 0) console.log("tłumaczenia zgodne z kodem");
  process.exit(problems === 0 ? 0 : 1);
}
