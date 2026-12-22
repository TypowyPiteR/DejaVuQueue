import { describe, expect, it } from "vitest";
import { formatAgo, formatKda, formatMatches, fullName, plural } from "./format";

const hour = 3_600_000;
const day = 24 * hour;

describe("plural", () => {
  it("wybiera formę według polskich liczb", () => {
    expect(plural(1, ["mecz", "mecze", "meczów"])).toBe("1 mecz");
    expect(plural(2, ["mecz", "mecze", "meczów"])).toBe("2 mecze");
    expect(plural(4, ["mecz", "mecze", "meczów"])).toBe("4 mecze");
    expect(plural(5, ["mecz", "mecze", "meczów"])).toBe("5 meczów");
    expect(plural(12, ["mecz", "mecze", "meczów"])).toBe("12 meczów");
    expect(plural(22, ["mecz", "mecze", "meczów"])).toBe("22 mecze");
    expect(plural(0, ["mecz", "mecze", "meczów"])).toBe("0 meczów");
  });
});

describe("formatMatches", () => {
  it("odmienia liczbę meczów: 1 mecz, 2 mecze, 5 meczów", () => {
    expect(formatMatches(1)).toBe("1 mecz");
    expect(formatMatches(2)).toBe("2 mecze");
    expect(formatMatches(5)).toBe("5 meczów");
  });
});

describe("formatAgo", () => {
  const now = Date.UTC(2026, 11, 22, 20, 0, 0);

  it("formatuje daty: dziś / wczoraj / 3 dni temu / 2 miesiące temu", () => {
    expect(formatAgo(now - 3 * hour, now)).toBe("dziś");
    expect(formatAgo(now - 26 * hour, now)).toBe("wczoraj");
    expect(formatAgo(now - 3 * day, now)).toBe("3 dni temu");
    expect(formatAgo(now - 65 * day, now)).toBe("2 miesiące temu");
    expect(formatAgo(now - 400 * day, now)).toBe("1 rok temu");
  });

  it("poświadcza daty z przyszłości słowem „dziś”", () => {
    expect(formatAgo(now + hour, now)).toBe("dziś");
  });
});

describe("pozostałe", () => {
  it("składa K/D/A i nazwę z tagiem", () => {
    expect(formatKda({ kills: 10, deaths: 4, assists: 2 })).toBe("10/4/2");
    expect(fullName("Zębak", "EUNE")).toBe("Zębak#EUNE");
    expect(fullName("Zębak", "")).toBe("Zębak");
  });
});
