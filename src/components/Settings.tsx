// Panel ustawień [D11] nad bieżącym ekranem: uruchamianie, historia, folder danych,
// usuwanie danych. Token GitHuba i kopie ZIP dochodzą w kolejnych zadaniach.

import { useEffect, useState } from "react";
import { api } from "../api";
import { message } from "../lib/errors";
import { formatImportReport } from "../lib/format";
import type { ImportCount, ImportProgress, ImportReport, SettingsView } from "../types";
import { IconClose } from "./ui/Icons";

const IMPORT_COUNTS: Array<{ value: ImportCount; label: string }> = [
  { value: 50, label: "50" },
  { value: 100, label: "100" },
  { value: 200, label: "200" },
  { value: null, label: "Wszystkie" },
];

/** Foldery synchronizowane w chmurze: dwa komputery naraz mogą uszkodzić bazę. */
const SYNCED = /onedrive|dropbox|google drive/i;

export function Settings({ onClose }: { onClose: () => void }) {
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [count, setCount] = useState<ImportCount>(50);
  const [progress, setProgress] = useState<ImportProgress | null>(null);
  const [report, setReport] = useState<ImportReport | null>(null);
  const [importing, setImporting] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [moving, setMoving] = useState(false);

  useEffect(() => {
    api.getSettings().then(setSettings, (problem: unknown) => setError(message(problem)));
  }, []);

  // Import w tle (także ten z pierwszego uruchomienia) zgłasza postęp zdarzeniem.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    api.onImportProgress((step) => {
      setProgress(step);
      setImporting(true);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const change = async (patch: { autostart?: boolean; checkUpdates?: boolean }) => {
    setError(null);
    try {
      setSettings(await api.setSettings(patch));
    } catch (problem) {
      setError(message(problem));
    }
  };

  const runImport = async () => {
    setError(null);
    setReport(null);
    setProgress(null);
    setImporting(true);
    try {
      const result = await api.runImport(count);
      setReport(result);
    } catch (problem) {
      setError(message(problem));
    } finally {
      setImporting(false);
      setProgress(null);
    }
  };

  const changeFolder = async () => {
    setError(null);
    const chosen = await api.chooseDataDir();
    if (!chosen) return;
    setMoving(true);
    try {
      setSettings(await api.moveDataDir(chosen));
    } catch (problem) {
      setError(message(problem));
    } finally {
      setMoving(false);
    }
  };

  const close = () => {
    setConfirmDelete(false);
    onClose();
  };

  return (
    <div className="dqoverlay">
      <div className="settings" role="dialog" aria-label="Ustawienia">
        <header>
          <h2>Ustawienia</h2>
          <button type="button" className="btn icon" aria-label="Zamknij ustawienia" onClick={close}>
            <IconClose />
          </button>
        </header>

        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}

        <h3>Uruchamianie</h3>
        <div className="row">
          <span>Uruchamiaj z Windows</span>
          <span className="switch">
            <input
              type="checkbox"
              role="switch"
              aria-label="Uruchamiaj z Windows"
              checked={settings?.autostart ?? false}
              disabled={!settings}
              onChange={(event) => void change({ autostart: event.target.checked })}
            />
            <span />
          </span>
        </div>
        <div className="row">
          <span>Sprawdzaj aktualizacje</span>
          <span className="switch">
            <input
              type="checkbox"
              role="switch"
              aria-label="Sprawdzaj aktualizacje"
              checked={settings?.checkUpdates ?? false}
              disabled={!settings}
              onChange={(event) => void change({ checkUpdates: event.target.checked })}
            />
            <span />
          </span>
        </div>

        <h3>Historia</h3>
        <div className="counts" role="radiogroup" aria-label="Ile meczów pobrać">
          {IMPORT_COUNTS.map((option) => (
            <label key={option.label} className="opt">
              <input
                type="radio"
                name="settings-import-count"
                value={option.label}
                checked={count === option.value}
                onChange={() => setCount(option.value)}
              />
              <span>{option.label}</span>
            </label>
          ))}
        </div>
        <div className="actions">
          <button type="button" className="btn" disabled={importing} onClick={() => void runImport()}>
            {importing ? "Pobieranie…" : "Importuj historię"}
          </button>
          <span className="status" aria-live="polite">
            {progress && `Pobrano ${progress.done} z ${progress.total}`}
            {report && formatImportReport(report)}
          </span>
        </div>

        <h3>Folder danych</h3>
        <div className="dir">
          <code dir="ltr">{settings?.dataDir ?? "…"}</code>
        </div>
        <div className="actions">
          <button type="button" className="btn" disabled={!settings || moving} onClick={() => void changeFolder()}>
            {moving ? "Przenoszenie…" : "Zmień…"}
          </button>
          <button type="button" className="btn" disabled={!settings} onClick={() => void api.openDataDir()}>
            Otwórz folder
          </button>
        </div>
        {settings && SYNCED.test(settings.dataDir) && (
          <p className="hint">
            Ten folder jest synchronizowany w chmurze — nie uruchamiaj Déjà Queue na dwóch komputerach naraz.
          </p>
        )}

        <h3>Dane</h3>
        {confirmDelete ? (
          <div className="actions">
            <span>Usunąć wszystkie mecze, graczy i notatki?</span>
            <button
              type="button"
              className="btn danger confirm"
              onClick={() => {
                void api.deleteAllData().then(close, (problem: unknown) => setError(message(problem)));
              }}
            >
              Tak, usuń wszystko
            </button>
            <button type="button" className="btn" onClick={() => setConfirmDelete(false)}>
              Anuluj
            </button>
          </div>
        ) : (
          <div className="actions">
            <button type="button" className="btn danger" onClick={() => setConfirmDelete(true)}>
              Usuń wszystkie dane
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
