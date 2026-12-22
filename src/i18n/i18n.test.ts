import { describe, expect, it } from "vitest";
import { analyse, listSources } from "../../scripts/i18n-sync.mjs";
import en from "./en.json";
import i18n from "./index";
import pl from "./pl.json";

/** Pliki interfejsu z tekstami jeszcze nieprzeniesionymi do tłumaczeń; w miarę migracji maleje. */
const PENDING = new Set<string>([
  "src/App.tsx",
  "src/components/History.tsx",
  "src/components/ItemIcon.tsx",
  "src/components/MatchDetail.tsx",
  "src/components/Setup.tsx",
  "src/components/Settings.tsx",
]);

const CLEAN = { missing: [], unused: [], todo: [], pluralGaps: [], hardcoded: [] };

describe("tłumaczenia", () => {
  it("oba języki mają te same klucze, każdy jest użyty, żaden nie czeka na tłumaczenie", () => {
    expect(analyse({ pl, en, sources: listSources(), pending: PENDING })).toEqual(CLEAN);
  });

  it("odmiana liczebników w obu językach", () => {
    const plT = i18n.getFixedT("pl");
    expect([0, 1, 2, 5, 12, 14, 22].map((count) => plT("common.matches", { count }))).toEqual([
      "0 meczów",
      "1 mecz",
      "2 mecze",
      "5 meczów",
      "12 meczów",
      "14 meczów",
      "22 mecze",
    ]);
    expect([1, 2, 5, 12].map((count) => plT("ago.months", { count }))).toEqual([
      "1 miesiąc temu",
      "2 miesiące temu",
      "5 miesięcy temu",
      "12 miesięcy temu",
    ]);
    expect([1, 2, 5].map((count) => plT("ago.years", { count }))).toEqual([
      "1 rok temu",
      "2 lata temu",
      "5 lat temu",
    ]);
    const enT = i18n.getFixedT("en");
    expect([1, 2, 5].map((count) => enT("common.matches", { count }))).toEqual([
      "1 match",
      "2 matches",
      "5 matches",
    ]);
    expect(enT("ago.days", { count: 3 })).toBe("3 days ago");
  });

  it("zmiana języka zmienia teksty", async () => {
    expect(i18n.t("topbar.history")).toBe("Historia");
    await i18n.changeLanguage("en");
    expect(i18n.t("topbar.history")).toBe("History");
    await i18n.changeLanguage("pl");
    expect(i18n.t("topbar.history")).toBe("Historia");
  });
});
