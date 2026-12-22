// Serwuje katalog z plikami wydania (latest.json i paczka) na własnym komputerze —
// do sprawdzenia aktualizacji wersji przenośnej przed publikacją.
// Użycie: node scripts/serve-manifest.mjs [katalog] [port]

import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, resolve } from "node:path";

const directory = resolve(process.argv[2] ?? ".");
const port = Number(process.argv[3] ?? 8787);

const TYPES = {
  ".json": "application/json",
  ".zip": "application/zip",
  ".sig": "text/plain",
};

createServer(async (request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://localhost").pathname.slice(1)) || "latest.json";
  // Tylko pliki leżące bezpośrednio w podanym katalogu.
  if (name.includes("/") || name.includes("\\") || name.includes("..")) {
    response.writeHead(403).end();
    return;
  }
  try {
    const body = await readFile(resolve(directory, name));
    response.writeHead(200, {
      "Content-Type": TYPES[extname(name)] ?? "application/octet-stream",
      "Content-Length": body.length,
    });
    response.end(body);
    console.log(`${new Date().toLocaleTimeString("pl-PL")}  ${request.method} ${name}  ${body.length} B`);
  } catch {
    response.writeHead(404).end();
    console.log(`${new Date().toLocaleTimeString("pl-PL")}  ${request.method} ${name}  404`);
  }
}).listen(port, "127.0.0.1", () => {
  console.log(`Serwer wydania: http://127.0.0.1:${port}/latest.json  (katalog: ${directory})`);
});
