// Składa opis strony wydania: co to za program, zrzuty tej wersji, jak uruchomić i co nowego.
// Zrzuty są plikami tego wydania (robi je release-shots.mjs zbudowany program), więc każde
// wydanie zachowuje obraz swojej wersji.
//
// Użycie: node scripts/release-notes.mjs <tag> [--previous <poprzedni-tag>] [--changes <plik>]
//   --changes  tematy commitów od poprzedniego tagu (jedna linia na commit); do opisu trafiają
//              tylko feat: i fix: o rzeczach widocznych w programie — bez poprawek po recenzji,
//              skryptu zrzutów i samych danych demo
//   brak --previous oznacza pierwsze wydanie

import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";
import { SCREENSHOT_ROWS, screenshotFile } from "./release-screens.mjs";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    previous: { type: "string", default: "" },
    changes: { type: "string", default: "" },
    repository: { type: "string", default: "TypowyPiteR/DejaVuQueue" },
  },
});
const [tag] = positionals;
if (!tag || !/^v\d+\.\d+\.\d+$/.test(tag)) {
  console.error("Użycie: node scripts/release-notes.mjs <tag vX.Y.Z> [--previous <tag>] [--changes <plik>]");
  process.exit(2);
}
const version = tag.slice(1);
const { previous, repository } = values;
const github = `https://github.com/${repository}`;

function whatsNew() {
  if (!values.changes) return "This is the first release.";
  const subjects = readFileSync(values.changes, "utf8")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  // Zmiany, których użytkownik wydania nie zobaczy: poprawki po recenzji, skrypt zrzutów, dane demo
  // (także commity z zakresem `feat(demo):`/`fix(demo):`), sam opis wydania.
  const internal = /^(review findings|the (release )?screenshot script|the demo\b|the release notes\b)/i;
  const visible = subjects
    .filter((subject) => /^(feat|fix)(\([^)]*\))?!?:\s/.test(subject))
    .filter((subject) => !/^(feat|fix)\(demo\)!?:/i.test(subject))
    .map((subject) => subject.replace(/^(feat|fix)(\([^)]*\))?!?:\s*/, ""))
    // Scalanie squash dokłada do tematu `(#numer)` — to nie część opisu dla użytkownika.
    .map((subject) => subject.replace(/\s*\(#\d+\)$/, ""))
    .filter((subject) => !internal.test(subject))
    .map((subject) => subject.charAt(0).toUpperCase() + subject.slice(1))
    .filter((subject, index, all) => all.indexOf(subject) === index);
  if (visible.length > 0) return visible.map((subject) => `- ${subject}`).join("\n");
  return previous ? `Nothing changed in the program since \`${previous}\`.` : "This is the first release.";
}

const shot = (name) => `${github}/releases/download/${tag}/${screenshotFile(name)}`;

// Tabela zrzutów: wiersze z release-screens.mjs (trzy kolumny, puste komórki dopełniają wiersz),
// pierwszy wiersz to nazwy ekranów, potem obrazki.
function shotTable() {
  const row = (cells) => `|${cells.map((cell) => (cell ? ` ${cell} |` : " |")).join("")}`;
  const lines = [];
  SCREENSHOT_ROWS.forEach((group, rowIndex) => {
    const padded = [0, 1, 2].map((index) => group[index] ?? null);
    const cells = (format) => padded.map((entry) => (entry ? format(entry) : ""));
    if (rowIndex === 0) {
      lines.push(row(cells(({ title }) => title)));
      lines.push("|:--:|:--:|:--:|");
    } else {
      lines.push(row(cells(({ title }) => `**${title}**`)));
    }
    lines.push(row(cells(({ name, title }) => `![The ${title} screen](${shot(name)})`)));
  });
  return lines.join("\n");
}

process.stdout.write(`**Déjà Queue** shows who you play League of Legends with. While the League client is in a lobby it lists the people in it; when a game starts it lists your teammates and opponents and whether you have met them before — when, in which mode, with what result and K/D/A. After the game you can leave a note on every player, and in **History** you search players and browse the matches you share, with the build, spells, runes and stats of each one. Everything stays on your computer: the app only reads the local League client (read-only) and has no telemetry.

${shotTable()}

*The screenshots show this version with sample data from the demo mode.*

### Download and run

1. Download \`DejaVuQueue_${version}_x64.zip\` below and unpack it anywhere.
2. Run \`dejavu-queue.exe\`. There is no installer.
3. The program is not digitally signed, so Windows warns at the first start (**SmartScreen**): choose **More info → Run anyway**.

The League client has to be running and logged in, and the interface needs WebView2, which Windows 11 has. At the first start the app asks where to keep its data and imports your 20 most recent matches in the background. It checks for updates by itself and installs the next version only after you confirm.

### What's new in ${version}

${whatsNew()}

[README](${github}/blob/${tag}/README.md) · [Contributing](${github}/blob/${tag}/CONTRIBUTING.md) · [Report a vulnerability privately](${github}/security/advisories/new)
`);
