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
  "src/components/Now.tsx",
  "src/components/PlayerCard.tsx",
  "src/components/Popover.tsx",
  "src/components/Postgame.tsx",
  "src/components/Setup.tsx",
  "src/components/Settings.tsx",
  "src/components/ui/Chip.tsx",
  "src/lib/errors.ts",
  "src/lib/format.ts",
]);

const CLEAN = { missing: [], unused: [], todo: [], pluralGaps: [], hardcoded: [] };

describe("tłumaczenia", () => {
  it("oba języki mają te same klucze, każdy jest użyty, żaden nie czeka na tłumaczenie", () => {
    expect(analyse({ pl, en, sources: listSources(), pending: PENDING })).toEqual(CLEAN);
  });

  it("zmiana języka zmienia teksty", async () => {
    expect(i18n.t("topbar.history")).toBe("Historia");
    await i18n.changeLanguage("en");
    expect(i18n.t("topbar.history")).toBe("History");
    await i18n.changeLanguage("pl");
    expect(i18n.t("topbar.history")).toBe("Historia");
  });
});
