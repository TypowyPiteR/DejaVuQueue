import { waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { applyLanguage } from "../i18n";
import { invalidateGameNames, itemMetaCached, loadGameNames, loadItemMeta, perkName, resetGameCache, spellName } from "./game";

const spellNames = vi.mocked(api.spellNames);
const perkNames = vi.mocked(api.perkNames);
const itemMeta = vi.mocked(api.itemMeta);

const polish = new Map([
  [8112, "Elektryzacja"],
  [8014, "Ostateczny Cios"],
]);
const english = new Map([
  [8112, "Electrocute"],
  [8014, "Coup de Grace"],
]);

describe("game", () => {
  beforeEach(() => {
    resetGameCache();
    spellNames.mockReset().mockRejectedValue(new Error("brak klienta"));
    perkNames.mockReset().mockRejectedValue(new Error("brak klienta"));
    itemMeta.mockReset().mockRejectedValue(new Error("brak klienta"));
  });

  afterEach(async () => {
    await applyLanguage("pl");
  });

  it("nazwy zaklęć i run pobierają się raz i trafiają do pamięci", async () => {
    spellNames.mockResolvedValue(new Map([[4, "Błysk"]]));
    perkNames.mockResolvedValue(new Map([[8005, "Precyzja"]]));
    expect(spellName(4)).toBeNull();

    await Promise.all([loadGameNames(), loadGameNames()]);

    expect(spellNames).toHaveBeenCalledTimes(1);
    expect(perkNames).toHaveBeenCalledTimes(1);
    expect(spellName(4)).toBe("Błysk");
    expect(perkName(8005)).toBe("Precyzja");
  });

  it("bez klienta League nazw nie ma, ale nic się nie psuje", async () => {
    await loadGameNames();

    expect(spellName(4)).toBeNull();
    expect(perkName(8005)).toBeNull();
  });

  it("metadane przedmiotu pobierają się raz", async () => {
    itemMeta.mockResolvedValue({ id: 3006, name: "Buty berserkera", iconPath: "", priceTotal: 1100 });

    loadItemMeta(3006);
    loadItemMeta(3006);

    await waitFor(() => expect(itemMetaCached(3006)?.name).toBe("Buty berserkera"));
    expect(itemMeta).toHaveBeenCalledTimes(1);
  });

  it("brak metadanych przedmiotu nie jest zapamiętywany", async () => {
    loadItemMeta(3006);
    await waitFor(() => expect(itemMeta).toHaveBeenCalledTimes(1));
    itemMeta.mockResolvedValue({ id: 3006, name: "Buty berserkera", iconPath: "", priceTotal: 1100 });

    loadItemMeta(3006);

    await waitFor(() => expect(itemMetaCached(3006)?.name).toBe("Buty berserkera"));
    expect(itemMeta).toHaveBeenCalledTimes(2);
  });

  it("puste nazwy nie są zapamiętywane — następne wczytanie pyta ponownie", async () => {
    spellNames.mockResolvedValue(new Map());
    perkNames.mockResolvedValue(new Map());

    await loadGameNames();
    expect(spellName(4)).toBeNull();

    spellNames.mockResolvedValue(new Map([[4, "Błysk"]]));
    perkNames.mockResolvedValue(new Map([[8112, "Elektryzacja"]]));
    await loadGameNames();

    expect(spellNames).toHaveBeenCalledTimes(2);
    expect(spellName(4)).toBe("Błysk");
  });

  it("ręczne odświeżenie czyści nazwy i czyta je od nowa", async () => {
    perkNames.mockResolvedValueOnce(polish).mockResolvedValue(english);
    spellNames.mockResolvedValue(new Map([[4, "Błysk"]]));
    await loadGameNames();
    expect(perkName(8112)).toBe("Elektryzacja");

    await invalidateGameNames();

    expect(perkName(8112)).toBe("Electrocute");
  });

  it("spóźniona odpowiedź w starym języku nie nadpisuje nazw po zmianie języka", async () => {
    let resolveOld: (value: Map<number, string>) => void = () => {};
    spellNames.mockResolvedValue(new Map());
    perkNames.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveOld = resolve;
        }),
    );
    const stale = loadGameNames();
    perkNames.mockResolvedValueOnce(english);
    await invalidateGameNames();
    expect(perkName(8112)).toBe("Electrocute");

    resolveOld(polish);
    await stale;

    expect(perkName(8112)).toBe("Electrocute");
  });

  it("runy mają nazwy w języku interfejsu i zmieniają się razem z nim", async () => {
    // Rdzeń odpowiada nazwami w języku, który ustawiło polecenie ustawień — czyli już nowym.
    let current = polish;
    perkNames.mockImplementation(async () => current);
    spellNames.mockResolvedValue(new Map());

    await loadGameNames();
    expect(perkName(8112)).toBe("Elektryzacja");

    current = english;
    await applyLanguage("en");

    await waitFor(() => expect(perkName(8112)).toBe("Electrocute"));
    expect(perkName(8014)).toBe("Coup de Grace");
  });
});

