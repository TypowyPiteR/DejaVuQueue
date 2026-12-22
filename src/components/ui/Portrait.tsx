// Portret postaci w okręgu; bez zdjęcia pokazuje początkową literę nazwy postaci.

export type PortraitSource = (championId: number) => string | null;

export function Portrait({
  championId,
  size = "champ",
  label = "?",
  source,
}: {
  championId: number;
  size?: "champ" | "mini";
  label?: string;
  source?: PortraitSource;
}) {
  const src = source?.(championId) ?? null;
  return (
    <span className={size} data-k={label}>
      {src && <img src={src} alt="" draggable={false} />}
    </span>
  );
}
