// Pierwsze uruchomienie [D14]: jedna decyzja — gdzie trzymać dane. Folder da się później zmienić
// w ustawieniach; historia (20 najnowszych meczów) importuje się w tle po zapisaniu.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "../api";
import { message } from "../lib/errors";

/** Foldery synchronizowane w chmurze: dwa komputery naraz mogą uszkodzić bazę. */
const SYNCED = /onedrive|dropbox|google drive/i;

export function Setup({
  onComplete,
}: {
  /** Zapisuje wybór; `null` zostawia proponowany folder. */
  onComplete: (dataDir: string | null) => Promise<void>;
}) {
  // Proponowany folder (obok programu), dopóki użytkownik nie wybierze innego.
  const { t } = useTranslation();
  const [proposed, setProposed] = useState<string | null>(null);
  const [dir, setDir] = useState<string | null>(null);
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

  const [choosing, setChoosing] = useState(false);
  const choose = async () => {
    if (choosing) return;
    setError(null);
    setChoosing(true);
    try {
      const chosen = await api.chooseDataDir();
      if (chosen) setDir(chosen);
    } catch (problem) {
      setError(message(problem));
    } finally {
      setChoosing(false);
    }
  };

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      // Ten sam folder co dotąd nie potrzebuje przenoszenia.
      await onComplete(dir === proposed ? null : dir);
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

        <section>
          <h2>{t("setup.dataFolder")}</h2>
          <div className="dir">
            <code dir="ltr">{dir ?? "…"}</code>
            <button type="button" className="btn" disabled={busy || choosing} onClick={() => void choose()}>
              {t("setup.chooseFolder")}
            </button>
          </div>
          {dir && SYNCED.test(dir) && (
            <p className="warn" role="alert">
              {t("setup.syncedWarning")}
            </p>
          )}
        </section>

        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}

        <button type="button" className="primary" disabled={busy} onClick={() => void save()}>
          {busy ? t("setup.saving") : t("setup.start")}
        </button>
      </div>
    </div>
  );
}
