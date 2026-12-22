// Pierwsze uruchomienie [D14]: dwie decyzje — gdzie trzymać dane i ile meczów pobrać z historii.
// Obie da się później zmienić w ustawieniach.

import { useEffect, useState } from "react";
import { api } from "../api";
import { message } from "../lib/errors";
import type { ImportCount } from "../types";

const COUNTS: Array<{ value: ImportCount; label: string }> = [
  { value: 0, label: "0" },
  { value: 50, label: "50" },
  { value: 100, label: "100" },
  { value: 200, label: "200" },
  { value: null, label: "Wszystkie" },
];

/** Foldery synchronizowane w chmurze: dwa komputery naraz mogą uszkodzić bazę. */
const SYNCED = /onedrive|dropbox|google drive/i;

export function Setup({
  onComplete,
}: {
  /** Zapisuje wybór; drugi argument to `null` dla wszystkich meczów. */
  onComplete: (dataDir: string | null, importCount: ImportCount) => Promise<void>;
}) {
  // Proponowany folder (obok programu), dopóki użytkownik nie wybierze innego.
  const [proposed, setProposed] = useState<string | null>(null);
  const [dir, setDir] = useState<string | null>(null);
  const [count, setCount] = useState<ImportCount>(50);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .getSettings()
      .then((settings) => {
        if (!alive) return;
        setProposed(settings.dataDir);
        setDir(settings.dataDir);
      })
      .catch((problem: unknown) => {
        if (alive) setError(message(problem));
      });
    return () => {
      alive = false;
    };
  }, []);

  const choose = async () => {
    const chosen = await api.chooseDataDir();
    if (chosen) setDir(chosen);
  };

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      // Ten sam folder co dotąd nie potrzebuje przenoszenia.
      await onComplete(dir === proposed ? null : dir, count);
    } catch (problem) {
      setError(message(problem));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="app setup">
      <div className="setupcard">
        <h1>Déjà Queue</h1>
        <p className="lead">
          Zanim zaczniemy, dwie decyzje. Obie da się później zmienić w ustawieniach (zębatka w pasku okna).
        </p>

        <section>
          <h2>Gdzie trzymać dane?</h2>
          <div className="dir">
            <code dir="ltr">{dir ?? "…"}</code>
            <button type="button" className="btn" onClick={() => void choose()}>
              Wybierz inny folder
            </button>
          </div>
          {dir && SYNCED.test(dir) && (
            <p className="warn" role="alert">
              Ten folder jest synchronizowany w chmurze. Nie uruchamiaj Déjà Queue na dwóch komputerach
              naraz — baza z notatkami może się uszkodzić.
            </p>
          )}
        </section>

        <section>
          <h2>Ile meczów pobrać z historii?</h2>
          <div className="counts" role="radiogroup" aria-label="Liczba meczów do pobrania">
            {COUNTS.map((option) => (
              <label key={option.label} className="opt">
                <input
                  type="radio"
                  name="import-count"
                  value={option.label}
                  checked={count === option.value}
                  onChange={() => setCount(option.value)}
                />
                <span>{option.label}</span>
              </label>
            ))}
          </div>
          <p className="hint">
            Klient League udostępnia naraz tylko ostatnio załadowane mecze; reszta doimportuje się przy
            kolejnych uruchomieniach. Import działa w tle i nie obciąża klienta.
          </p>
        </section>

        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}

        <button type="button" className="primary" disabled={busy} onClick={() => void save()}>
          {busy ? "Zapisywanie…" : "Zapisz i zacznij"}
        </button>
      </div>
    </div>
  );
}
