// Panel ustawień [D11] nad bieżącym ekranem — okno z paskiem jak okno aplikacji: uruchamianie,
// dane (folder, kopia zapasowa w pliku ZIP, usuwanie) i aktualizacje.

import { useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import { message } from "../lib/errors";
import { formatRestore } from "../lib/format";
import type { SettingsView } from "../types";
import { IconClose } from "./ui/Icons";
import { Mark } from "./ui/Mark";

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
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [moving, setMoving] = useState(false);
  const [copying, setCopying] = useState(false);
  const [backupNote, setBackupNote] = useState<string | null>(null);
  const [available, setAvailable] = useState<string | null>(updateVersion);
  const [checked, setChecked] = useState(false);
  const [checking, setChecking] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);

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

  const change = async (patch: { autostart?: boolean; checkUpdates?: boolean }) => {
    setError(null);
    try {
      setSettings(await api.setSettings(patch));
    } catch (problem) {
      setError(message(problem));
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

  // Esc zamyka okno niezależnie od tego, gdzie jest fokus; listener ma zawsze bieżące `onClose`.
  const latestClose = useRef(close);
  latestClose.current = close;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") latestClose.current();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  return (
    // Kliknięcie w tło (nie w okno) zamyka ustawienia.
    <div
      className="dqoverlay"
      onClick={(event) => {
        if (event.target === event.currentTarget) close();
      }}
    >
      <div className="settings" role="dialog" aria-modal="true" aria-label="Ustawienia">
        <div className="dqtopbar">
          <div className="dqbrand">
            <Mark className="dqmark" />
            <span>Déjà Queue</span>
          </div>
          <div className="dqright">
            <button type="button" className="dqctl dqclose" aria-label="Zamknij ustawienia" onClick={close}>
              <IconClose />
            </button>
          </div>
        </div>

        <div className="settings-body">
          {error && (
            <p className="error" role="alert">
              {error}
            </p>
          )}

          <section>
            <h3>Uruchamianie</h3>
            <div className="row">
              <span>Uruchamiaj przy starcie systemu</span>
              <span className="switch">
                <input
                  type="checkbox"
                  role="switch"
                  aria-label="Uruchamiaj przy starcie systemu"
                  checked={settings?.autostart ?? false}
                  disabled={!settings}
                  onChange={(event) => void change({ autostart: event.target.checked })}
                />
                <span />
              </span>
            </div>
            <div className="row">
              <span>Automatyczne sprawdzanie aktualizacji</span>
              <span className="switch">
                <input
                  type="checkbox"
                  role="switch"
                  aria-label="Automatyczne sprawdzanie aktualizacji"
                  checked={settings?.checkUpdates ?? false}
                  disabled={!settings}
                  onChange={(event) => void change({ checkUpdates: event.target.checked })}
                />
                <span />
              </span>
            </div>
          </section>

          <section>
            <h3>Dane</h3>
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
              <p className="hint">Folder synchronizowany w chmurze — nie uruchamiaj aplikacji na dwóch komputerach naraz.</p>
            )}
            <div className="actions">
              <button type="button" className="btn" disabled={copying} onClick={() => void exportBackup()}>
                Eksportuj do pliku ZIP
              </button>
              <button type="button" className="btn" disabled={copying} onClick={() => void importBackup()}>
                Importuj z pliku ZIP
              </button>
              <span className="status" aria-live="polite">
                {backupNote}
              </span>
            </div>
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
          </section>

          <section>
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
              <p className="status" aria-live="polite">
                {updateStatus}
              </p>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
