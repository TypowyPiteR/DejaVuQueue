import { describe, expect, it } from "vitest";
import {
  formatAgo,
  formatDuration,
  formatEncounter,
  formatKda,
  formatMatches,
  formatNotes,
  formatNumber,
  formatPlayers,
  formatWhen,
  fullName,
} from "./format";

const hour = 3_600_000;
const day = 24 * hour;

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

describe("decimal", () => {
  it("liczba dziesiętna ma przecinek po polsku i kropkę po angielsku", async () => {
    const { decimal } = await import("./stats");
    const i18n = (await import("../i18n")).default;
    expect(decimal(9)).toBe("9,0");
    await i18n.changeLanguage("en");
    expect(decimal(9)).toBe("9.0");
    await i18n.changeLanguage("pl");
    expect(decimal(12.34)).toBe("12,3");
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

describe("formatEncounter i formatWhen", () => {
  // Czasy lokalne, żeby wynik nie zależał od strefy czasu maszyny z testami.
  const now = new Date(2026, 11, 23, 20, 0).getTime();
  const today = new Date(2026, 11, 23, 14, 5).getTime();

  it("dzisiejsze trzy poprzednie gry mają nazwę od liczby gier, starsze z dziś — godzinę [zgłoszenie 21]", () => {
    expect(formatEncounter(today, 0, now)).toBe("poprzedni mecz");
    expect(formatEncounter(today, 1, now)).toBe("2 mecze temu");
    expect(formatEncounter(today, 2, now)).toBe("3 mecze temu");
    expect(formatEncounter(today, 3, now)).toBe("dziś, 14:05");
    expect(formatEncounter(today, 7, now)).toBe("dziś, 14:05");
    expect(formatWhen(today, now)).toBe("dziś, 14:05");
  });

  it("mecz z wcześniejszego dnia — zawsze czas, jaki minął, nawet gdy to poprzednia gra", () => {
    const yesterday = now - day;
    expect(formatEncounter(yesterday, 0, now)).toBe("wczoraj");
    expect(formatEncounter(yesterday, 1, now)).toBe("wczoraj");
    expect(formatEncounter(yesterday, 2, now)).toBe("wczoraj");
    expect(formatEncounter(now - 2 * day, 2, now)).toBe("2 dni temu");
    expect(formatEncounter(now - 2 * day, 4, now)).toBe("2 dni temu");
    expect(formatEncounter(now - 40 * day, 30, now)).toBe("1 miesiąc temu");
    // Bez liczby gier zostaje czas, jaki minął.
    expect(formatWhen(yesterday, now)).toBe("wczoraj");
  });

  it("po angielsku tak samo: nazwa od liczby gier dla dzisiejszych, czas dla starszych", async () => {
    const i18n = (await import("../i18n")).default;
    await i18n.changeLanguage("en");
    try {
      expect(formatEncounter(today, 0, now)).toBe("previous game");
      expect(formatEncounter(today, 1, now)).toBe("2 games ago");
      expect(formatEncounter(today, 2, now)).toBe("3 games ago");
      expect(formatEncounter(today, 3, now)).toBe("today, 14:05");
      expect(formatEncounter(now - day, 0, now)).toBe("yesterday");
      expect(formatEncounter(now - day, 1, now)).toBe("yesterday");
      expect(formatEncounter(now - day, 2, now)).toBe("yesterday");
    } finally {
      await i18n.changeLanguage("pl");
    }
  });
});

describe("pozostałe", () => {
  it("czas trwania 1060 s → „17:40”", () => {
    expect(formatDuration(1060)).toBe("17:40");
    expect(formatDuration(65)).toBe("1:05");
  });

  it("składa K/D/A i nazwę z tagiem", () => {
    expect(formatKda({ kills: 10, deaths: 4, assists: 2 })).toBe("10/4/2");
    expect(fullName("Zębak", "EUNE")).toBe("Zębak#EUNE");
    expect(fullName("Zębak", "")).toBe("Zębak");
  });

  it("gracz bez nazwy dostaje napis zastępczy", () => {
    expect(fullName("", "")).toBe("Gracz bez nazwy");
    expect(fullName("   ", "EUNE")).toBe("Gracz bez nazwy");
    expect(fullName(undefined as unknown as string, "EUNE")).toBe("Gracz bez nazwy");
    expect(fullName(null as unknown as string, "")).toBe("Gracz bez nazwy");
  });
});
