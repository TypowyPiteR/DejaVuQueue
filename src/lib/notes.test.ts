import { describe, expect, it } from "vitest";
import { dirtyNotes, nextFieldIndex } from "./notes";

describe("nextFieldIndex", () => {
  it("następne pole omija nieobecne pola i zwraca null na końcu", () => {
    expect(nextFieldIndex(0, [0, 1, 3], 1)).toBe(1);
    expect(nextFieldIndex(1, [0, 1, 3], 1)).toBe(3);
    expect(nextFieldIndex(3, [0, 1, 3], 1)).toBeNull();
    expect(nextFieldIndex(2, [0, 1, 3], 1)).toBe(3);
  });

  it("cofa się do poprzedniego obecnego pola", () => {
    expect(nextFieldIndex(3, [0, 1, 3], -1)).toBe(1);
    expect(nextFieldIndex(0, [0, 1, 3], -1)).toBeNull();
  });
});

describe("dirtyNotes", () => {
  it("brudne są tylko zmienione i niepuste pola", () => {
    const drafts = new Map([
      ["a", "nowy tekst"],
      ["b", "   "],
      ["c", "zapisane"],
      ["d", "zmienione zapisane"],
    ]);
    const saved = new Map([
      ["c", "zapisane"],
      ["d", "stare zapisane"],
    ]);

    expect(dirtyNotes(drafts, saved, 7)).toEqual([
      { puuid: "a", gameId: 7, text: "nowy tekst" },
      { puuid: "d", gameId: 7, text: "zmienione zapisane" },
    ]);
  });
});
