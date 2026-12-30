// Jedno źródło listy zrzutów wydania: nazwy, tytuły i układ trójek w tabeli opisu wydania.
// Korzystają z niego scripts/release-notes.mjs (tabela na stronie wydania) i
// scripts/release-shots.mjs (nazwy plików i sprawdzenie, że wszystkie powstały). Workflow
// .github/workflows/release.yml nie importuje modułów Node, więc powtarza te same nazwy plików —
// uruchomiony bez argumentów ten skrypt sprawdza, że lista w release.yml zgadza się z tą stałą
// (robi to `npm run check`).

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const SCREENSHOT_ROWS = [
  [
    { name: "lobby", title: "Lobby" },
    { name: "game", title: "Game" },
    { name: "arena", title: "Arena" },
  ],
  [
    { name: "postgame", title: "Postgame" },
    { name: "history", title: "History" },
  ],
  [{ name: "settings", title: "Settings" }],
];

/** Wszystkie zrzuty wydania w kolejności tabeli. */
export const SCREENSHOTS = SCREENSHOT_ROWS.flat();

/** Nazwa pliku zrzutu nadawana na stronie wydania. */
export function screenshotFile(name) {
  return `screenshot-${name}.png`;
}

const isMain = process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (isMain) {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const workflowPath = resolve(root, ".github/workflows/release.yml");
  const workflow = readFileSync(workflowPath, "utf8");
  const expected = SCREENSHOTS.map(({ name }) => `shots/${screenshotFile(name)}`);
  const listed = [...workflow.matchAll(/shots\/screenshot-[a-z0-9-]+\.png/g)].map((match) => match[0]);
  const missing = expected.filter((file) => !listed.includes(file));
  const extra = [...new Set(listed)].filter((file) => !expected.includes(file));
  if (missing.length > 0 || extra.length > 0) {
    if (missing.length > 0) console.error(`release.yml nie ma zrzutów: ${missing.join(", ")}`);
    if (extra.length > 0) console.error(`release.yml ma zrzuty spoza listy: ${extra.join(", ")}`);
    process.exit(1);
  }
  console.log(`zrzuty wydania zgodne z release.yml: ${expected.length}`);
}
