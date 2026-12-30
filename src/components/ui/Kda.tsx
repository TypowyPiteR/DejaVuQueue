// Komórka K/D/A: znacznik K/D/A z wartością albo sam myślnik, wspólny dla kart gracza, dymku,
// „Historii” i „Koniec gry”.

import { useTranslation } from "react-i18next";

export function Kda({ value, tag = true }: { value: string | null; tag?: boolean }) {
  const { t } = useTranslation();
  if (value === null && !tag) return <>—</>;
  return (
    <>
      <span className="tag">{t("common.kda")}</span>
      {value ?? "—"}
    </>
  );
}
