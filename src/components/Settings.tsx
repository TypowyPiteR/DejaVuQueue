// Ustawienia [D11] — zakładka obok „Gra” i „Historia”: cały ekran; uruchamianie, dane (folder,
// kopia zapasowa w pliku ZIP, usuwanie) i aktualizacje.

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { api } from "../api";
import i18n, { applyLanguage, type Lang } from "../i18n";
import { message } from "../lib/errors";
import { formatRestore } from "../lib/format";
import type { SettingsView, UpdateProgress, WindowSizeKey } from "../types";
import { SYNCED_FOLDER } from "./cloudFolder";

/** Języki interfejsu; nazwy w własnym języku, bo ich nie tłumaczymy. */
const LANGUAGE_NAMES: Record<Lang, string> = { pl: "Polski", en: "English" };

/** Nazwa rozmiaru okna jak w ustawieniach: `1344x840` → „1344 × 840 (Full HD)”. */
function windowSizeLabel(t: TFunction, key: WindowSizeKey) {
  switch (key) {
    case "1344x840":
      return t("settings.windowSizeFhd");
    case "1792x1120":
      return t("settings.windowSizeWqhd");
    case "2688x1680":
      return t("settings.windowSizeUhd");
    default:
      return key;
  }
}

export function Settings({
  onClose,
  updateVersion = null,
  onUpdateAvailable,
  updateProgress = null,
  updateFailed = null,
  onUpdateFailureSeen,
}: {
  /** Powrót do zakładki „Gra” (Esc, usunięcie danych). */
  onClose: () => void;
  /** Wersja znaleziona przez sprawdzanie w tle, jeśli jest nowsza. */
  updateVersion?: string | null;
  /** Zgłasza wynik sprawdzenia, żeby pasek okna mógł oznaczyć zębatkę. */
  onUpdateAvailable?: (version: string | null) => void;
  /** Ostatni postęp aktualizacji z App (nasłuch trwa także po wyjściu z ustawień). */
  updateProgress?: UpdateProgress | null;
  /** Ostatni błąd aktualizacji z App — pokazany przy otwarciu ustawień. */
  updateFailed?: string | null;
  /** Błąd pokazany: App może go wyczyścić. */
  onUpdateFailureSeen?: () => void;
}) {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [moving, setMoving] = useState(false);
  const [copying, setCopying] = useState(false);
  const [backupNote, setBackupNote] = useState<string | null>(null);
  const [available, setAvailable] = useState<string | null>(updateVersion);
  // Sprawdzenie w tle może skończyć się, gdy ustawienia są już otwarte.
  useEffect(() => {
    setAvailable(updateVersion ?? null);
  }, [updateVersion]);
  const [checked, setChecked] = useState(false);
  const [checking, setChecking] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);

  // Aktualizacje [D7]: sprawdzenie na żądanie; instalacja idzie w tle w rdzeniu i kończy się
  // restartem aplikacji — stąd postęp i błędy przychodzą zdarzeniami.
  const check = async () => {
    setError(null);
    onUpdateFailureSeen?.();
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
    onUpdateFailureSeen?.();
    setUpdating(true);
    setUpdateStatus(i18n.t("settings.connecting"));
    try {
      await api.installUpdate();
      setUpdateStatus(i18n.t("settings.downloading", { percent: 0 }));
    } catch (problem) {
      setError(message(problem));
      setUpdating(false);
      setUpdateStatus(null);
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
      if (path !== null) setBackupNote(i18n.t("settings.backupSaved", { path }));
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
        // Baza jest teraz inna: ustawienia pochodzą z kopii — także język.
        const saved = await api.getSettings();
        setSettings(saved);
        if (saved.language !== i18n.language) await applyLanguage(saved.language);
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

  // Postęp aktualizacji przychodzi z App (nasłuch trwa także po wyjściu z ustawień).
  useEffect(() => {
    if (!updateProgress) return;
    if (updateProgress.stage === "downloading") {
      setUpdating(true);
      setUpdateStatus(i18n.t("settings.downloading", { percent: updateProgress.detail ?? 0 }));
    } else if (updateProgress.stage === "installing") {
      setUpdating(true);
      setUpdateStatus(i18n.t("settings.installing"));
    } else {
      setChecking(updateProgress.stage === "checking");
    }
  }, [updateProgress]);

  // Błąd aktualizacji (także ten, który przyszedł przed otwarciem ustawień).
  useEffect(() => {
    if (!updateFailed) return;
    setError(updateFailed);
    setUpdating(false);
    setChecking(false);
    setUpdateStatus(null);
    // Znaleziona wersja zostaje: rdzeń oddał ją do ponowienia, więc „Pobierz i zainstaluj”
    // działa od razu [recenzja przedwydaniowa].
    onUpdateFailureSeen?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [updateFailed]);

  const change = async (patch: {
    autostart?: boolean;
    checkUpdates?: boolean;
    language?: Lang;
    wakeOnGame?: boolean;
    soundOnKnownPlayer?: boolean;
    windowSize?: WindowSizeKey;
  }) => {
    setError(null);
    try {
      const saved = await api.setSettings(patch);
      setSettings(saved);
      // Zmiana języka działa od razu w interfejsie; rdzeń zmienił już zasobnik i okna dialogowe.
      if (patch.language !== undefined) await applyLanguage(saved.language);
    } catch (problem) {
      setError(message(problem));
    }
  };

  const changeFolder = async () => {
    setError(null);
    let chosen: string | null;
    try {
      chosen = await api.chooseDataDir();
    } catch (problem) {
      setError(message(problem));
      return;
    }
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

  const openFolder = async () => {
    setError(null);
    try {
      await api.openDataDir();
    } catch (problem) {
      setError(message(problem));
    }
  };

  const close = () => {
    setConfirmDelete(false);
    onClose();
  };

  // Esc zamyka ustawienia (wraca do zakładki pod nimi: „Gra” — Historia jest zamykana
  // przy otwieraniu Ustawień) niezależnie od tego, gdzie jest fokus.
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
    <div className="app settings" role="region" aria-label={t("topbar.settings")}>
      <div className="settings-body">
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}

        <section>
          <h3>{t("settings.group.startup")}</h3>
          <div className="row">
            <span>{t("settings.autostart")}</span>
            <span className="switch">
              <input
                type="checkbox"
                role="switch"
                aria-label={t("settings.autostart")}
                checked={settings?.autostart ?? false}
                disabled={!settings}
                onChange={(event) => void change({ autostart: event.target.checked })}
              />
              <span />
            </span>
          </div>
          <div className="row">
            <span>{t("settings.checkUpdates")}</span>
            <span className="switch">
              <input
                type="checkbox"
                role="switch"
                aria-label={t("settings.checkUpdates")}
                checked={settings?.checkUpdates ?? false}
                disabled={!settings}
                onChange={(event) => void change({ checkUpdates: event.target.checked })}
              />
              <span />
            </span>
          </div>
          <div className="row">
            <span>{t("settings.wakeOnGame")}</span>
            <span className="switch">
              <input
                type="checkbox"
                role="switch"
                aria-label={t("settings.wakeOnGame")}
                checked={settings?.wakeOnGame ?? false}
                disabled={!settings}
                onChange={(event) => void change({ wakeOnGame: event.target.checked })}
              />
              <span />
            </span>
          </div>
        </section>

        <section>
          <h3>{t("settings.group.language")}</h3>
          <div className="counts" role="radiogroup" aria-label={t("settings.group.language")}>
            {(Object.keys(LANGUAGE_NAMES) as Lang[]).map((option) => (
              <label key={option} className="opt">
                <input
                  type="radio"
                  name="settings-language"
                  value={option}
                  checked={settings?.language === option}
                  disabled={!settings}
                  onChange={() => void change({ language: option })}
                />
                <span>{LANGUAGE_NAMES[option]}</span>
              </label>
            ))}
          </div>
        </section>

        <section>
          <h3>{t("settings.group.sound")}</h3>
          <div className="row">
            <span>{t("settings.soundOnKnownPlayer")}</span>
            <span className="switch">
              <input
                type="checkbox"
                role="switch"
                aria-label={t("settings.soundOnKnownPlayer")}
                checked={settings?.soundOnKnownPlayer ?? false}
                disabled={!settings}
                onChange={(event) => void change({ soundOnKnownPlayer: event.target.checked })}
              />
              <span />
            </span>
          </div>
        </section>

        {/* Rozmiar okna [zgłoszenie 15, pkt 2]: jak w kliencie League — trzy stałe rozmiary, do wyboru te,
            które mieszczą się na monitorze; gdy żaden się nie mieści, okno jest swobodne i wyboru nie ma. */}
        {(settings?.windowSizes?.length ?? 0) > 0 && (
          <section>
            <h3>{t("settings.group.window")}</h3>
            <div className="counts" role="radiogroup" aria-label={t("settings.windowSize")}>
              {settings?.windowSizes?.map((key) => (
                <label key={key} className="opt">
                  <input
                    type="radio"
                    name="settings-window-size"
                    value={key}
                    checked={settings?.windowSize === key}
                    disabled={!settings}
                    onChange={() => void change({ windowSize: key })}
                  />
                  <span>{windowSizeLabel(t, key)}</span>
                </label>
              ))}
            </div>
          </section>
        )}
        <section>
          <h3>{t("settings.group.data")}</h3>
          <div className="dir">
            <code dir="ltr">{settings?.dataDir ?? "…"}</code>
          </div>
          <div className="actions">
            <button type="button" className="btn" disabled={!settings || moving} onClick={() => void changeFolder()}>
              {moving ? t("settings.moving") : t("settings.changeFolder")}
            </button>
            <button type="button" className="btn" disabled={!settings} onClick={() => void openFolder()}>
              {t("settings.openFolder")}
            </button>
          </div>
          {settings && SYNCED_FOLDER.test(settings.dataDir) && (
            <p className="hint">{t("settings.syncedWarning")}</p>
          )}
          <div className="actions">
            <button type="button" className="btn" disabled={copying} onClick={() => void exportBackup()}>
              {t("settings.exportZip")}
            </button>
            <button type="button" className="btn" disabled={copying} onClick={() => void importBackup()}>
              {t("settings.importZip")}
            </button>
            <span className="status" aria-live="polite">
              {backupNote}
            </span>
          </div>
          {confirmDelete ? (
            <div className="actions">
              <span>{t("settings.deleteConfirm")}</span>
              <button
                type="button"
                className="btn danger confirm"
                onClick={() => {
                  void api
                    .deleteAllData()
                    .then(async () => {
                      // Ustawienia wracają do domyślnych — także język, jeśli był zmieniony.
                      const saved = await api.getSettings().catch(() => null);
                      if (saved && saved.language !== i18n.language) await applyLanguage(saved.language);
                      close();
                    })
                    // Odrzucenie także z wnętrza powyższego wywołania zwrotnego (np. języka).
                    .catch((problem: unknown) => setError(message(problem)));
                }}
              >
                {t("settings.deleteYes")}
              </button>
              <button type="button" className="btn" onClick={() => setConfirmDelete(false)}>
                {t("common.cancel")}
              </button>
            </div>
          ) : (
            <div className="actions">
              <button type="button" className="btn danger" onClick={() => setConfirmDelete(true)}>
                {t("settings.deleteAll")}
              </button>
            </div>
          )}
        </section>

        <section>
          <h3>{t("settings.group.updates")}</h3>
          <div className="row">
            <span>{t("settings.version", { version: settings?.version ?? "…" })}</span>
            {available ? (
              <>
                <span className="status">{t("settings.available", { version: available })}</span>
                <button type="button" className="btn" disabled={updating} onClick={() => void install()}>
                  {t("settings.downloadInstall")}
                </button>
              </>
            ) : (
              <>
                {checked && <span className="status">{t("settings.upToDate")}</span>}
                <button type="button" className="btn" disabled={checking} onClick={() => void check()}>
                  {checking ? t("settings.checking") : t("settings.checkNow")}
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
  );
}
