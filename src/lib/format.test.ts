import { describe, expect, it } from "vitest";
import {
  formatAgo,
  formatImportReport,
  formatKda,
  formatMatches,
  formatNotes,
  formatNumber,
  formatPlayers,
  fullName,
  plural,
} from "./format";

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

describe("formatNumber", () => {
  it("oddziela tysiące spacją niełamiącą: 32 366, 1 000 000; małe liczby bez zmian", () => {
    expect(formatNumber(32_366)).toBe("32\u00a0366");
    expect(formatNumber(1_000_000)).toBe("1\u00a0000\u00a0000");
    expect(formatNumber(999)).toBe("999");
    expect(formatNumber(0)).toBe("0");
  });
});

describe("formatPlayers", () => {
  it("odmienia liczbę graczy: 1 gracz, 2 gracze, 5 graczy", () => {
    expect(formatPlayers(1)).toBe("1 gracz");
    expect(formatPlayers(2)).toBe("2 gracze");
    expect(formatPlayers(5)).toBe("5 graczy");
    expect(formatPlayers(22)).toBe("22 gracze");
  });
});

describe("formatNotes", () => {
  it("odmienia liczbę notatek: 1 notatka, 2 notatki, 5 notatek", () => {
    expect(formatNotes(1)).toBe("1 notatka");
    expect(formatNotes(2)).toBe("2 notatki");
    expect(formatNotes(5)).toBe("5 notatek");
  });
});

describe("formatImportReport", () => {
  it("składa wynik importu z części, pomijając zera", () => {
    expect(
      formatImportReport({ fetched: 20, skippedExisting: 5, skippedFiltered: 1, newPlayers: 166, failed: 0 }),
    ).toBe("Pobrano 20 meczów, 166 nowych graczy, 5 już było, 1 pominięty");
    expect(
      formatImportReport({ fetched: 1, skippedExisting: 1, skippedFiltered: 2, newPlayers: 1, failed: 3 }),
    ).toBe("Pobrano 1 mecz, 1 nowy gracz, 1 już był, 2 pominięte, 3 nie udało się pobrać");
  });

  it("bez nowych meczów mówi to wprost", () => {
    expect(
      formatImportReport({ fetched: 0, skippedExisting: 20, skippedFiltered: 0, newPlayers: 0, failed: 0 }),
    ).toBe("Żadnych nowych meczów, 20 już było");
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
