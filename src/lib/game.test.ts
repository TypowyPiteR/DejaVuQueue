import { waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { itemMetaCached, loadGameNames, loadItemMeta, perkName, resetGameCache, spellName } from "./game";

const spellNames = vi.mocked(api.spellNames);
const perkNames = vi.mocked(api.perkNames);
const itemMeta = vi.mocked(api.itemMeta);

describe("game", () => {
  beforeEach(() => {
    resetGameCache();
    spellNames.mockReset().mockRejectedValue(new Error("brak klienta"));
    perkNames.mockReset().mockRejectedValue(new Error("brak klienta"));
    itemMeta.mockReset().mockRejectedValue(new Error("brak klienta"));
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
});
