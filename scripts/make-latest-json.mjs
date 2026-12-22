// Składa manifest aktualizatora `latest.json` z podpisanej paczki wydania.
// Użycie: node scripts/make-latest-json.mjs <wersja> <paczka.zip.sig> <adres-paczki> [plik-wyjściowy]

import { readFileSync, writeFileSync } from "node:fs";

const [version, signaturePath, url, output = "latest.json"] = process.argv.slice(2);
if (!version || !signaturePath || !url) {
  console.error("Użycie: node scripts/make-latest-json.mjs <wersja> <paczka.zip.sig> <adres-paczki> [plik-wyjściowy]");
  process.exit(2);
}
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  console.error(`Wersja ma mieć postać x.y.z, a jest „${version}”.`);
  process.exit(2);
}

const signature = readFileSync(signaturePath, "utf8").trim();
if (!signature) {
  console.error(`Plik podpisu ${signaturePath} jest pusty.`);
  process.exit(1);
}

// Format zgodny z manifestem aktualizatora Tauri.
const manifest = {
  version,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": { url, signature },
  },
};
writeFileSync(output, `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`Zapisano ${output}: wersja ${version}, paczka ${url}`);
