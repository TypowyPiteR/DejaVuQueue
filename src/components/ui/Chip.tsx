// Plakietka: SOJUSZNIK / PRZECIWNIK / ZWYCIĘSTWO / PORAŻKA (wersaliki ustawia styl).

export type ChipKind = "with" | "vs" | "win" | "loss";

export function Chip({ kind, children }: { kind: ChipKind; children: React.ReactNode }) {
  return <span className={`chip ${kind}`}>{children}</span>;
}

export function relationChip(isAlly: boolean): { kind: ChipKind; label: string } {
  return isAlly ? { kind: "with", label: "Sojusznik" } : { kind: "vs", label: "Przeciwnik" };
}

export function resultChip(ownerWin: boolean): { kind: ChipKind; label: string } {
  return ownerWin ? { kind: "win", label: "Zwycięstwo" } : { kind: "loss", label: "Porażka" };
}
