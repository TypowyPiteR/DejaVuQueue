// Plakietka: SOJUSZNIK / PRZECIWNIK / ZWYCIĘSTWO / PORAŻKA (wersaliki ustawia styl).
// Teksty pochodzą z plików tłumaczeń.

import i18n from "../../i18n";

export type ChipKind = "with" | "vs" | "win" | "loss";

export function Chip({ kind, children }: { kind: ChipKind; children: React.ReactNode }) {
  return <span className={`chip ${kind}`}>{children}</span>;
}

export function relationChip(isAlly: boolean): { kind: ChipKind; label: string } {
  return isAlly
    ? { kind: "with", label: i18n.t("common.ally") }
    : { kind: "vs", label: i18n.t("common.opponent") };
}

// Wynik, którego plakietkę pokazać: na „Koniec gry” własny wynik gracza, na pozostałych ekranach
// wynik użytkownika z tamtego meczu.
export function resultChip(win: boolean): { kind: ChipKind; label: string } {
  return win
    ? { kind: "win", label: i18n.t("common.victory") }
    : { kind: "loss", label: i18n.t("common.defeat") };
}
