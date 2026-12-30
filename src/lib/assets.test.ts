import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { applyLanguage } from "../i18n";
import { championInitial, championName, invalidateChampionNames, loadChampionNames, loadIcon, resetAssetCache } from "./assets";

const assetUrl = vi.mocked(api.assetUrl);
const championNames = vi.mocked(api.championNames);

describe("loadIcon", () => {
  beforeEach(() => {
    resetAssetCache();
    assetUrl.mockReset();
    championNames.mockReset();
  });

  it("pobiera tę samą ikonę tylko raz i pamięta ją", async () => {
    assetUrl.mockResolvedValue("data:image/png;base64,AAA");

    const [first, second] = await Promise.all([loadIcon("champion", 4), loadIcon("champion", 4)]);
    const third = await loadIcon("champion", 4);

    expect([first, second, third]).toEqual([
      "data:image/png;base64,AAA",
      "data:image/png;base64,AAA",
      "data:image/png;base64,AAA",
    ]);
    expect(assetUrl).toHaveBeenCalledTimes(1);
    expect(assetUrl).toHaveBeenCalledWith("champion", 4);
  });

  it("inna ikona to inne żądanie", async () => {
    assetUrl.mockImplementation(async (_kind, id) => `data:image/png;base64,${id}`);

    await loadIcon("item", 1001);
    await loadIcon("item", 1004);

    expect(assetUrl).toHaveBeenCalledTimes(2);
  });

  it("brak klienta League daje null i nie blokuje kolejnej próby", async () => {
    assetUrl.mockRejectedValueOnce(new Error("NotFound"));
    expect(await loadIcon("item", 1001)).toBeNull();

    assetUrl.mockResolvedValueOnce("data:image/png;base64,BBB");
    expect(await loadIcon("item", 1001)).toBe("data:image/png;base64,BBB");
  });
});

describe("nazwy postaci", () => {
  beforeEach(() => {
    resetAssetCache();
    championNames.mockReset();
  });

  afterEach(async () => {
    await applyLanguage("pl");
  });

  it("ładowane raz; litera nazwy zamiast znaku zapytania", async () => {
    expect(championInitial(1)).toBe("?");
    championNames.mockResolvedValue(
      new Map([
        [1, "Annie"],
        [64, "Lee Sin"],
        [145, "Kai'Sa"],
      ]),
    );

    await Promise.all([loadChampionNames(), loadChampionNames()]);
    await loadChampionNames();

    expect(championNames).toHaveBeenCalledTimes(1);
    expect(championName(1)).toBe("Annie");
    expect(championInitial(1)).toBe("A");
    expect(championInitial(64)).toBe("L");
    expect(championInitial(145)).toBe("K");
    expect(championInitial(99)).toBe("?");
  });

  it("błąd pobierania nie wyłącza liter na zawsze", async () => {
    championNames.mockRejectedValueOnce(new Error("brak klienta"));
    await loadChampionNames();
    expect(championInitial(1)).toBe("?");

    resetAssetCache();
    championNames.mockResolvedValue(new Map([[1, "Annie"]]));
    await loadChampionNames();
    expect(championInitial(1)).toBe("A");
  });

  it("spóźniona odpowiedź sprzed unieważnienia nie nadpisuje nowszych nazw", async () => {
    let resolveOld: (value: Map<number, string>) => void = () => {};
    championNames.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveOld = resolve;
        }),
    );
    const stale = loadChampionNames();
    championNames.mockResolvedValueOnce(new Map([[1, "Annie EN"]]));
    await invalidateChampionNames();
    expect(championName(1)).toBe("Annie EN");

    resolveOld(new Map([[1, "Ania"]]));
    await stale;

    expect(championName(1)).toBe("Annie EN");
  });

  it("zmiana języka interfejsu nie czyta nazw postaci od nowa — przychodzą z klienta w jego języku", async () => {
    championNames.mockResolvedValue(new Map([[1, "Annie"]]));
    await loadChampionNames();
    expect(championName(1)).toBe("Annie");
    championNames.mockClear();

    await applyLanguage("en");

    // Rdzeń podaje nazwy postaci z listy klienta, niezależnie od języka interfejsu.
    expect(championNames).not.toHaveBeenCalled();
    expect(championName(1)).toBe("Annie");
  });
});
