// Przycisk ikonowy z nazwą w dymku otwieranym do góry.

import type { ReactNode } from "react";

export function IconButton({
  label,
  kind = "iconbtn",
  onClick,
  disabled = false,
  children,
}: {
  label: string;
  /** `btn` — wypełniony (zapisz), `btn danger` — kontur (usuń), `iconbtn` — mały (edytuj), `iconbtn add` — „+”. */
  kind?: "btn" | "btn danger" | "iconbtn" | "iconbtn add";
  onClick: () => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className={kind}
      data-tip={label}
      aria-label={label}
      title={label}
      onClick={onClick}
      disabled={disabled}
    >
      {children}
    </button>
  );
}
