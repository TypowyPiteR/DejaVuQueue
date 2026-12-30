// Wspólne kawałki pola notatki w „Historii” i na „Koniec gry”: zapisana notatka z ołówkiem,
// przerywana ramka „Dodaj notatkę” i otwarty edytor z „Zapisz” oraz „Usuń”.

import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";
import type { NoteRecord } from "../types";
import { IconCheck, IconEdit, IconTrash } from "./ui/Icons";
import { IconButton } from "./ui/IconButton";

/** Zapisana notatka: tekst z ołówkiem do edycji. */
export function SavedNote({ note, onEdit }: { note: NoteRecord; onEdit: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="saved">
      <span className="txt">{t("common.savedNote", { text: note.text })}</span>
      <IconButton label={t("common.edit")} onClick={onEdit}>
        <IconEdit />
      </IconButton>
    </div>
  );
}

/** Przerywana ramka na miejscu edytora — otwiera pole nowej notatki [zgłoszenie 5, pkt 9]. */
export function AddNoteButton({
  label,
  testId,
  onClick,
}: {
  label: string;
  testId?: string;
  onClick: () => void;
}) {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      className="addnote"
      data-testid={testId}
      aria-label={label}
      onClick={onClick}
    >
      {t("notes.add")}
    </button>
  );
}

/** Otwarte pole notatki: tekst, „Zapisz” (nieaktywny przy pustym) i „Usuń”. */
export function NoteField({
  value,
  saved,
  placeholder,
  ariaLabel,
  inputRef,
  autoFocus = false,
  onChange,
  onKeyDown,
  onSave,
  onDelete,
}: {
  value: string;
  /** Pole edytuje istniejącą notatkę (złote). */
  saved: boolean;
  placeholder: string;
  ariaLabel: string;
  inputRef?: Ref<HTMLInputElement>;
  autoFocus?: boolean;
  onChange: (text: string) => void;
  onKeyDown: (event: React.KeyboardEvent<HTMLInputElement>) => void;
  onSave: () => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className={`field${saved ? " edit" : ""}`}>
      <input
        ref={inputRef}
        value={value}
        autoFocus={autoFocus}
        placeholder={placeholder}
        aria-label={ariaLabel}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={onKeyDown}
      />
      <IconButton label={t("common.save")} kind="btn" disabled={value.trim() === ""} onClick={onSave}>
        <IconCheck />
      </IconButton>
      <IconButton label={t("common.delete")} kind="btn danger" onClick={onDelete}>
        <IconTrash />
      </IconButton>
    </div>
  );
}

/** Ramka notatki dla wiersza: wspólny wrapper `notearea`. */
export function NoteArea({
  testId,
  areaRef,
  children,
}: {
  testId?: string;
  areaRef?: Ref<HTMLDivElement>;
  children: ReactNode;
}) {
  return (
    <div className="notearea" data-testid={testId} ref={areaRef}>
      {children}
    </div>
  );
}
