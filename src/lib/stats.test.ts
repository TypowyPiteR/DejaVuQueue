import { describe, expect, it } from "vitest";
import { averageKda, decimal, formatDuration } from "./stats";

describe("statystyki meczu", () => {
  it("liczba z jednym miejscem po przecinku: 9 → „9,0”, 12.34 → „12,3”", () => {
    expect(decimal(9)).toBe("9,0");
    expect(decimal(12.34)).toBe("12,3");
    expect(decimal(0.5)).toBe("0,5");
  });

  it("czas trwania 1060 s → „17:40”", () => {
    expect(formatDuration(1060)).toBe("17:40");
    expect(formatDuration(65)).toBe("1:05");
  });

  it("średnie K/D/A liczy się tylko z meczów ze statystykami", () => {
    const lines = [
      { kills: 14, deaths: 5, assists: 9 },
      { kills: 7, deaths: 9, assists: 2 },
      { kills: null, deaths: null, assists: null },
    ];
    expect(averageKda(lines)).toEqual(["10,5", "7,0", "5,5"]);
    expect(averageKda([{ kills: null, deaths: null, assists: null }])).toBeNull();
    expect(averageKda([])).toBeNull();
  });
});
