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
  // Zmiany, których użytkownik wydania nie zobaczy: poprawki po recenzji, skrypt zrzutów, dane demo,
  // sam opis wydania.
  const internal = /^(review findings|the (release )?screenshot script|the demo'?s\b|the release notes\b)/i;
  const visible = subjects
    .filter((subject) => /^(feat|fix)(\([^)]*\))?!?:\s/.test(subject))
    .map((subject) => subject.replace(/^(feat|fix)(\([^)]*\))?!?:\s*/, ""))
    .filter((subject) => !internal.test(subject))
    .map((subject) => subject.charAt(0).toUpperCase() + subject.slice(1))
    .filter((subject, index, all) => all.indexOf(subject) === index);
  if (visible.length > 0) return visible.map((subject) => `- ${subject}`).join("\n");
  return previous ? `Nothing changed in the program since \`${previous}\`.` : "This is the first release.";
}

const shot = (name) => `${github}/releases/download/${tag}/screenshot-${name}.png`;

process.stdout.write(`**Déjà Queue** shows who you play League of Legends with. While the League client is in a lobby it lists the people in it; when a game starts it lists your teammates and opponents and whether you have met them before — when, in which mode, with what result and K/D/A. After the game you can leave a note on every player, and in **History** you search players and browse the matches you share, with the build, spells, runes and stats of each one. Everything stays on your computer: the app only reads the local League client (read-only) and has no telemetry.

| Lobby | Game | Arena |
|:--:|:--:|:--:|
| ![The Lobby screen](${shot("lobby")}) | ![The Game screen](${shot("game")}) | ![The Arena screen](${shot("arena")}) |
| **Postgame** | **History** | |
| ![The Postgame screen](${shot("postgame")}) | ![The History screen](${shot("history")}) | |
| **Settings** | | |
| ![The Settings screen](${shot("settings")}) | | |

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
