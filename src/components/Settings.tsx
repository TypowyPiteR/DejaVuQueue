// Panel ustawień [D11] nad bieżącym ekranem: uruchamianie, historia, folder danych,
// kopia zapasowa w pliku ZIP, aktualizacje z tokenem GitHuba, usuwanie danych.

import { useEffect, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import { message } from "../lib/errors";
import { formatImportReport, formatRestore } from "../lib/format";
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

export function Settings({
  onClose,
  updateVersion = null,
  onUpdateAvailable,
}: {
  onClose: () => void;
  /** Wersja znaleziona przez sprawdzanie w tle, jeśli jest nowsza. */
  updateVersion?: string | null;
  /** Zgłasza wynik sprawdzenia, żeby pasek okna mógł oznaczyć zębatkę. */
  onUpdateAvailable?: (version: string | null) => void;
}) {
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [count, setCount] = useState<ImportCount>(50);
  const [progress, setProgress] = useState<ImportProgress | null>(null);
  const [report, setReport] = useState<ImportReport | null>(null);
  const [importing, setImporting] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [moving, setMoving] = useState(false);
  const [copying, setCopying] = useState(false);
  const [backupNote, setBackupNote] = useState<string | null>(null);
  const [available, setAvailable] = useState<string | null>(updateVersion);
  const [checked, setChecked] = useState(false);
  const [checking, setChecking] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [token, setToken] = useState("");

  // Aktualizacje [D7]: sprawdzenie na żądanie; instalacja idzie w tle w rdzeniu i kończy się
  // restartem aplikacji — stąd postęp i błędy przychodzą zdarzeniami.
  const check = async () => {
    setError(null);
    setChecked(false);
    setChecking(true);
    try {
      const version = await api.checkUpdate();
      setAvailable(version);
      onUpdateAvailable?.(version);
      setChecked(true);
    } catch (problem) {
      setError(message(problem));
    } finally {
      setChecking(false);
    }
  };

  const install = async () => {
    setError(null);
    setUpdating(true);
    setUpdateStatus("Łączenie z serwerem aktualizacji…");
    try {
      await api.installUpdate();
      setUpdateStatus("Pobieranie… 0%");
    } catch (problem) {
      setError(message(problem));
      setUpdating(false);
    }
  };

  const saveToken = async () => {
    setError(null);
    try {
      setSettings(await api.setGithubToken(token.trim()));
      setToken("");
    } catch (problem) {
      setError(message(problem));
    }
  };

  const removeToken = async () => {
    setError(null);
    try {
      setSettings(await api.clearGithubToken());
    } catch (problem) {
      setError(message(problem));
    }
  };

  // Kopia zapasowa: eksport zapisuje plik wybrany w oknie, import wczytuje go i zastępuje
  // bieżącą bazę (poprzednia zostaje obok jako `backup-….sqlite`).
  const exportBackup = async () => {
    setError(null);
    setBackupNote(null);
    setCopying(true);
    try {
      const path = await api.exportZip();
      if (path !== null) setBackupNote(`Kopię zapisano w: ${path}`);
    } catch (problem) {
      setError(message(problem));
    } finally {
      setCopying(false);
    }
  };

  const importBackup = async () => {
    setError(null);
    setBackupNote(null);
    setCopying(true);
    try {
      const restored = await api.importZip();
      if (restored !== null) {
        setBackupNote(formatRestore(restored));
        // Baza jest teraz inna: ustawienia pochodzą z kopii.
        setSettings(await api.getSettings());
      }
    } catch (problem) {
      setError(message(problem));
    } finally {
      setCopying(false);
    }
  };

  useEffect(() => {
    api.getSettings().then(setSettings, (problem: unknown) => setError(message(problem)));
  }, []);

  // Postęp aktualizacji: sprawdzanie, pobieranie z procentem, instalacja, ewentualny błąd.
  useEffect(() => {
    let disposed = false;
    const unlisteners: UnlistenFn[] = [];
    const keep = (unlisten: UnlistenFn) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    };
    api.onUpdateProgress((step) => {
      if (step.stage === "downloading") {
        setUpdating(true);
        setUpdateStatus(`Pobieranie… ${step.detail ?? 0}%`);
      } else if (step.stage === "installing") {
        setUpdating(true);
        setUpdateStatus("Instalowanie — aplikacja uruchomi się ponownie…");
      } else {
        setChecking(step.stage === "checking");
      }
    }).then(keep);
    api.onUpdateFailed((text) => {
      setError(text);
      setUpdating(false);
      setChecking(false);
      setUpdateStatus(null);
    }).then(keep);
    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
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

        <h3>Kopia zapasowa</h3>
        <div className="actions">
          <button type="button" className="btn" disabled={copying} onClick={() => void exportBackup()}>
            Eksportuj dane do pliku ZIP
          </button>
          <button type="button" className="btn" disabled={copying} onClick={() => void importBackup()}>
            Importuj dane z pliku ZIP
          </button>
          <span className="status" aria-live="polite">
            {backupNote}
          </span>
        </div>
        <p className="hint">
          Jednym plikiem: mecze, graczy, notatki i ustawienia. Po imporcie poprzednia baza zostaje
          w folderze danych jako „backup-….sqlite”.
        </p>

        <h3>Aktualizacje</h3>
        <div className="row">
          <span>Wersja {settings?.version ?? "…"}</span>
          {available ? (
            <>
              <span className="status">Dostępna wersja {available}</span>
              <button type="button" className="btn" disabled={updating} onClick={() => void install()}>
                Pobierz i zainstaluj
              </button>
            </>
          ) : (
            <>
              {checked && <span className="status">Masz najnowszą wersję</span>}
              <button type="button" className="btn" disabled={checking} onClick={() => void check()}>
                {checking ? "Sprawdzanie…" : "Sprawdź teraz"}
              </button>
            </>
          )}
        </div>
        {updateStatus && (
          <p className="hint" aria-live="polite">
            {updateStatus}
          </p>
        )}
        <div className="row">
          <label htmlFor="github-token">Token GitHuba</label>
          {settings?.githubTokenSet ? (
            <button type="button" className="btn" onClick={() => void removeToken()}>
              Usuń token
            </button>
          ) : (
            <>
              <input
                id="github-token"
                className="token"
                type="password"
                autoComplete="off"
                value={token}
                onChange={(event) => setToken(event.target.value)}
              />
              <button
                type="button"
                className="btn"
                disabled={token.trim() === ""}
                onClick={() => void saveToken()}
              >
                Zapisz token
              </button>
            </>
          )}
        </div>
        <p className="hint">
          Sprawdzanie przy starcie i co 6 godzin. Token z uprawnieniem tylko do odczytu zawartości
          jest potrzebny, bo repozytorium jest prywatne; aplikacja trzyma go w Menedżerze poświadczeń
          Windows.
        </p>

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
